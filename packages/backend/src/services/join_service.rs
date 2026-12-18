//! Service layer for the share-join flow.
//!
//! Each step is independently testable and covers one phase of the join
//! lifecycle; `invite_service::redeem_invite` calls them sequentially.

use std::{collections::BTreeSet, path::PathBuf, sync::Arc};

use iroh_docs::DocTicket;
use iroh_docs::api::Doc;
use iroh_docs::store::{DownloadPolicy, FilterKind};

use crate::AppState;
use crate::activity::ActivityEventKind;
use crate::api_types::Share;
use crate::backoff::{JITTER_RATIO, Jitter, jittered, seed_from_key};
use crate::domain::ticket_reducer::TicketEvent;
use crate::entitlement_store::StoredEntitlement;
use crate::error::AppError;
use crate::fs::RootPathPurpose;
use crate::handlers::peer_api::ShareCapability;
use crate::services::share_service::{start_bidirectional_sync, start_read_sync_background};
use crate::store::event_emitter::{emit_one_strict, emit_strict, ticket_event};
use crate::ticket_policy::{JoinContext, TicketStatus};
use crate::ticket_store::{StoredIssuedTicket, StoredJoinedTicket};
// ── Intermediate types ───────────────────────────────────────────────────────

/// Result of local ticket validation (step 1).
pub struct ValidatedLocalTicket {
    pub record: StoredIssuedTicket,
    pub already_bound: bool,
    pub consumer_peer_id: String,
}

/// Result of entitlement validation (step 2).
pub struct ValidatedEntitlement {
    pub entitlement: StoredEntitlement,
    pub requester_node_id: String,
}

/// Result of importing and syncing the document (step 4).
pub struct ImportedDoc {
    pub doc: iroh_docs::api::Doc,
    pub capability: ShareCapability,
    pub ticket_peer_ids: Vec<String>,
}

async fn ticket_has_consumer_binding(
    state: &AppState,
    ticket_id: &str,
    consumer_peer_id: &str,
) -> bool {
    state
        .ticket_store
        .projected_consumer_binding_exists(ticket_id, consumer_peer_id)
        .await
        .unwrap_or(false)
}

// ── Step 1: Local ticket lookup + Cedar policy ───────────────────────────────

pub async fn validate_local_ticket(
    state: &AppState,
    space_id: &str,
    ticket_str: &str,
    entitlement_id: &str,
) -> Result<Option<ValidatedLocalTicket>, AppError> {
    let by_string = state
        .ticket_store
        .find_projected_issued_ticket_by_string(ticket_str)
        .await
        .ok()
        .flatten();

    let local_record = if let Some(record) = by_string {
        Some(record)
    } else {
        let mut resolved = None;
        if let Some(ent) = state
            .ticket_store
            .projected_entitlement_by_id(entitlement_id)
            .await
            .ok()
            .flatten()
        {
            resolved = state
                .ticket_store
                .get_projected_issued_ticket(&ent.issued_ticket_id)
                .await
                .ok()
                .flatten();
        }
        resolved
    };

    let Some(record) = local_record else {
        return Ok(None);
    };

    if record.share_id != space_id {
        return Err(AppError::forbidden(
            "entitlement does not belong to this ticket",
        ));
    }

    let consumer_peer_id = state.our_node_id.clone();
    let consumer_bindings = state
        .ticket_store
        .projected_consumer_bindings(&record.id)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "consumer binding lookup failed during join");
            AppError::internal("ticket policy lookup failed")
        })?;
    let already_bound = consumer_bindings.contains(&consumer_peer_id);

    if matches!(record.status, TicketStatus::Revoked | TicketStatus::Expired)
        || (record.status == TicketStatus::Claimed && !already_bound)
    {
        return Err(AppError::bad_request("ticket unavailable"));
    }

    let decision = state.policy_engine.evaluate_ticket_claim(
        &record.id,
        &record.share_id,
        record.cedar_policy.as_deref(),
        consumer_bindings.len() as u64,
        already_bound,
        chrono::Utc::now().timestamp(),
    );
    if !decision.allowed {
        return Err(AppError::forbidden(format!(
            "policy denied: {}",
            decision.reason
        )));
    }

    Ok(Some(ValidatedLocalTicket {
        record,
        already_bound,
        consumer_peer_id,
    }))
}

// ── Step 2: Entitlement validation ───────────────────────────────────────────

