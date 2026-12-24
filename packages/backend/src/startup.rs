//! Node identity, endpoint construction and the app factory.

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use axum::Router;
use futures_util::StreamExt;
use iroh::endpoint::{BindOpts, presets};
use iroh::protocol::Router as IrohRouter;
use iroh::{Endpoint, SecretKey};
use iroh_blobs::api::Store as BlobsStore;
use iroh_blobs::store::fs::FsStore;
use iroh_blobs::{ALPN as BLOBS_ALPN, BlobsProtocol};
use iroh_docs::ALPN as DOCS_ALPN;
use iroh_docs::protocol::Docs;
use iroh_gossip::ALPN as GOSSIP_ALPN;
use iroh_gossip::net::Gossip;

use crate::activity::ActivityStore;
use crate::admin_token;
use crate::app_state::{AppState, ServerHandles};
use crate::auth::AuthHook;
use crate::blob_auth;
use crate::config::AppConfig;
use crate::entitlement_claim;
use crate::fs::WatcherManager;
use crate::handlers::shares::{start_bidirectional_sync, start_read_sync_background};
use crate::mirror_state::MirrorStateStore;
use crate::protocol::reshare_write;
use crate::routes;
use crate::services;
use crate::services::compaction::{self, IdleTracker};
use crate::services::peer_service;
use crate::store::content_provider_registry::{ContentProviderRegistry, DownloadStatsTracker};
use crate::sync::ReadSyncManager;
use crate::ticket_policy::TicketPolicyEngine;
use crate::ticket_store::SqliteTicketStore;

/// Create the Axum [`Router`] backed by a fully initialised Iroh node.
///
/// `auth_hook` is installed on the Iroh endpoint and then stored on the shared
/// state so HTTP handlers can inspect/mutate the whitelist.
pub async fn create_app(
    data_dir: PathBuf,
    auth_hook: AuthHook,
) -> anyhow::Result<(Router, ServerHandles)> {
    let (app, handles, _) = create_app_with_state(data_dir, auth_hook).await?;
    Ok((app, handles))
}

pub async fn create_app_with_state(
    data_dir: PathBuf,
    auth_hook: AuthHook,
) -> anyhow::Result<(Router, ServerHandles, Arc<AppState>)> {
    let endpoint = build_endpoint(&data_dir, auth_hook.clone()).await?;
    create_app_from_endpoint(data_dir, auth_hook, endpoint).await
}

/// File name of the persisted node identity key inside the Iroh data dir.
const NODE_SECRET_KEY_FILE: &str = "secret.key";

/// Load the node's Iroh secret key from `<data_dir>/secret.key`, generating and
/// persisting it on first run.
///
/// The key is the node's stable cryptographic identity: tickets, entitlements
/// and trust grants reference the derived node id, so it must survive restarts.
/// The file holds exactly 32 raw bytes ([`SecretKey::to_bytes`]), written
/// atomically with mode `0600`. A file of the wrong length is a hard error —
/// never silently regenerate (that would silently change the node identity).
pub fn load_or_create_secret_key(data_dir: &Path) -> anyhow::Result<SecretKey> {
    let path = data_dir.join(NODE_SECRET_KEY_FILE);
    match std::fs::read(&path) {
        Ok(bytes) => {
            let raw: [u8; 32] = bytes.as_slice().try_into().map_err(|_| {
                anyhow::anyhow!(
                    "corrupt node secret key {}: expected 32 bytes, found {}",
                    path.display(),
                    bytes.len()
                )
            })?;
            Ok(SecretKey::from_bytes(&raw))
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let key = SecretKey::generate();
            std::fs::create_dir_all(data_dir)?;
            write_secret_key_atomic(&path, &key)?;
            tracing::info!(
                path = %path.display(),
                node_id = %key.public(),
                "generated new node identity key"
            );
            Ok(key)
        }
        Err(err) => Err(anyhow::anyhow!(
            "cannot read node secret key {}: {err}",
            path.display()
        )),
    }
}

