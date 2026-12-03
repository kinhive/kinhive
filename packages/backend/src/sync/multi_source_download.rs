//! Multi-source blob retrieval for the share path.
//!
//! A blob missing from the local store is fetched from the providers the
//! content-provider registry knows for the space, one at a time: only peers
//! that granted us `can_sync_from` are offered, a failed provider hands over to
//! the next, and every attempt is recorded in `DownloadStatsTracker` together
//! with the class of failure that ended it.
//!
//! Each attempt runs against the node's blob connection pool, so a provider
//! that is already connected is reused and a cold one is dialled inside the
//! configured connect timeout. The failure class is carried out of the attempt
//! instead of being collapsed into iroh-blobs' terminal `Unable to download
//! <hash>`, which discards the per-provider cause.
//!
//! The fetched blob is handed back as a [`BlobSource`] — a handle that reads the
//! blob out of the local store on demand — never as its bytes: resident memory
//! stays flat in blob size, and the apply phase streams the store into the
//! destination. A provider that keeps failing is parked by [`PeerRetryLedger`]
//! instead of being redialled on every cycle.

use std::fmt;
use std::str::FromStr;
use std::time::{Duration, Instant};

use anyhow::Result;
use iroh::{Endpoint, EndpointId};
use iroh_blobs::api::Store;
use iroh_blobs::api::proto::BlobStatus;
use iroh_blobs::get::GetError;
use iroh_blobs::protocol::{ERR_INTERNAL, ERR_LIMIT, ERR_PERMISSION};
use iroh_blobs::util::connection_pool::{ConnectionPool, Options, PoolConnectError};
use iroh_blobs::{Hash, HashAndFormat};
use tracing::{debug, warn};

use crate::AppState;
use crate::config::AppConfig;
use crate::store::content_provider_registry::DownloadStatsTracker;
use crate::sync::blob_demotion::BlobDemotionSet;
use crate::sync::blob_stream::BlobSource;
use crate::sync::content_discovery::RegistryDiscovery;
use crate::sync::retry_ledger::PeerRetryLedger;

/// Why one provider attempt ended without the blob.
///
/// The variants are the classes an operator acts on: a slow path, an
/// unreachable peer, a refused request, or a peer that accepted the request and
/// could not serve it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderFailure {
    /// The connection to the provider did not complete inside the connect timeout.
    ConnectTimeout(Duration),
    /// The provider could not be reached at all (refused, no route, no address).
    Connect(String),
    /// The provider refused the request at its blob-authorization gate.
    Denied,
    /// The provider rate-limited the request.
    RateLimited,
    /// The provider accepted the request but could not serve the blob.
    ProviderError(u64),
    /// The transfer started and then failed.
    Transfer(String),
}

impl ProviderFailure {
    /// Stable token for logs and metrics.
    pub fn class(&self) -> &'static str {
        match self {
            Self::ConnectTimeout(_) => "connect-timeout",
            Self::Connect(_) => "connect",
            Self::Denied => "denied",
            Self::RateLimited => "rate-limited",
            Self::ProviderError(_) => "provider-error",
            Self::Transfer(_) => "transfer",
        }
    }

    fn from_connect(error: PoolConnectError, timeout: Duration) -> Self {
        match error {
            PoolConnectError::Timeout { .. } => Self::ConnectTimeout(timeout),
            other => Self::Connect(other.to_string()),
        }
    }
}

impl fmt::Display for ProviderFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ConnectTimeout(timeout) => {
                write!(f, "connect timeout after {}", human_duration(*timeout))
            }
            Self::Connect(reason) => write!(f, "connect failed: {reason}"),
            Self::Denied => write!(f, "permission denied by the provider"),
            Self::RateLimited => write!(f, "rate limited by the provider"),
            Self::ProviderError(code) => {
                write!(f, "provider could not serve the blob (error code {code})")
            }
            Self::Transfer(reason) => write!(f, "transfer failed: {reason}"),
        }
    }
}

/// Map a failed get onto the class it belongs to.
///
/// A get that reached the provider carries the provider's abort code: the blob
/// gate refuses with `ERR_PERMISSION`, a throttled peer with `ERR_LIMIT`, and a
/// peer that cannot read the blob out of its store with `ERR_INTERNAL`. A get
/// with no code never reached the provider's request handler.
fn get_failure(error: GetError) -> ProviderFailure {
    match error.iroh_error_code() {
        Some(code) if code == ERR_PERMISSION => ProviderFailure::Denied,
        Some(code) if code == ERR_LIMIT => ProviderFailure::RateLimited,
        Some(code) if code == ERR_INTERNAL => ProviderFailure::ProviderError(code.into_inner()),
        Some(code) => ProviderFailure::ProviderError(code.into_inner()),
        None => ProviderFailure::Transfer(error.to_string()),
    }
}