pub async fn validate_entitlement(
    state: &AppState,
    entitlement_id: &str,
    local_ticket: &ValidatedLocalTicket,
) -> Result<ValidatedEntitlement, AppError> {
    let requester_node_id = state.our_node_id.clone();

    let ent = state
        .ticket_store
        .projected_entitlement_by_id(entitlement_id)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "entitlement lookup error during join");
            AppError::internal("entitlement lookup failed")
        })?
        .ok_or_else(|| AppError::bad_request("entitlement not found"))?;

    if ent.issued_ticket_id != local_ticket.record.id {
        return Err(AppError::forbidden(
            "entitlement does not belong to this ticket",
        ));
    }

    if matches!(ent.status, TicketStatus::Revoked) {
        return Err(AppError::bad_request("entitlement unavailable"));
    }
    if ent.grantee_node_id.is_none()
        && crate::protocol::entitlement_claim::is_past_deadline(ent.link_expires_at.as_deref())
    {
        return Err(AppError::bad_request("invite link expired"));
    }
    if matches!(ent.status, TicketStatus::Expired) {
        return Err(AppError::bad_request("entitlement unavailable"));
    }
    if ent.status == TicketStatus::Claimed
        && ent.grantee_node_id.as_deref() != Some(&requester_node_id)
    {
        return Err(AppError::forbidden("entitlement claimed by another node"));
    }

    if let Some(ref bound) = ent.grantee_node_id
        && *bound != requester_node_id
    {
        return Err(AppError::forbidden("entitlement bound to a different node"));
    }

    if let Some(ref cedar_text) = ent.cedar_policy {
        let now_ts = chrono::Utc::now().timestamp();
        // If the entitlement is already claimed by this same node (rejoin),
        // report use_count as 0 so the Cedar policy doesn't block the rejoin.
        let is_rejoin = ent.grantee_node_id.as_deref() == Some(&requester_node_id);
        let ctx = JoinContext {
            current_timestamp: now_ts,
            use_count: if is_rejoin { 0 } else { ent.use_count },
        };
        let decision = state.policy_engine.evaluate_entitlement_join(
            &ent.entitlement_id,
            &local_ticket.record.share_id,
            cedar_text,
            &ctx,
        );
        if !decision.allowed {
            return Err(AppError::forbidden(format!(
                "entitlement policy denied: {}",
                decision.reason
            )));
        }
    }

    Ok(ValidatedEntitlement {
        entitlement: ent,
        requester_node_id,
    })
}

// ── Step 3: Foreign entitlement claim ────────────────────────────────────────

pub async fn claim_remote_entitlement(
    state: &AppState,
    ticket: &DocTicket,
    ticket_str: &str,
    entitlement_id: &str,
) -> Result<Option<kinhive_protocol::OwnedWindow>, AppError> {
    let mut last_err: Option<String> = None;
    for node in &ticket.nodes {
        match crate::entitlement_claim::claim_entitlement_remote(
            &state.endpoint,
            node.clone(),
            ticket_str,
            entitlement_id,
        )
        .await
        {
            Ok(resp) => {
                if resp.ok {
                    return Ok(resp
                        .window
                        .as_deref()
                        .and_then(crate::entitlement_claim::decode_window));
                } else {
                    return Err(AppError::forbidden(format!(
                        "entitlement claim denied by {}: {}",
                        node.id,
                        resp.error.unwrap_or_else(|| "denied".into())
                    )));
                }
            }
            Err(e) => {
                last_err = Some(format!("{e:#}"));
                continue;
            }
        }
    }
    Err(AppError::forbidden(format!(
        "could not claim entitlement against any ticket node: {}",
        last_err.unwrap_or_else(|| "unknown".into())
    )))
}

// ── Step 4: Import ticket + start sync ───────────────────────────────────────

/// Download policy of a joined replica: only `meta:` entries stage while the
/// replica syncs. File content is fetched by read-sync through the
/// registry-backed downloader (`get_bytes_multi_source`), so it is trust
/// filtered and attributed per provider.
pub fn joined_space_policy() -> DownloadPolicy {
    DownloadPolicy::NothingExcept(vec![FilterKind::Prefix(bytes::Bytes::from_static(
        b"meta:",
    ))])
}

/// Import `ticket`'s namespace, apply [`joined_space_policy`] and start live
/// sync with the ticket's peers. The policy is set before sync starts so no
/// file entry is ever staged by the docs downloader.
async fn import_joined_replica(state: &AppState, ticket: DocTicket) -> anyhow::Result<Doc> {
    let DocTicket { capability, nodes } = ticket;
    let doc = state.docs.import_namespace(capability).await?;
    doc.set_download_policy(joined_space_policy()).await?;
    doc.start_sync(nodes).await?;
    Ok(doc)
}

pub async fn import_and_start_sync(
    state: &AppState,
    ticket: DocTicket,
) -> Result<ImportedDoc, AppError> {
    let doc_id = ticket.capability.id();
    if state
        .ticket_store
        .removed_share_ids()
        .await
        .map_err(|e| AppError::internal(format!("removal projection failed: {e}")))?
        .contains(&doc_id.to_string())
    {
        return Err(AppError::conflict(
            "share was removed on this peer and cannot be joined again",
        ));
    }
    let ticket_nodes = ticket.nodes.clone();
    let ticket_peer_ids: Vec<String> = ticket.nodes.iter().map(|n| n.id.to_string()).collect();

    let capability = match ticket.capability {
        iroh_docs::Capability::Write(_) => ShareCapability::Write,
        iroh_docs::Capability::Read(_) => ShareCapability::Read,
    };

    let events: Vec<_> = ticket_nodes
        .iter()
        .map(|node| {
            let node_id = node.id.to_string();
            crate::store::event_emitter::peer_event(
                node_id.clone(),
                crate::domain::peer_reducer::PeerEvent::Whitelisted {
                    node_id: node_id.clone(),
                },
            )
        })
        .collect();
    crate::store::event_emitter::emit_strict(&state.ticket_store, &events)
        .await
        .map_err(|e| AppError::internal(format!("failed to persist peer trust events: {e}")))?;

    for node_addr in &ticket_nodes {
        state.auth.allow(node_addr.id);
    }

    let doc = tokio::time::timeout(
        state.config.share_import_timeout,
        import_joined_replica(state, ticket),
    )
    .await
    .map_err(|_| AppError::timeout("share join timed out"))?
    .map_err(|e| {
        tracing::error!(error = %e, "failed to import ticket");
        AppError::bad_request("failed to import ticket")
    })?;

    spawn_sync_supervisor(doc.clone(), ticket_nodes, state.auth.clone());

    Ok(ImportedDoc {
        doc,
        capability,
        ticket_peer_ids,
    })
}