/// Write the secret key to `path` atomically (temp file + rename) with `0600`
/// permissions.
fn write_secret_key_atomic(path: &Path, key: &SecretKey) -> anyhow::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;

    let tmp = path.with_extension("key.tmp");
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)?;
    file.write_all(&key.to_bytes())?;
    file.sync_all()?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Parse the optional pinned Iroh QUIC/UDP port from `IROH_BIND_PORT`.
///
/// Missing, invalid, or `0` values fall back to `None` (ephemeral port),
/// matching the silent-fallback convention of [`AppConfig::from_env`].
fn iroh_bind_port_from_env() -> Option<u16> {
    parse_bind_port(std::env::var("IROH_BIND_PORT").ok())
}

/// Parse a raw `IROH_BIND_PORT` value into a pinned port.
fn parse_bind_port(raw: Option<String>) -> Option<u16> {
    raw?.parse::<u16>().ok().filter(|port| *port != 0)
}

/// Build the production Iroh endpoint (relay + n0 discovery via [`presets::N0`])
/// with the node identity persisted under `data_dir`.
///
/// When `IROH_BIND_PORT` is set, the QUIC/UDP sockets are pinned to that port on
/// all interfaces (IPv4 required, IPv6 best-effort) so the node can sit behind a
/// static port forward and accept direct peer connections instead of relying on
/// hole punching or relay fallback.
async fn build_endpoint(data_dir: &Path, auth_hook: AuthHook) -> anyhow::Result<Endpoint> {
    let secret_key = load_or_create_secret_key(data_dir)?;
    tracing::info!(node_id = %secret_key.public(), "iroh node identity ready");
    let mut builder = Endpoint::builder(presets::N0)
        .hooks(auth_hook)
        .secret_key(secret_key);
    if let Some(port) = iroh_bind_port_from_env() {
        tracing::info!(port, "pinning iroh QUIC/UDP sockets to configured port");
        builder = builder
            .clear_ip_transports()
            .bind_addr(SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)))
            .map_err(|err| anyhow::anyhow!("invalid IROH_BIND_PORT {port}: {err}"))?
            .bind_addr_with_opts(
                SocketAddr::from((Ipv6Addr::UNSPECIFIED, port)),
                BindOpts::default().set_is_required(false),
            )
            .map_err(|err| anyhow::anyhow!("invalid IROH_BIND_PORT {port}: {err}"))?;
    }
    Ok(builder.bind().await?)
}