/// The share-path content fetcher: one blob-ALPN connection pool plus the
/// timeout a provider dial is bounded by.
#[derive(Debug, Clone)]
pub struct ContentFetcher {
    pool: ConnectionPool,
    connect_timeout: Duration,
}

impl ContentFetcher {
    /// Build the fetcher from `config`, sized for `endpoint`.
    pub fn new(endpoint: &Endpoint, config: &AppConfig) -> Self {
        Self {
            pool: ConnectionPool::new(
                endpoint.clone(),
                iroh_blobs::ALPN,
                Options {
                    connect_timeout: config.provider_connect_timeout,
                    max_connections: config.max_concurrent_downloads,
                    ..Default::default()
                },
            ),
            connect_timeout: config.provider_connect_timeout,
        }
    }

    /// Fetch `hash` whole from `provider` into `blobs`.
    pub async fn fetch_from(
        &self,
        blobs: &Store,
        stats: &DownloadStatsTracker,
        provider: EndpointId,
        hash: Hash,
    ) -> std::result::Result<(), ProviderFailure> {
        let started = Instant::now();
        let connection = self
            .pool
            .get_or_connect(provider)
            .await
            .map_err(|error| ProviderFailure::from_connect(error, self.connect_timeout))?;
        match blobs
            .remote()
            .fetch((*connection).clone(), HashAndFormat::raw(hash))
            .await
        {
            Ok(_) => {
                stats
                    .record_success(&provider.to_string(), started.elapsed())
                    .await;
                debug!(hash = %hash, provider = %provider, "blob fetched from remote provider");
                Ok(())
            }
            Err(error) => Err(get_failure(error)),
        }
    }
}

/// Fetch `hash` into the local store, trying the local store first and then
/// trusted providers, and hand back a source the apply phase streams into the
/// destination.
///
/// Returns the source and whether at least one provider was contacted. A
/// failure names the blob, the space and every provider that was tried
/// together with the class of its failure. Providers the retry ledger has
/// parked are skipped; a fetch that finds every trusted provider parked fails
/// without dialling anyone.
///
/// A provider that answers "I do not have this blob" is demoted for this hash
/// only, in [`BlobDemotionSet`](crate::sync::blob_demotion::BlobDemotionSet):
/// selective sync makes that answer normal, and it says nothing about the
/// peer's reachability, so it never reaches the retry ledger.
pub async fn fetch_blob_multi_source(
    state: &AppState,
    share_id: &str,
    content_hash: &str,
) -> Result<(BlobSource, bool)> {
    let hash = Hash::from_str(content_hash)?;

    if let Some(source) = stored_blob_source(state, hash).await? {
        return Ok((source, false));
    }

    let known = state
        .content_providers
        .providers_for(share_id, content_hash)
        .await
        .len();

    let discovery = RegistryDiscovery::new(state, share_id);
    let mut providers = discovery.trusted_providers(content_hash).await;
    if providers.is_empty() {
        // No peer has served or answered for this hash yet, so the registry has
        // no candidate: every trusted peer of the space is offered once. The
        // demotion set narrows the set for this hash from the answers.
        providers = discovery.trusted_providers_for_space().await;
        if providers.is_empty() {
            if known == 0 {
                anyhow::bail!("no providers known for blob {content_hash} in space {share_id}");
            }
            anyhow::bail!(
                "no trusted providers for blob {content_hash} in space {share_id} \
                 ({known} providers known but none trusted)"
            );
        }
    }

    let eligible: Vec<EndpointId> = providers
        .iter()
        .copied()
        .filter(|provider| {
            let provider = provider.to_string();
            !state.retry_ledger.is_parked(&provider)
                && !state.blob_demotions.is_demoted(&provider, content_hash)
        })
        .collect();
    if eligible.is_empty() {
        anyhow::bail!(
            "blob {content_hash} in space {share_id}: every trusted provider is parked or \
             demoted for this blob ({} provider(s) tried recently, retry cooldown in effect)",
            providers.len()
        );
    }

    let outcome = tokio::time::timeout(
        state.config.content_fetch_timeout,
        fetch(state, hash, content_hash, &eligible),
    )
    .await;

    match outcome {
        Ok(Ok(())) => {
            let Some(source) = stored_blob_source(state, hash).await? else {
                anyhow::bail!(
                    "blob {content_hash} in space {share_id}: the fetch reported success \
                     but the local store holds no copy"
                );
            };
            Ok((source, true))
        }
        Ok(Err(failures)) => Err(anyhow::anyhow!(
            "blob {content_hash} in space {share_id}: no provider served it ({})",
            describe_failures(&failures)
        )),
        Err(_) => Err(anyhow::anyhow!(
            "blob {content_hash} in space {share_id}: fetch timed out after {} \
             with {} provider(s) tried",
            human_duration(state.config.content_fetch_timeout),
            eligible.len()
        )),
    }
}