// ── Startup: resume live doc sync for joined shares ─────────────────────────

/// Re-establish live doc sync for every previously joined share that is not
/// removed.
///
/// [`import_and_start_sync`] starts live sync only at redeem time; without
/// this resume a process restart leaves the local doc replica frozen and the
/// mirror loop keeps reading stale entries. Removed Spaces are skipped
/// (SPACE-004): a removed Space must not resume.
pub async fn resume_joined_doc_syncs(state: &AppState, removed_share_ids: &BTreeSet<String>) {
    let joined = match state.ticket_store.list_joined().await {
        Ok(rows) => rows,
        Err(err) => {
            tracing::error!(error = %err, "failed to list joined tickets for sync resume");
            return;
        }
    };
    for row in joined {
        if removed_share_ids.contains(&row.share_id) {
            continue;
        }
        let ticket = parse_stored_doc_ticket(&row.ticket);
        let Some(ticket) = ticket else {
            tracing::warn!(share_id = %row.share_id, "skipping unparseable stored ticket");
            continue;
        };
        let nodes = ticket.nodes.clone();
        match tokio::time::timeout(
            state.config.share_import_timeout,
            import_joined_replica(state, ticket),
        )
        .await
        {
            Ok(Ok(doc)) => {
                spawn_sync_supervisor(doc, nodes, state.auth.clone());
            }
            Ok(Err(err)) => {
                tracing::error!(share_id = %row.share_id, error = %err, "failed to re-import doc for sync resume");
            }
            Err(_) => {
                tracing::warn!(share_id = %row.share_id, "doc re-import timed out during sync resume");
            }
        }
    }
}

/// Delay before the first re-dial of a joined space that has no live neighbor.
pub(crate) const NEIGHBOR_REDIAL_INITIAL: std::time::Duration = std::time::Duration::from_secs(5);
/// Upper bound of the re-dial backoff while a joined space stays without neighbors.
pub(crate) const NEIGHBOR_REDIAL_MAX: std::time::Duration = std::time::Duration::from_secs(60);
/// How long a started sync round may stay unfinished before the session is rebuilt.
const SYNC_ROUND_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);
/// Delay before the first rebuild of a stalled sync session.
const SESSION_REBUILD_INITIAL: std::time::Duration = std::time::Duration::from_secs(15);
/// Upper bound of the rebuild backoff while a space keeps stalling.
const SESSION_REBUILD_MAX: std::time::Duration = std::time::Duration::from_secs(300);
/// Period of the supervisor's housekeeping tick.
const SUPERVISOR_TICK: std::time::Duration = std::time::Duration::from_secs(1);

/// Wait before the next re-dial of a joined Space without live neighbors.
///
/// `base` is the deterministic ladder; the draw separates joiners that lost the
/// owner in the same instant. The floor is the first attempt's interval, so a
/// draw never dials sooner than [`NEIGHBOR_REDIAL_INITIAL`].
pub(crate) fn redial_wait(base: std::time::Duration, sample: f64) -> std::time::Duration {
    jittered(base, NEIGHBOR_REDIAL_INITIAL, JITTER_RATIO, sample)
}

/// Wait before the next session rebuild of a stalled joined Space.
///
/// Same rule as [`redial_wait`], floored at [`SESSION_REBUILD_INITIAL`].
fn rebuild_wait(base: std::time::Duration, sample: f64) -> std::time::Duration {
    jittered(base, SESSION_REBUILD_INITIAL, JITTER_RATIO, sample)
}

/// Whether any ticket peer currently holds a live gossip connection to us.
///
/// This is the supervisor's liveness input, and it is a *state* reading rather
/// than an event: the docs engine emits `NeighborUp`/`NeighborDown` as edges
/// that are never replayed, so a subscriber that attaches after the join's own
/// edge never learns the space is connected and re-dials a healthy peer
/// forever. A gossip connection, by contrast, is held for as long as the two
/// nodes are neighbours and is torn down within a tick of one of them leaving,
/// so polling it answers "is this space connected right now" without depending
/// on when the supervisor started listening.
fn has_live_gossip_peer(auth: &crate::auth::AuthHook, peers: &[iroh::EndpointAddr]) -> bool {
    peers.iter().any(|peer| {
        auth.live_connections(&peer.id)
            .iter()
            .any(|conn| conn.alpn() == iroh_gossip::ALPN)
    })
}