/// Like [`create_app_with_state`] but accepts a pre-built [`Endpoint`].
/// Useful in tests to control relay mode, key pairs, etc.
pub async fn create_app_from_endpoint(
    data_dir: PathBuf,
    auth_hook: AuthHook,
    endpoint: Endpoint,
) -> anyhow::Result<(Router, ServerHandles, Arc<AppState>)> {
    std::fs::create_dir_all(&data_dir)?;
    std::fs::create_dir_all(data_dir.join("blobs"))?;
    std::fs::create_dir_all(data_dir.join("docs"))?;

    // The blob store's garbage collector executes staged Space reclamations:
    // the store exposes no on-demand sweep entry point.
    let blob_reclaim = Arc::new(services::blob_reclaim::BlobReclaim::new());
    let blobs_dir = data_dir.join("blobs");
    let mut blob_options = iroh_blobs::store::fs::options::Options::new(&blobs_dir);
    blob_options.gc = Some(blob_reclaim.gc_config());
    // An aborted import (for example the sequencer aborting a source that
    // changed mid-seal) leaves its partial temp file behind: iroh-blobs
    // returns the error without removing it.
    sweep_blob_temp(&blob_options.path.temp_path);
    let fs_store = FsStore::load_with_opts(blobs_dir.join("blobs.db"), blob_options).await?;
    let blobs_store: BlobsStore = fs_store.into();

    let gossip = Gossip::builder().spawn(endpoint.clone());

    let docs = Docs::persistent(data_dir.join("docs"))
        .spawn(endpoint.clone(), blobs_store.clone(), gossip.clone())
        .await?;

    let docs_api = Arc::new(docs.api().clone());
    let mirror_state =
        Arc::new(MirrorStateStore::load(data_dir.join("mirror_state.sqlite3")).await?);

    let read_sync = Arc::new(ReadSyncManager::new());

    let config = AppConfig::from_env();
    config.log_effective();

    let ticket_store = Arc::new(
        SqliteTicketStore::load_with_threshold(
            data_dir.join("tickets.sqlite3"),
            config.store_snapshot_threshold,
        )
        .await?,
    );
    let policy_engine = Arc::new(TicketPolicyEngine::new().map_err(|e| anyhow::anyhow!(e))?);
    let ticket_seq_start = ticket_store.next_seq().await.unwrap_or(1);
    let space_v2 = crate::services::space_v2::SpaceV2Service::load(
        ticket_store.clone(),
        &data_dir,
        config.space_v2_create,
    )
    .await?;

    // Attach grant store for defence-in-depth checking in Strict mode.
    // Setting unconditionally is safe: Open mode never consults the store.
    auth_hook.set_grant_store(ticket_store.clone());

    ticket_store.rebuild_projection_caches().await?;

    ticket_store
        .rebuild_auth_whitelist_from_peer_state_cache(&auth_hook)
        .await?;

    // The deny snapshot is rebuilt from the event store before the router
    // accepts connections. An empty snapshot admits, so a failed rebuild is a
    // startup error: the ordering and the `?` are the fail-closed guarantee.
    let deny_snapshot = Arc::new(crate::store::deny_snapshot::DenySnapshot::new());
    deny_snapshot
        .rebuild(&ticket_store, crate::services::window_service::now_secs())
        .await?;
    let grant_locks = crate::services::window_service::GrantLocks::default();
    let space_issuing = Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        // A node that owns at least one Space holds signing material and
        // serves `WindowRenew`; every other node refuses it as unimplemented.
        let mut issuing = false;
        if let Ok(mut list) = docs_api.list().await {
            while let Some(Ok((_, capability))) = list.next().await {
                if matches!(capability, iroh_docs::CapabilityKind::Write) {
                    issuing = true;
                    break;
                }
            }
        }
        space_issuing.store(
            issuing || space_v2.owns_any_space(),
            std::sync::atomic::Ordering::SeqCst,
        );
    }
    let (space_shadow, space_shadow_handle) = crate::space_shadow::SpaceShadow::start();

    // Register all iroh sub-protocols so the router can route incoming QUIC
    // connections by ALPN.
    let entitlement_handler = Arc::new(
        entitlement_claim::EntitlementClaimHandler::new(
            ticket_store.clone(),
            auth_hook.clone(),
            policy_engine.clone(),
        )
        .with_window_issuing(entitlement_claim::WindowIssuing {
            deny: deny_snapshot.clone(),
            docs: docs_api.clone(),
            device: endpoint.secret_key().clone(),
            locks: grant_locks.clone(),
            space_v2: Some(space_v2.clone()),
        })
        .with_space_v2(space_v2.clone()),
    );
    // Create blob-level authorization handler.
    let blob_share_index = blob_auth::BlobShareIndex::new();
    let (blob_event_sender, blob_auth_handle) = blob_auth::create_blob_auth_sender(
        blob_share_index.clone(),
        ticket_store.clone(),
        blob_auth::InternalBlobAllowList::default(),
        crate::blob_auth::ShadowInputs {
            shadow: space_shadow.clone(),
            deny: deny_snapshot.clone(),
        },
        Some(space_v2.clone()),
    );

    let content_providers = ContentProviderRegistry::new();

    let iroh_router = IrohRouter::builder(endpoint.clone())
        .accept(
            BLOBS_ALPN,
            Arc::new(BlobsProtocol::new(&blobs_store, Some(blob_event_sender))),
        )
        .accept(GOSSIP_ALPN, Arc::new(gossip.clone()))
        .accept(DOCS_ALPN, Arc::new(docs.clone()))
        .accept(
            entitlement_claim::ENTITLEMENT_CLAIM_ALPN,
            entitlement_handler,
        )
        .accept(
            kinhive_protocol::SPACE_ALPN,
            kinhive_protocol::SpaceAcceptLoop::new(
                config.space_accept_config(),
                crate::protocol::space::SpaceDispatch::new(
                    ticket_store.clone(),
                    docs_api.clone(),
                    deny_snapshot.clone(),
                    endpoint.secret_key().clone(),
                    grant_locks.clone(),
                    space_issuing.clone(),
                )
                .with_space_v2(space_v2.clone()),
            ),
        )
        .accept(
            reshare_write::RESHARE_WRITE_ALPN,
            Arc::new(reshare_write::ReshareWriteHandler::new(
                ticket_store.clone(),
                mirror_state.clone(),
                blob_share_index.clone(),
                docs_api.clone(),
                blobs_store.clone(),
                endpoint.clone(),
            )),
        )
        .spawn();

    let watcher_manager = WatcherManager::new(
        docs_api.clone(),
        mirror_state.clone(),
        blob_share_index.clone(),
    );

    let max_activity_events = config.store_max_activity_events;
    let max_client_events = config.diagnostics_max_client_events;

    let content_fetcher =
        crate::sync::multi_source_download::ContentFetcher::new(&endpoint, &config);
    let retry_ledger =
        crate::sync::retry_ledger::PeerRetryLedger::new(config.provider_failure_threshold);
    let state = Arc::new(AppState {
        config,
        endpoint: endpoint.clone(),
        our_node_id: endpoint.id().to_string(),
        docs: docs_api,
        blobs: blobs_store,
        watchers: watcher_manager.clone(),
        auth: auth_hook,
        mirror_state,
        read_sync: read_sync.clone(),
        ticket_store,
        policy_engine,
        activity_store: Arc::new(tokio::sync::Mutex::new(ActivityStore::new(
            max_activity_events,
        ))),
        diagnostics_client_events: crate::store::diagnostics::DiagnosticsClientEvents::new(
            max_client_events,
        ),
        ticket_seq: Arc::new(AtomicU64::new(ticket_seq_start)),
        content_providers,
        download_stats: DownloadStatsTracker::new(),
        content_fetcher,
        blob_share_index,
        data_dir: data_dir.clone(),
        retry_ledger,
        blob_demotions: crate::sync::blob_demotion::BlobDemotionSet::new(),
        expiry_notify: Arc::new(tokio::sync::Notify::new()),
        compaction_tracker: Arc::new(IdleTracker::new()),
        blob_reclaim: blob_reclaim.clone(),
        deny_snapshot,
        grant_locks,
        space_issuing,
        space_shadow,
        space_v2,
    });
    blob_reclaim.attach(&state);

    // Removal projection for startup resume: a share whose sync event stream
    // recorded `AllSyncStopped` is removed and must not resume as a live space
    // (SPACE-004). Read failures fall back to an empty set so live shares keep
    // resuming (Stories 85/103).
    let removed_share_ids = state
        .ticket_store
        .removed_share_ids()
        .await
        .unwrap_or_else(|err| {
            tracing::error!(error = %err, "failed to load the removal projection");
            std::collections::BTreeSet::new()
        });

    // Re-establish live doc sync for previously joined shares: re-import each
    // stored doc ticket and `start_sync` it. Startup keeps this first so the
    // doc readers below index resumed doc state; open ordering alone never
    // gates sync, since the docs actor upgrades `state.sync |= opts.sync` on
    // any later open and a plain open cannot block a later `start_sync()`.
    crate::handlers::join_pipeline::resume_joined_doc_syncs(&state, &removed_share_ids).await;

    // Live sync registration is in-memory in the iroh-docs engine, so owned
    // shares (registered by `doc.share()` at ticket issuance) need it restored
    // here as well.
    services::share_service::resume_local_doc_syncs(&state.docs, &removed_share_ids).await;

    // Deny-by-default: rebuild the hash → share index from the persisted doc
    // manifests before the router accepts connections, so blob authorization
    // never serves from an empty index. Runs after the sync resume above so it
    // indexes the resumed doc state.
    let indexed_hashes = services::share_service::rebuild_blob_share_index(
        &state.docs,
        &state.blob_share_index,
        &removed_share_ids,
    )
    .await?;
    tracing::info!(
        indexed_hashes,
        "blob share index rebuilt from doc manifests"
    );
    crate::services::space_v2::SpaceV2Service::rebuild_owner_runtime(&state, &removed_share_ids)
        .await?;
    crate::services::space_v2::SpaceV2Service::restore_owner_watchers(&state);

    // Restore background sync workers. Write-capable spaces go through
    // start_bidirectional_sync so read-sync waits for the watcher baseline scan.
    let mut write_space_ids = std::collections::HashSet::new();
    if let Ok(mut list) = state.docs.list().await {
        while let Some(Ok((doc_id, capability))) = list.next().await {
            if matches!(capability, iroh_docs::CapabilityKind::Write) {
                write_space_ids.insert(crate::doc_keys::space_id_from_namespace(doc_id));
            }
        }
    }
    if let Ok(configs) = state.mirror_state.list_read_mirror_configs().await {
        for cfg in configs {
            if removed_share_ids.contains(&cfg.share_id) {
                continue;
            }
            if state.space_v2.is_v2(&cfg.share_id) {
                // A joined v2 Space has no docs namespace: the v2 sync loop
                // owns it, the v1 mirror loop would only record a doc error.
                continue;
            }
            match crate::domain::space::SpaceId::from_str(&cfg.share_id) {
                Ok(space_id) => {
                    if write_space_ids.contains(&space_id) {
                        start_bidirectional_sync(
                            state.clone(),
                            space_id,
                            PathBuf::from(cfg.root_path),
                            "startup",
                        )
                        .await;
                    } else {
                        start_read_sync_background(
                            state.clone(),
                            space_id,
                            PathBuf::from(cfg.root_path),
                        )
                        .await;
                    }
                }
                Err(err) => {
                    tracing::warn!(share_id = %cfg.share_id, error = %err, "skipping invalid persisted share id");
                }
            }
        }
    }

    // Start periodic authorization enforcement (entitlement expiry cascade).
    let auth_enforce_handle = peer_service::start_authorization_enforcement_loop(
        state.clone(),
        state.config.auth_enforcement_interval,
    )
    .await;

    // Start periodic event-stream compaction (idle detector).
    let compaction_handle = compaction::start_compaction_loop(state.clone());

    // Start periodic retention of expired pending invite links.
    let invite_retention_handle =
        services::invite_retention::start_invite_retention_loop(state.clone());

    // Start the blob reclaimer's stall monitor: the collector's own callback
    // cannot report the collector's absence.
    let blob_reclaim_stall_handle = services::blob_reclaim::start_stall_monitor(state.clone());

    // The holder renews each window at its two-thirds point.
    let window_renewal_handle = crate::protocol::space::start_window_renewal_loop(state.clone());

    // Joined owned v2 Spaces poll heads on the mirror-loop cadence.
    let v2_sync_handle = crate::services::space_v2::holder::start_holder_sync_loop(state.clone());
    // Scheduled epoch rotation ships disabled unless an interval is configured.
    let v2_rotation_handle =
        crate::services::space_v2::SpaceV2Service::start_rotation_loop(state.clone());

    let app = routes::build_router(state.clone());

    let admin_token: Arc<str> = Arc::from(admin_token::load_or_create_admin_token(&data_dir)?);
    let app = admin_token::admin_auth_layer(app, admin_token);

    Ok((
        app,
        ServerHandles {
            endpoint,
            watchers: watcher_manager,
            read_sync,
            iroh_router,
            auth_enforce_handle,
            blob_auth_handle,
            compaction_handle,
            invite_retention_handle,
            blob_reclaim_stall_handle,
            window_renewal_handle,
            space_shadow_handle,
            v2_sync_handle,
            v2_rotation_handle,
        },
        state,
    ))
}