/// A source for `hash` when the store holds it complete, `None` otherwise.
///
/// The blob's size comes from the store rather than from the manifest, so a
/// source can never under- or over-read what the store actually holds.
async fn stored_blob_source(state: &AppState, hash: Hash) -> Result<Option<BlobSource>> {
    let size = match state.blobs.status(hash).await? {
        BlobStatus::Complete { size } => size,
        BlobStatus::Partial { .. } | BlobStatus::NotFound => return Ok(None),
    };
    Ok(Some(BlobSource::new(state.blobs.clone(), hash, size)?))
}

/// Try each provider in turn, recording every attempt. Returns the failures
/// when none of them served the blob.
///
/// A provider that accepted the request and answered that it cannot serve the
/// blob is demoted for this hash only; a provider that could not be reached is
/// recorded in the retry ledger instead; a provider that throttled the request
/// is healthy and reaches neither. A success clears the demotion of the pair it
/// served and leaves every other pair alone.
async fn fetch(
    state: &AppState,
    hash: Hash,
    content_hash: &str,
    providers: &[EndpointId],
) -> std::result::Result<(), Vec<(EndpointId, ProviderFailure)>> {
    let mut failures = Vec::new();
    for provider in providers {
        let provider_id = provider.to_string();
        match state
            .content_fetcher
            .fetch_from(&state.blobs, &state.download_stats, *provider, hash)
            .await
        {
            Ok(()) => {
                state.retry_ledger.record_success(&provider_id);
                state.blob_demotions.clear(&provider_id, content_hash);
                return Ok(());
            }
            Err(failure) => {
                warn!(
                    hash = %hash,
                    provider = %provider,
                    class = failure.class(),
                    error = %failure,
                    "provider download failed"
                );
                record_attempt_failure(
                    &state.retry_ledger,
                    &state.blob_demotions,
                    &state.download_stats,
                    &provider_id,
                    content_hash,
                    &failure,
                )
                .await;
                failures.push((*provider, failure));
            }
        }
    }
    Err(failures)
}

/// Apply one failed provider attempt to the node's retry state and stats.
///
/// Only a class that says something about the peer reaches the retry ledger,
/// whose SYNC-009 contract means "peer unreachable". A provider that answered
/// "I do not hold this blob" is demoted for that hash only, and a provider that
/// throttled the request is healthy and temporarily unwilling: neither raises
/// its failure count or extends its park. Every other class counts toward it.
async fn record_attempt_failure(
    ledger: &PeerRetryLedger,
    demotions: &BlobDemotionSet,
    stats: &DownloadStatsTracker,
    provider_id: &str,
    content_hash: &str,
    failure: &ProviderFailure,
) {
    match failure {
        ProviderFailure::ProviderError(_) => {
            stats.record_failure(provider_id).await;
            demotions.demote(provider_id, content_hash);
        }
        ProviderFailure::RateLimited => stats.record_throttle(provider_id).await,
        _ => {
            stats.record_failure(provider_id).await;
            ledger.record_failure(provider_id);
        }
    }
}

fn describe_failures(failures: &[(EndpointId, ProviderFailure)]) -> String {
    failures
        .iter()
        .map(|(provider, failure)| format!("provider {provider}: {failure}"))
        .collect::<Vec<_>>()
        .join("; ")
}

fn human_duration(duration: Duration) -> String {
    if duration.subsec_nanos() == 0 {
        format!("{}s", duration.as_secs())
    } else {
        format!("{:.1}s", duration.as_secs_f64())
    }
}

#[cfg(test)]
mod tests {
    use super::{ProviderFailure, human_duration, record_attempt_failure};
    use crate::store::content_provider_registry::DownloadStatsTracker;
    use crate::sync::blob_demotion::BlobDemotionSet;
    use crate::sync::retry_ledger::PeerRetryLedger;
    use std::time::Duration;

    #[test]
    fn failure_classes_are_distinct_and_named_in_the_message() {
        let timeout = ProviderFailure::ConnectTimeout(Duration::from_secs(30));
        assert_eq!(timeout.class(), "connect-timeout");
        assert_eq!(timeout.to_string(), "connect timeout after 30s");

        let denied = ProviderFailure::Denied;
        assert_eq!(denied.class(), "denied");
        assert_eq!(denied.to_string(), "permission denied by the provider");

        let missing = ProviderFailure::ProviderError(3);
        assert_eq!(missing.class(), "provider-error");
        assert_eq!(
            missing.to_string(),
            "provider could not serve the blob (error code 3)"
        );
    }