/// Keep a joined space connected to the peers its ticket names.
///
/// The joiner's live connection drops whenever the owner process restarts, and
/// the restarted owner has no address to dial the joiner back. While the space
/// has no live neighbor, this re-runs `start_sync` with the ticket's peers on a
/// bounded backoff; each run is a set-reconciliation sync, so entries written
/// while the space was disconnected replicate as well.
///
/// A sync round that ends without a finished exchange leaves the docs engine
/// with the `(space, peer)` pair marked as running, and the engine then drops
/// every later `start_sync` for that pair (iroh-docs#121). Re-dialing cannot
/// clear that marker, so a round that stays unfinished past
/// [`SYNC_ROUND_TIMEOUT`] rebuilds the session: `leave` drops the engine's
/// per-peer state for the space and `start_sync` registers it again, which is
/// what a process restart does for the whole node. The task ends with the
/// doc's event stream (docs engine shutdown).
pub fn spawn_sync_supervisor(
    doc: iroh_docs::api::Doc,
    peers: Vec<iroh::EndpointAddr>,
    auth: crate::auth::AuthHook,
) {
    if peers.is_empty() {
        return;
    }
    tokio::spawn(async move {
        use futures_util::StreamExt;
        use iroh_docs::engine::LiveEvent;
        use tokio::time::{Instant, MissedTickBehavior, interval};

        let mut events = match doc.subscribe().await {
            Ok(events) => events,
            Err(err) => {
                tracing::warn!(share_id = %doc.id(), error = %err, "failed to watch doc sync");
                return;
            }
        };
        let mut redial = NEIGHBOR_REDIAL_INITIAL;
        let mut next_redial = Instant::now() + redial;
        let mut rebuild = SESSION_REBUILD_INITIAL;
        let mut next_rebuild = Instant::now() + rebuild;
        let mut jitter = Jitter::for_task(seed_from_key(&doc.id().to_string()));
        let mut ticker = interval(SUPERVISOR_TICK);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);

        // Both call sites start live sync before spawning this task, so the
        // first round is already in flight; dialing again here would race it.
        // A round the supervisor did not start is simply not tracked for the
        // stall check, which matches what a `NeighborUp`-driven round did.
        let mut round: Option<Instant> = None;
        // Whether the space was connected on the previous tick, so a transition
        // to connected resets the backoff exactly once.
        let mut was_live = false;

        loop {
            tokio::select! {
                event = events.next() => match event {
                    Some(Ok(LiveEvent::SyncFinished(_))) => {
                        round = None;
                        rebuild = SESSION_REBUILD_INITIAL;
                    }
                    Some(_) => {}
                    None => return,
                },
                _ = ticker.tick() => {
                    let now = Instant::now();
                    let live = has_live_gossip_peer(&auth, &peers);
                    if live && !was_live {
                        // A live neighbor is the only thing that resets the
                        // re-dial backoff; a round that merely finished leaves
                        // it growing, so a space that keeps failing to reach
                        // its peer does not dial every few seconds forever.
                        redial = NEIGHBOR_REDIAL_INITIAL;
                        next_redial = now + redial_wait(redial, jitter.sample());
                    }
                    was_live = live;

                    let stalled = round
                        .is_some_and(|started| now.duration_since(started) >= SYNC_ROUND_TIMEOUT);
                    if stalled {
                        if now >= next_rebuild {
                            tracing::warn!(share_id = %doc.id(), "rebuilding a doc sync session whose last round never finished");
                            if let Err(err) = doc.leave().await {
                                tracing::warn!(share_id = %doc.id(), error = %err, "failed to leave the stalled doc session");
                            }
                            if let Err(err) = doc.start_sync(peers.clone()).await {
                                tracing::warn!(share_id = %doc.id(), error = %err, "failed to restart doc sync");
                            }
                            round = Some(now);
                            next_redial = now + redial_wait(redial, jitter.sample());
                            next_rebuild = now + rebuild_wait(rebuild, jitter.sample());
                            rebuild = (rebuild * 2).min(SESSION_REBUILD_MAX);
                        }
                    } else if round.is_none() && !live && now >= next_redial {
                        tracing::info!(share_id = %doc.id(), "re-dialing ticket peers of a joined space without live neighbors");
                        if let Err(err) = doc.start_sync(peers.clone()).await {
                            tracing::warn!(share_id = %doc.id(), error = %err, "failed to re-dial doc sync");
                        }
                        round = Some(now);
                        next_redial = now + redial_wait(redial, jitter.sample());
                        redial = (redial * 2).min(NEIGHBOR_REDIAL_MAX);
                    }
                }
            }
        }
    });
}

fn parse_stored_doc_ticket(raw: &str) -> Option<iroh_docs::DocTicket> {
    if let Ok(ticket) = raw.parse::<iroh_docs::DocTicket>() {
        return Some(ticket);
    }
    let doc_part = raw.rsplit_once('#')?.0;
    doc_part.parse::<iroh_docs::DocTicket>().ok()
}