/// Host or interface the HTTP control-plane listener binds to.
///
/// Defaults to dual-stack loopback (`127.0.0.1` and `::1`): the web proxy
/// reaches the backend over loopback, and anything else must opt in explicitly
/// (e.g. `::` for a dual-stack container network).
/// Spec: specs/operator-auth.md § "Network Binding"
pub(crate) fn stats_bind_hosts(raw: Option<String>) -> Vec<String> {
    let hosts: Vec<String> = raw
        .into_iter()
        .flat_map(|value| value.split(',').map(str::to_string).collect::<Vec<_>>())
        .map(|part| part.trim().to_string())
        .filter(|part| !part.is_empty())
        .collect();
    if hosts.is_empty() {
        vec!["127.0.0.1".to_string(), "::1".to_string()]
    } else {
        hosts
    }
}

/// Port the HTTP control-plane listener binds to (`BACKEND_STATS_PORT`).
///
/// Defaults to `46815` when unset or blank; returns a contextual error instead
/// of panicking when set to an invalid or zero port.
pub(crate) fn parse_stats_port(raw: Option<String>) -> anyhow::Result<u16> {
    let Some(value) = raw.map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) else {
        return Ok(46815);
    };
    let port = value
        .parse::<u16>()
        .map_err(|err| anyhow::anyhow!("invalid BACKEND_STATS_PORT {value:?}: {err}"))?;
    if port == 0 {
        anyhow::bail!("invalid BACKEND_STATS_PORT {value:?}: port must be in 1..=65535");
    }
    Ok(port)
}