    /// A throttled provider is healthy: its answer raises no ledger failure,
    /// sets no park, and leaves a park already in effect exactly where it was.
    /// The throttle is still visible beside the failures in the download stats.
    ///
    /// Spec: specs/sync-reconciliation.md § "Multi-Source Download" (SYNC-009)
    #[tokio::test]
    async fn a_rate_limited_answer_leaves_the_retry_ledger_unchanged() {
        let ledger = PeerRetryLedger::new(3);
        let demotions = BlobDemotionSet::new();
        let stats = DownloadStatsTracker::new();

        // Two genuine failures sit below the threshold. A throttle must not
        // become the third.
        for _ in 0..2 {
            ledger.record_failure("peer-a");
        }
        let failures_before = ledger.failure_count("peer-a");
        let deadline_before = ledger.park_deadline("peer-a");
        record_attempt_failure(
            &ledger,
            &demotions,
            &stats,
            "peer-a",
            "hash-1",
            &ProviderFailure::RateLimited,
        )
        .await;
        assert_eq!(
            ledger.failure_count("peer-a"),
            failures_before,
            "a throttle adds no ledger failure (failures before {failures_before}, after {})",
            ledger.failure_count("peer-a")
        );
        assert_eq!(
            ledger.park_deadline("peer-a"),
            deadline_before,
            "a throttle sets no park (deadline before {deadline_before:?}, after {:?})",
            ledger.park_deadline("peer-a")
        );
        assert!(!ledger.is_parked("peer-a"));
        assert!(
            !demotions.is_demoted("peer-a", "hash-1"),
            "a throttle says nothing about whether the peer holds the blob"
        );

        // A genuine failure is still the third, so the arm is live rather than
        // dropping every attempt.
        record_attempt_failure(
            &ledger,
            &demotions,
            &stats,
            "peer-a",
            "hash-1",
            &ProviderFailure::Connect("connection refused".to_owned()),
        )
        .await;
        assert_eq!(ledger.failure_count("peer-a"), 3);
        let parked = ledger
            .park_deadline("peer-a")
            .expect("the third failure parks the provider");

        // A throttle answered while parked neither deepens the count nor moves
        // the deadline, so the park does not double on a throttled request.
        record_attempt_failure(
            &ledger,
            &demotions,
            &stats,
            "peer-a",
            "hash-1",
            &ProviderFailure::RateLimited,
        )
        .await;
        assert_eq!(
            ledger.failure_count("peer-a"),
            3,
            "a throttle while parked does not deepen the park"
        );
        assert_eq!(
            ledger.park_deadline("peer-a"),
            Some(parked),
            "a throttle does not move an existing deadline"
        );

        let download_stats = stats.stats_for("peer-a").await.expect("peer-a has stats");
        assert_eq!(
            download_stats.failures, 1,
            "only the connect failure counts as a failure (failures={}, throttles={})",
            download_stats.failures, download_stats.throttles
        );
        assert_eq!(
            download_stats.throttles, 2,
            "throttles are counted separately from failures (failures={}, throttles={})",
            download_stats.failures, download_stats.throttles
        );
    }

    /// The remaining classes keep their consequence: a provider that cannot
    /// serve one hash is demoted for that hash, and every class that says the
    /// attempt failed still parks the peer.
    ///
    /// Spec: specs/sync-reconciliation.md § "Multi-Source Download" (SYNC-009, SYNC-013)
    #[tokio::test]
    async fn failure_classes_keep_their_retry_consequence() {
        let ledger = PeerRetryLedger::new(1);
        let demotions = BlobDemotionSet::new();
        let stats = DownloadStatsTracker::new();

        record_attempt_failure(
            &ledger,
            &demotions,
            &stats,
            "peer-missing",
            "hash-1",
            &ProviderFailure::ProviderError(3),
        )
        .await;
        assert!(demotions.is_demoted("peer-missing", "hash-1"));
        assert_eq!(ledger.tracked(), 0, "a missing blob is not a failed peer");

        for (index, failure) in [
            ProviderFailure::Denied,
            ProviderFailure::Connect("connection refused".to_owned()),
            ProviderFailure::ConnectTimeout(Duration::from_secs(30)),
            ProviderFailure::Transfer("connection reset".to_owned()),
        ]
        .iter()
        .enumerate()
        {
            let provider = format!("peer-{index}");
            record_attempt_failure(&ledger, &demotions, &stats, &provider, "hash-1", failure).await;
            assert!(
                ledger.is_parked(&provider),
                "{} must still park the peer (parked={})",
                failure.class(),
                ledger.is_parked(&provider)
            );
        }
    }

    #[test]
    fn sub_second_timeouts_keep_their_precision() {
        assert_eq!(human_duration(Duration::from_millis(100)), "0.1s");
        assert_eq!(human_duration(Duration::from_secs(600)), "600s");
    }
}