// ── Step 5: Record peer grants ───────────────────────────────────────────────

pub async fn record_peer_grants(
    state: &AppState,
    imported: &ImportedDoc,
    entitlement: Option<&ValidatedEntitlement>,
) -> Result<(), AppError> {
    use crate::domain::grant_reducer::GrantEvent;
    use crate::services::window_service;

    let ent_id = entitlement.map(|e| e.entitlement.entitlement_id.clone());
    let share_id_str = imported.doc.id().to_string();
    let our_node_id = state.our_node_id.clone();
    let capability = match imported.capability {
        ShareCapability::Read => "Read".to_string(),
        ShareCapability::Write => "Write".to_string(),
    };
    let mut events = Vec::new();
    let mut created: Vec<String> = Vec::new();

    for peer_id in &imported.ticket_peer_ids {
        let existing = state
            .ticket_store
            .projected_active_peer_grant_for_node_share(peer_id, &share_id_str)
            .await
            .map_err(|e| AppError::internal(format!("grant lookup failed: {e}")))?;

        if existing.is_some() {
            continue;
        }

        let grant_id = window_service::new_grant_id();
        events.push(crate::store::event_emitter::peer_event(
            peer_id,
            crate::domain::peer_reducer::PeerEvent::GrantCreated {
                node_id: peer_id.clone(),
                share_id: share_id_str.clone(),
                capability: capability.clone(),
                entitlement_id: ent_id.clone(),
                grant_id: grant_id.clone(),
                epoch: 0,
            },
        ));
        events.push(window_service::grant_event(
            &grant_id,
            GrantEvent::Created {
                node_id: peer_id.clone(),
                share_id: share_id_str.clone(),
                capability: capability.clone(),
                entitlement_id: ent_id.clone(),
                epoch: 0,
                write_scope: None,
            },
        ));
        created.push(grant_id);

        // Per-space directional trust: the provider grants us trust to
        // discover and sync this space.
        events.push(crate::store::event_emitter::trust_event(
            format!("{peer_id}:{our_node_id}"),
            crate::domain::trust_reducer::TrustEvent::SpaceTrustGranted {
                granter_node_id: peer_id.clone(),
                grantee_node_id: our_node_id.clone(),
                space_id: share_id_str.clone(),
                capabilities: crate::domain::trust_reducer::TrustCaps {
                    can_discover: true,
                    can_sync_from: true,
                },
            },
        ));
    }

    if !events.is_empty() {
        emit_strict(&state.ticket_store, &events)
            .await
            .map_err(|e| AppError::internal(format!("failed to record peer grant events: {e}")))?;
    }

    // A node that holds this Space's signing material mints the cycle-0 window
    // and keeps it as the holder; a read-only joiner holds no `K` and issues
    // nothing.
    for grant_id in &created {
        window_service::register_grant(&state.deny_snapshot, grant_id, 0);
        let Some(record) = state
            .ticket_store
            .materialize_grant(grant_id)
            .await
            .map_err(|e| AppError::internal(format!("grant record lookup failed: {e}")))?
        else {
            continue;
        };
        let context = window_service::IssuerContext {
            store: &state.ticket_store,
            docs: &state.docs,
            device: state.endpoint.secret_key(),
        };
        let window = window_service::ensure_cycle_zero(
            &context,
            &state.grant_locks,
            &record,
            window_service::now_secs(),
        )
        .await
        .map_err(|e| AppError::internal(format!("cycle-0 window issuance failed: {e}")))?;
        drop(window);
    }

    Ok(())
}

// ── Step 6: Setup root path + watcher/read-sync ──────────────────────────────

pub async fn setup_root_path(
    state: Arc<AppState>,
    doc_id: crate::domain::space::SpaceId,
    capability: ShareCapability,
    input_root_path: Option<String>,
) -> Result<Option<String>, AppError> {
    // Always honour the joiner's requested root path. The previous behaviour
    // read `meta:rootPath` from the Iroh doc for Write joins, but that key
    // stores the *owner's* local path which is meaningless on a different peer.
    let root_path = input_root_path;

    if let Some(ref path) = root_path {
        // Both Read and Write joiners receive content into this directory, so
        // validate it as a download target regardless of capability.
        crate::fs::validate_root_path(
            PathBuf::from(path).as_path(),
            RootPathPurpose::DownloadTarget,
        )
        .map_err(|err| AppError::bad_request(format!("invalid rootPath: {err}")))?;
    }

    if let Some(ref path) = root_path {
        if capability == ShareCapability::Write {
            // Generate a per-space author for the joiner so their writes are
            // attributable to a space-scoped identity (no cross-space correlation).
            let author_id = state.docs.author_create().await.map_err(|e| {
                AppError::internal(format!("failed to create per-space author: {e}"))
            })?;
            state
                .mirror_state
                .upsert_space_author(&doc_id.to_string(), &author_id.to_string())
                .await
                .map_err(|e| AppError::internal(format!("failed to persist space author: {e}")))?;

            start_bidirectional_sync(state.clone(), doc_id, PathBuf::from(path), "shareJoin").await;
        } else {
            state
                .mirror_state
                .upsert_read_mirror_root(&doc_id.to_string(), path)
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, "failed to persist read mirror root");
                    AppError::internal(format!("failed to persist read mirror root: {e}"))
                })?;
            start_read_sync_background(state.clone(), doc_id, PathBuf::from(path)).await;
        }
    }

    Ok(root_path)
}