/// Wait for a shutdown request: CTRL+C, or SIGTERM where the platform has it
/// (a container stop sends SIGTERM, never CTRL+C).
pub(crate) async fn shutdown_signal() -> std::io::Result<()> {
    #[cfg(unix)]
    {
        let mut sigterm =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
        tokio::select! {
            result = tokio::signal::ctrl_c() => result,
            _ = sigterm.recv() => Ok(()),
        }
    }
    #[cfg(not(unix))]
    {
        tokio::signal::ctrl_c().await
    }
}

/// Removes leftover temp files from the blob store's temp directory.
fn sweep_blob_temp(temp_path: &Path) {
    let Ok(entries) = std::fs::read_dir(temp_path) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_file() || file_type.is_symlink() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{load_or_create_secret_key, parse_bind_port, parse_stats_port, stats_bind_hosts};

    /// Leftover blob-store temp files (a failed import) are swept at startup.
    #[test]
    fn sweep_blob_temp_removes_leftover_files() {
        let dir = tempfile::tempdir().unwrap();
        let temp = dir.path().join("blobs").join("temp");
        std::fs::create_dir_all(&temp).unwrap();
        std::fs::write(temp.join("leftover.temp"), b"partial").unwrap();
        std::fs::create_dir_all(temp.join("keep-dir")).unwrap();

        super::sweep_blob_temp(&temp);
        super::sweep_blob_temp(&dir.path().join("blobs").join("missing"));

        assert!(!temp.join("leftover.temp").exists());
        assert!(temp.join("keep-dir").exists());
    }

    /// The control-plane listeners default to dual-stack loopback.
    /// Spec: specs/operator-auth.md § "Network Binding" [OPAUTH-007]
    #[test]
    fn stats_bind_hosts_default_to_dual_loopback() {
        assert_eq!(stats_bind_hosts(None), ["127.0.0.1", "::1"]);
        assert_eq!(stats_bind_hosts(Some(String::new())), ["127.0.0.1", "::1"]);
        assert_eq!(
            stats_bind_hosts(Some("  ".to_string())),
            ["127.0.0.1", "::1"]
        );
        assert_eq!(
            stats_bind_hosts(Some(" , ".to_string())),
            ["127.0.0.1", "::1"]
        );
    }

    /// Explicit bind hosts win — a single address or a comma-separated list
    /// (e.g. `::` for a dual-stack container network).
    /// Spec: specs/operator-auth.md § "Network Binding" [OPAUTH-007]
    #[test]
    fn stats_bind_hosts_honour_explicit_values() {
        assert_eq!(stats_bind_hosts(Some("0.0.0.0".to_string())), ["0.0.0.0"]);
        assert_eq!(stats_bind_hosts(Some("::".to_string())), ["::"]);
        assert_eq!(
            stats_bind_hosts(Some(" localhost ".to_string())),
            ["localhost"]
        );
        assert_eq!(
            stats_bind_hosts(Some("0.0.0.0, ::".to_string())),
            ["0.0.0.0", "::"]
        );
    }

    /// `BACKEND_STATS_PORT` defaults to `46815` when unset or blank and returns
    /// a descriptive error instead of panicking on invalid or zero values.
    /// Spec: specs/operator-auth.md § "Network Binding" [OPAUTH-007]
    #[test]
    fn parse_stats_port_defaults_and_rejects_invalid_values() {
        assert_eq!(parse_stats_port(None).unwrap(), 46815);
        assert_eq!(parse_stats_port(Some(String::new())).unwrap(), 46815);
        assert_eq!(parse_stats_port(Some("   ".to_string())).unwrap(), 46815);
        assert_eq!(parse_stats_port(Some("8080".to_string())).unwrap(), 8080);

        for invalid in ["abc", "-1", "70000", "0"] {
            let err = parse_stats_port(Some(invalid.to_string())).unwrap_err();
            assert!(
                err.to_string().contains("BACKEND_STATS_PORT"),
                "error should name BACKEND_STATS_PORT for {invalid:?}, got: {err}"
            );
        }
    }

    /// A configured port parses through.
    /// Spec: specs/endpoint-runtime.md § "UDP Bind Port Pinning" [IROH-001]
    #[test]
    fn parse_bind_port_accepts_valid_port() {
        assert_eq!(parse_bind_port(Some("20123".to_string())), Some(20123));
        assert_eq!(parse_bind_port(Some("1".to_string())), Some(1));
        assert_eq!(parse_bind_port(Some("65535".to_string())), Some(65535));
    }

    /// Missing, invalid, or `0` values keep the ephemeral-port default.
    /// Spec: specs/endpoint-runtime.md § "UDP Bind Port Pinning" [IROH-002]
    #[test]
    fn parse_bind_port_falls_back_to_ephemeral_default() {
        assert_eq!(parse_bind_port(None), None);
        assert_eq!(parse_bind_port(Some(String::new())), None);
        assert_eq!(parse_bind_port(Some("abc".to_string())), None);
        assert_eq!(parse_bind_port(Some("65536".to_string())), None);
        assert_eq!(parse_bind_port(Some("-1".to_string())), None);
        assert_eq!(parse_bind_port(Some("0".to_string())), None);
    }

    /// First run generates and persists the key; later runs load the same one.
    /// Spec: specs/endpoint-runtime.md § "Node Identity Persistence" [IROH-003]
    #[test]
    fn load_or_create_secret_key_persists_identity() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let first = load_or_create_secret_key(dir.path())?;
        let second = load_or_create_secret_key(dir.path())?;
        assert_eq!(first.public(), second.public());
        assert_eq!(std::fs::read(dir.path().join("secret.key"))?.len(), 32);
        Ok(())
    }

    /// The key file is readable only by the owner.
    /// Spec: specs/endpoint-runtime.md § "Node Identity Persistence" [IROH-003]
    #[test]
    #[cfg(unix)]
    fn load_or_create_secret_key_file_is_0600() -> anyhow::Result<()> {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir()?;
        let _ = load_or_create_secret_key(dir.path())?;
        let mode = std::fs::metadata(dir.path().join("secret.key"))?
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
        Ok(())
    }

    /// A corrupt (wrong-length) key file is a hard error, never a silent
    /// regenerate that would change identity.
    /// Spec: specs/endpoint-runtime.md § "Node Identity Persistence" [IROH-004]
    #[test]
    fn load_or_create_secret_key_rejects_corrupt_file() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        std::fs::write(dir.path().join("secret.key"), b"short")?;
        let err = load_or_create_secret_key(dir.path()).unwrap_err();
        assert!(
            err.to_string().contains("expected 32 bytes"),
            "unexpected error: {err}"
        );
        Ok(())
    }

    /// Fresh data dirs get fresh identities.
    /// Spec: specs/endpoint-runtime.md § "Node Identity Persistence" [IROH-003]
    #[test]
    fn load_or_create_secret_key_distinct_dirs_distinct_ids() -> anyhow::Result<()> {
        let a = tempfile::tempdir()?;
        let b = tempfile::tempdir()?;
        assert_ne!(
            load_or_create_secret_key(a.path())?.public(),
            load_or_create_secret_key(b.path())?.public()
        );
        Ok(())
    }
}