// ── Step 7: Consume local ticket (bind + increment) ─────────────────────────

pub async fn consume_local_ticket(
    state: &AppState,
    local_ticket: &ValidatedLocalTicket,
) -> Result<Option<String>, AppError> {
    if local_ticket.already_bound {
        return Ok(Some(local_ticket.record.id.clone()));
    }

    if ticket_has_consumer_binding(
        state,
        &local_ticket.record.id,
        &local_ticket.consumer_peer_id,
    )
    .await
    {
        return Ok(Some(local_ticket.record.id.clone()));
    }

    emit_one_strict(
        &state.ticket_store,
        ticket_event(
            &local_ticket.record.id,
            TicketEvent::ConsumerBound {
                consumer_peer_id: local_ticket.consumer_peer_id.clone(),
            },
        ),
    )
    .await
    .map_err(|e| AppError::internal(format!("failed to record ticket consumption: {e}")))?;

    Ok(Some(local_ticket.record.id.clone()))
}

// ── Step 8: Finalize — claim entitlement, record joined ticket, activity ─────

pub async fn finalize_join(
    state: &AppState,
    doc_id: crate::domain::space::SpaceId,
    raw_ticket: String,
    root_path: Option<String>,
    capability: ShareCapability,
    consumed_ticket_id: Option<String>,
    entitlement: Option<&ValidatedEntitlement>,
) -> Result<Share, AppError> {
    if let Some(ent) = entitlement
        && ent.entitlement.grantee_node_id.as_deref() != Some(&ent.requester_node_id)
    {
        emit_one_strict(
            &state.ticket_store,
            ticket_event(
                consumed_ticket_id
                    .as_deref()
                    .unwrap_or(&ent.entitlement.issued_ticket_id),
                TicketEvent::EntitlementClaimed {
                    entitlement_id: ent.entitlement.entitlement_id.clone(),
                    claimer_node_id: ent.requester_node_id.clone(),
                },
            ),
        )
        .await
        .map_err(|e| AppError::internal(format!("failed to record entitlement claim: {e}")))?;
    }

    let joined_id = crate::ticket_store::next_ticket_id(state);
    let joined_record = StoredJoinedTicket {
        id: joined_id.clone(),
        share_id: doc_id.to_string(),
        ticket: raw_ticket,
        joined_at: chrono::Utc::now().to_rfc3339(),
        root_path: root_path.clone(),
        issued_ticket_id: consumed_ticket_id,
    };
    state
        .ticket_store
        .insert_joined(&joined_record)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "failed to persist joined ticket");
            AppError::internal(format!("failed to persist joined ticket: {e}"))
        })?;

    state
        .record_activity(
            ActivityEventKind::ShareJoined,
            format!("Joined share {}", doc_id),
            Some(doc_id.to_string()),
            None,
            Some(joined_id),
        )
        .await;

    Ok(Share {
        id: doc_id.to_string(),
        name: None,
        created_at: None,
        root_path,
        capability,
        auto_granted_peers: None,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicU64;

    use tempfile::{TempDir, tempdir};

    use super::*;
    use crate::auth::AuthHook;
    use crate::store::activity::ActivityStore;
    use crate::store::mirror_state::MirrorStateStore;
    use crate::store::ticket_store::SqliteTicketStore;
    use crate::ticket_policy::TicketPolicyEngine;

    struct TestJoinState {
        state: Arc<AppState>,
        data_dir: TempDir,
    }

    impl TestJoinState {
        async fn new() -> Self {
            let data_dir = tempdir().expect("temp dir");
            let path = data_dir.path();

            std::fs::create_dir_all(path.join("blobs")).unwrap();
            std::fs::create_dir_all(path.join("docs")).unwrap();

            let auth_hook = AuthHook::new();
            let endpoint = iroh::Endpoint::builder(iroh::endpoint::presets::N0)
                .relay_mode(iroh::RelayMode::Disabled)
                .hooks(auth_hook.clone())
                .bind()
                .await
                .expect("bind endpoint");

            let fs_store = iroh_blobs::store::fs::FsStore::load(path.join("blobs"))
                .await
                .expect("blob store");
            let blobs_store: iroh_blobs::api::Store = fs_store.into();

            let gossip = iroh_gossip::net::Gossip::builder().spawn(endpoint.clone());
            let docs = iroh_docs::protocol::Docs::persistent(path.join("docs"))
                .spawn(endpoint.clone(), blobs_store.clone(), gossip)
                .await
                .expect("docs");
            let docs_api = Arc::new(docs.api().clone());

            let mirror_state = Arc::new(
                MirrorStateStore::load(path.join("mirror_state.sqlite3"))
                    .await
                    .unwrap(),
            );
            let ticket_store = Arc::new(
                SqliteTicketStore::load(path.join("tickets.sqlite3"))
                    .await
                    .unwrap(),
            );
            let policy_engine = Arc::new(TicketPolicyEngine::new().unwrap());

            let blob_share_index = crate::blob_auth::BlobShareIndex::new();
            let watcher_manager = crate::fs::WatcherManager::new(
                docs_api.clone(),
                mirror_state.clone(),
                blob_share_index.clone(),
            );
            let read_sync = Arc::new(crate::sync::ReadSyncManager::new());

            auth_hook.set_grant_store(ticket_store.clone());

            let config = crate::config::AppConfig::default();
            let content_fetcher =
                crate::sync::multi_source_download::ContentFetcher::new(&endpoint, &config);
            let space_v2 = crate::services::space_v2::SpaceV2Service::load(
                ticket_store.clone(),
                data_dir.path(),
                false,
            )
            .await
            .unwrap();
            let state = Arc::new(AppState {
                config: config.clone(),
                our_node_id: endpoint.id().to_string(),
                endpoint,
                docs: docs_api,
                blobs: blobs_store,
                watchers: watcher_manager,
                auth: auth_hook,
                mirror_state,
                read_sync,
                ticket_store,
                policy_engine,
                activity_store: Arc::new(tokio::sync::Mutex::new(ActivityStore::new(200))),
                diagnostics_client_events: crate::store::diagnostics::DiagnosticsClientEvents::new(
                    100,
                ),
                ticket_seq: Arc::new(AtomicU64::new(1)),
                content_providers:
                    crate::store::content_provider_registry::ContentProviderRegistry::new(),
                download_stats: crate::store::content_provider_registry::DownloadStatsTracker::new(
                ),
                content_fetcher,
                blob_share_index,
                data_dir: data_dir.path().to_path_buf(),
                retry_ledger: crate::sync::PeerRetryLedger::new(config.provider_failure_threshold),
                blob_demotions: crate::sync::BlobDemotionSet::new(),
                expiry_notify: Arc::new(tokio::sync::Notify::new()),
                compaction_tracker: Arc::new(crate::services::compaction::IdleTracker::new()),
                blob_reclaim: Arc::new(crate::services::blob_reclaim::BlobReclaim::new()),
                deny_snapshot: Arc::new(crate::store::deny_snapshot::DenySnapshot::loaded_empty()),
                grant_locks: crate::services::window_service::GrantLocks::default(),
                space_issuing: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                space_shadow: crate::space_shadow::SpaceShadow::start().0,
                space_v2,
            });

            Self { state, data_dir }
        }
    }

    #[tokio::test]
    async fn setup_root_path_propagates_read_mirror_root_persistence_error() {
        let ctx = TestJoinState::new().await;
        let doc = ctx.state.docs.create().await.unwrap();
        let doc_id = crate::space_id_from_namespace(doc.id());

        let mirror_root = ctx.data_dir.path().join("mirror-root");
        std::fs::create_dir_all(&mirror_root).unwrap();
        let root_path = mirror_root.to_string_lossy().into_owned();

        {
            let conn = rusqlite::Connection::open(ctx.state.mirror_state.db_path()).unwrap();
            conn.execute_batch(
                "CREATE TRIGGER fail_read_mirror_insert
                 BEFORE INSERT ON read_mirror_configs
                 BEGIN
                     SELECT RAISE(ABORT, 'injected read_mirror_configs failure');
                 END;",
            )
            .unwrap();
        }

        let err = setup_root_path(
            ctx.state.clone(),
            doc_id,
            ShareCapability::Read,
            Some(root_path.clone()),
        )
        .await
        .expect_err("persistence error should propagate");
        assert!(
            matches!(err, AppError::Internal(ref msg) if msg.contains("failed to persist read mirror root")),
            "unexpected error: {err:?}"
        );
        assert!(
            ctx.state
                .read_sync
                .get_progress(&doc_id.to_string())
                .await
                .is_none(),
            "background read sync must not start when persistence fails"
        );
        assert!(
            ctx.state
                .mirror_state
                .get_read_mirror_root(&doc_id.to_string())
                .await
                .unwrap()
                .is_none()
        );

        {
            let conn = rusqlite::Connection::open(ctx.state.mirror_state.db_path()).unwrap();
            conn.execute_batch("DROP TRIGGER fail_read_mirror_insert;")
                .unwrap();
        }

        let persisted = setup_root_path(
            ctx.state.clone(),
            doc_id,
            ShareCapability::Read,
            Some(root_path.clone()),
        )
        .await
        .expect("retry after clearing failure should succeed");
        assert_eq!(persisted.as_deref(), Some(root_path.as_str()));
        assert_eq!(
            ctx.state
                .mirror_state
                .get_read_mirror_root(&doc_id.to_string())
                .await
                .unwrap()
                .as_deref(),
            Some(root_path.as_str())
        );

        ctx.state.read_sync.stop_all().await;
    }

    #[tokio::test]
    async fn finalize_join_propagates_joined_ticket_persistence_error() {
        let ctx = TestJoinState::new().await;
        let doc = ctx.state.docs.create().await.unwrap();
        let doc_id = crate::space_id_from_namespace(doc.id());

        {
            let conn = ctx.state.ticket_store.connection().await;
            conn.execute_batch(
                "CREATE TRIGGER fail_joined_tickets_insert
                 BEFORE INSERT ON joined_tickets
                 BEGIN
                     SELECT RAISE(ABORT, 'injected joined_tickets failure');
                 END;",
            )
            .unwrap();
        }

        let Err(err) = finalize_join(
            &ctx.state,
            doc_id,
            "raw-ticket-string".to_string(),
            Some("/tmp/test-root".to_string()),
            ShareCapability::Read,
            Some("t-consumed".to_string()),
            None,
        )
        .await
        else {
            panic!("joined ticket persistence error should propagate");
        };
        assert!(
            matches!(err, AppError::Internal(ref msg) if msg.contains("failed to persist joined ticket")),
            "unexpected error: {err:?}"
        );
        assert!(
            ctx.state
                .ticket_store
                .list_joined()
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            ctx.state.activity_events().await.is_empty(),
            "ShareJoined activity must not be recorded when insert_joined fails"
        );

        {
            let conn = ctx.state.ticket_store.connection().await;
            conn.execute_batch("DROP TRIGGER fail_joined_tickets_insert;")
                .unwrap();
        }

        let share = finalize_join(
            &ctx.state,
            doc_id,
            "raw-ticket-string".to_string(),
            Some("/tmp/test-root".to_string()),
            ShareCapability::Read,
            Some("t-consumed".to_string()),
            None,
        )
        .await
        .expect("retry after clearing failure should succeed");
        assert_eq!(share.id, doc_id.to_string());

        let joined = ctx.state.ticket_store.list_joined().await.unwrap();
        assert_eq!(joined.len(), 1);
        assert_eq!(joined[0].share_id, doc_id.to_string());
        assert_eq!(joined[0].issued_ticket_id.as_deref(), Some("t-consumed"));

        let events = ctx.state.activity_events().await;
        assert_eq!(events.len(), 1);
        let event_json = serde_json::to_value(&events[0]).unwrap();
        assert_eq!(event_json["kind"], "share_joined");
        assert_eq!(event_json["shareId"], doc_id.to_string());
    }

    /// The re-dial wait draws around the deterministic ladder and never dials
    /// sooner than the first attempt's interval.
    ///
    /// Spec: specs/sync-reconciliation.md § "Watcher Restoration on Startup" (SYNC-019)
    #[test]
    fn the_redial_wait_stays_inside_the_jitter_band() {
        let floor = NEIGHBOR_REDIAL_INITIAL;
        let ceiling = NEIGHBOR_REDIAL_MAX.mul_f64(1.0 + JITTER_RATIO);
        for sample in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let at_floor = redial_wait(floor, sample);
            assert!(
                at_floor >= floor && at_floor <= ceiling,
                "sample {sample} at the first interval gave {at_floor:?}"
            );
            let at_cap = redial_wait(NEIGHBOR_REDIAL_MAX, sample);
            assert!(
                at_cap >= floor && at_cap <= ceiling,
                "sample {sample} at the cap gave {at_cap:?}"
            );
        }
        assert_eq!(
            redial_wait(floor, 0.0),
            floor,
            "the downward draw is floored at the first interval"
        );
    }

    /// The rebuild wait follows the same rule, floored at its own first interval.
    ///
    /// Spec: specs/sync-reconciliation.md § "Watcher Restoration on Startup" (SYNC-019)
    #[test]
    fn the_rebuild_wait_stays_inside_the_jitter_band() {
        let floor = SESSION_REBUILD_INITIAL;
        let ceiling = SESSION_REBUILD_MAX.mul_f64(1.0 + JITTER_RATIO);
        for sample in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let at_floor = rebuild_wait(floor, sample);
            assert!(
                at_floor >= floor && at_floor <= ceiling,
                "sample {sample} at the first interval gave {at_floor:?}"
            );
            let at_cap = rebuild_wait(SESSION_REBUILD_MAX, sample);
            assert!(
                at_cap >= floor && at_cap <= ceiling,
                "sample {sample} at the cap gave {at_cap:?}"
            );
        }
        assert_eq!(
            rebuild_wait(floor, 0.0),
            floor,
            "the downward draw is floored at the first interval"
        );
    }

    /// Joiners that lost the owner in the same tick draw different waits, so
    /// they do not re-dial in one burst.
    ///
    /// Spec: specs/sync-reconciliation.md § "Watcher Restoration on Startup" (SYNC-019)
    #[test]
    fn joiners_losing_the_owner_together_do_not_wait_the_same() {
        let mut jitter = Jitter::from_seed(3);
        let mut waits: Vec<std::time::Duration> = (0..8)
            .map(|_| redial_wait(NEIGHBOR_REDIAL_MAX, jitter.sample()))
            .collect();
        waits.sort();
        waits.dedup();
        assert!(
            waits.len() > 1,
            "eight joiners must not share one re-dial wait, got {waits:?}"
        );
    }
}
