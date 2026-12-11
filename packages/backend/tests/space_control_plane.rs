//! The production Space control plane: the deny snapshot, issuance, renewal,
//! the mount and receipt admission.
//!
//! These tests drive real in-process nodes: a grant and its cycle-0 window come
//! from the real invite/claim path, and a renewal travels the real
//! `/kinhive/space/0` connection. Service-level assertions use the same store
//! and issuer a production node runs.
//!
//! Spec: specs/authorization.md § "Space Control Plane"

mod common;

use std::collections::BTreeSet;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use common::issue_ticket_helper::issue_ticket;
use common::share_ticket_flow::{create_share, join_share_raw};
use common::support::{TestNode, post_json};
use http::StatusCode;
use iroh::SecretKey;
use iroh::endpoint::RecvStream;
use iroh::protocol::Router;
use kinhive_backend::auth::{AuthHook, AuthMode};
use kinhive_backend::protocol::coverage::HeldPublications;
use kinhive_backend::protocol::space::{SpaceDispatch, renew_window_remote};
use kinhive_backend::services::window_service::{
    self, GrantLocks, IssuerContext, new_grant_id, renewal_due_at, renewal_is_due, renewal_jitter,
    renewal_retry_wait,
};
use kinhive_backend::store::deny_snapshot::DenySnapshot;
use kinhive_protocol::frozen::{FrozenReceiptBody, RECEIPT_VERSION, sign_receipt};
use kinhive_protocol::{
    AcceptConfig, DenyKey, DenyView, DeviceCertificate, OwnedWindow, OwnedWindowBody, Proof,
    ReceiptRights, ScopeEntry, SpaceAcceptLoop, SpaceId, SpaceRequest, WINDOW_VERSION, WindowError,
    WindowRights, WriteScope, encode_request_frame, encode_window_hex, sign_window, verify_window,
};
use tower::ServiceExt;

/// The claim payload cap the owner advertises (`MAX_PAYLOAD_BYTES`).
const CLAIM_PAYLOAD_CAP: usize = 64 * 1024;

fn now() -> u64 {
    window_service::now_secs()
}

/// Creates an owner, one Space and a joined peer; returns both nodes and the
/// join response.
async fn joined_pair() -> anyhow::Result<(TestNode, TestNode, String)> {
    let owner = TestNode::start().await?;
    let joiner = TestNode::start().await?;
    let share = create_share(&owner, "space-control-plane", None).await?;
    let share_id = share["id"].as_str().expect("share id").to_string();
    let issued = issue_ticket(&owner, &share_id, "Read").await?;
    let invite = issued["invite"].as_str().expect("invite").to_string();
    let ent_id = issued["entitlementId"]
        .as_str()
        .expect("entitlement")
        .to_string();
    let (status, body) = join_share_raw(&joiner, &invite, &ent_id, None).await?;
    anyhow::ensure!(status == StatusCode::OK, "join failed: {body}");
    Ok((owner, joiner, share_id))
}

/// The one grant record a fresh join produced on `node`.
///
/// A holder keeps the received window under the issuer's grant id, so a joiner
/// holds two streams: its own grant record and the window it received. Only a
/// record with a `Created` event is a grant this node knows.
async fn only_grant(
    node: &TestNode,
) -> anyhow::Result<kinhive_backend::store::window_store::GrantRecord> {
    let records: Vec<_> = node
        .state
        .ticket_store
        .list_grant_records()
        .await?
        .into_iter()
        .filter(|record| record.state.is_known())
        .collect();
    anyhow::ensure!(!records.is_empty(), "no grant record");
    anyhow::ensure!(
        records.len() == 1,
        "expected one grant record, got {}",
        records.len()
    );
    Ok(records.into_iter().next().expect("one record"))
}

fn issuer_context<'a>(
    state: &'a kinhive_backend::AppState,
    device: &'a SecretKey,
) -> IssuerContext<'a> {
    IssuerContext {
        store: &state.ticket_store,
        docs: &state.docs,
        device,
    }
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-050]
#[tokio::test(flavor = "multi_thread")]
async fn grant_epoch_is_carried_by_the_snapshot() -> anyhow::Result<()> {
    let (owner, joiner, _) = joined_pair().await?;
    let record = only_grant(&owner).await?;
    let key = record.grant_key().expect("grant key");
    assert_eq!(owner.state.deny_snapshot.grant_epoch(&key), Some(0));
    assert_eq!(record.state.epoch, 0);
    assert_eq!(record.state.node_id, joiner.state.our_node_id);
    owner.close().await;
    joiner.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-050]
#[tokio::test(flavor = "multi_thread")]
async fn revoked_grant_denies_every_line() -> anyhow::Result<()> {
    let (owner, joiner, _) = joined_pair().await?;
    let record = only_grant(&owner).await?;
    let key = record.grant_key().expect("grant key");
    let device_key = owner.state.endpoint.secret_key().clone();
    let space = SpaceId::from_str(&record.state.share_id).expect("space id");

    // Two signed windows of two different lines of the same grant.
    let holder = joiner.state.endpoint.id();
    let certificate = record.state.certificate.clone().expect("certificate");
    let mut windows = Vec::new();
    for line in [[0x41u8; 16], [0x42u8; 16]] {
        let body = OwnedWindowBody {
            version: WINDOW_VERSION,
            anchor: space,
            certificate: certificate.clone(),
            holder,
            rights: WindowRights::fetch_read(),
            write_scope: None::<WriteScope>,
            not_before: now().saturating_sub(60),
            expiry: now().saturating_add(600),
            capability_id: window_service::new_id_16(),
            line_id: line,
            grant_id: key,
            cycle: 0,
            epoch: 0,
            predecessor: None,
            extension: None,
        };
        windows.push(sign_window(body, &device_key).expect("sign window"));
    }
    for window in &windows {
        assert!(
            verify_window(window, &holder, now(), 300, &*owner.state.deny_snapshot).is_ok(),
            "a window of a live grant verifies"
        );
    }

    owner.state.deny_snapshot.close_grant(
        key,
        &record.state.node_id,
        &record.state.share_id,
        now() + 3600,
    );
    for window in &windows {
        assert!(
            verify_window(window, &holder, now(), 300, &*owner.state.deny_snapshot).is_err(),
            "one grant entry denies every line it issued"
        );
    }
    owner.close().await;
    joiner.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-050]
#[tokio::test(flavor = "multi_thread")]
async fn deny_snapshot_rebuild_failure_refuses_startup() -> anyhow::Result<()> {
    let owner = TestNode::start().await?;

    // A fresh snapshot admits nothing until it has loaded.
    let unloaded = DenySnapshot::new();
    let sample = sample_window();
    assert!(
        verify_window(&sample, &sample.body().holder, now(), 300, &unloaded).is_err(),
        "an unloaded snapshot refuses every window"
    );

    // A store that cannot be read fails the rebuild, and the snapshot stays
    // unloaded — which is what refuses startup.
    {
        let conn = rusqlite::Connection::open(owner.path().join("tickets.sqlite3"))?;
        conn.execute("DROP TABLE events", [])?;
    }
    assert!(
        unloaded
            .rebuild(&owner.state.ticket_store, now())
            .await
            .is_err(),
        "a rebuild over an unreadable store must fail"
    );
    assert!(
        !unloaded.is_loaded(),
        "a failed rebuild leaves the snapshot unloaded"
    );
    assert!(
        DenyView::current_epoch(&unloaded, [1u8; 16]).is_none(),
        "an unloaded snapshot knows no grant"
    );
    owner.close().await;
    Ok(())
}

/// A window signed by a throwaway owner, for snapshot-only assertions.
fn sample_window() -> OwnedWindow {
    window_for_grant(
        [3u8; 16],
        now().saturating_sub(60),
        now().saturating_add(600),
    )
}

/// A self-consistent window: its certificate, device and signature all agree,
/// so the crate's signature check passes and only the check under test can
/// refuse it.
fn window_for_grant(grant_id: [u8; 16], not_before: u64, expiry: u64) -> OwnedWindow {
    let anchor = SecretKey::generate();
    let device = SecretKey::generate();
    let holder = SecretKey::generate();
    let certificate = DeviceCertificate::issue(&anchor, &device, vec![1u8; 8]).expect("cert");
    let body = OwnedWindowBody {
        version: WINDOW_VERSION,
        anchor: SpaceId::from_bytes(*anchor.public().as_bytes()),
        certificate,
        holder: holder.public(),
        rights: WindowRights::fetch_read(),
        write_scope: None::<WriteScope>,
        not_before,
        expiry,
        capability_id: [1u8; 16],
        line_id: [2u8; 16],
        grant_id,
        cycle: 0,
        epoch: 0,
        predecessor: None,
        extension: None,
    };
    sign_window(body, &device).expect("window")
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-050]
#[tokio::test(flavor = "multi_thread")]
async fn revoked_grant_entry_is_pruned_after_its_last_window_expires() -> anyhow::Result<()> {
    let owner = TestNode::start().await?;
    let snapshot = DenySnapshot::loaded_empty();
    let key = [7u8; 16];
    snapshot.close_grant(key, "peer-a", "space-a", 1_000);
    assert!(DenyView::is_denied(&snapshot, DenyKey::Grant(key)));
    assert_eq!(
        snapshot.denied_spaces("peer-a"),
        BTreeSet::from(["space-a".to_string()])
    );

    snapshot.prune_expired(999);
    assert!(DenyView::is_denied(&snapshot, DenyKey::Grant(key)));
    snapshot.prune_expired(1_000);
    assert!(
        !DenyView::is_denied(&snapshot, DenyKey::Grant(key)),
        "an entry is pruned at its prune time"
    );
    assert!(snapshot.denied_spaces("peer-a").is_empty());
    owner.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-046]
#[tokio::test(flavor = "multi_thread")]
async fn grant_removal_denies_the_grant_in_the_same_batch() -> anyhow::Result<()> {
    let (owner, joiner, share_id) = joined_pair().await?;
    let record = only_grant(&owner).await?;
    let key = record.grant_key().expect("grant key");

    let body = serde_json::json!({ "peerId": joiner.state.our_node_id }).to_string();
    let response = owner
        .app
        .clone()
        .oneshot(post_json("/api/peers/revoke", body)?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);

    // The batch appended `GrantRevoked` on the peer stream and `GrantClosed` on
    // the grant stream together; the in-memory snapshot reflects both.
    let stream = owner
        .state
        .ticket_store
        .load_stream(&format!("peer:{}", joiner.state.our_node_id), None)
        .await?;
    assert!(
        stream
            .iter()
            .any(|event| event.event_type == "GrantRevoked")
    );
    let closed = owner
        .state
        .ticket_store
        .load_stream(&format!("grant:{}", record.grant_id), None)
        .await?;
    assert!(closed.iter().any(|event| event.event_type == "GrantClosed"));
    assert!(
        DenyView::is_denied(owner.state.deny_snapshot.as_ref(), DenyKey::Grant(key)),
        "the removal denies the grant without waiting for a restart"
    );
    assert!(owner.state.deny_snapshot.grant_epoch(&key).is_none());
    let _ = share_id;
    owner.close().await;
    joiner.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-046]
#[tokio::test(flavor = "multi_thread")]
async fn grant_creation_mints_cycle_zero_once() -> anyhow::Result<()> {
    let (owner, joiner, _) = joined_pair().await?;
    let record = only_grant(&owner).await?;
    let line = record.state.line_ids();
    assert_eq!(line.len(), 1, "rung 3b mints one line per grant");
    let first = record
        .state
        .window_at(&line[0], 0)
        .expect("cycle 0")
        .clone();

    let device = owner.state.endpoint.secret_key().clone();
    let locks = GrantLocks::default();
    let context = issuer_context(&owner.state, &device);
    let again = window_service::ensure_cycle_zero(&context, &locks, &record, now())
        .await?
        .expect("an existing window is returned");
    assert_eq!(
        again.body().capability_id,
        first.body().capability_id,
        "a second mint returns the window already issued"
    );
    let rebuilt = owner
        .state
        .ticket_store
        .materialize_grant(&record.grant_id)
        .await?
        .expect("record");
    assert_eq!(
        rebuilt
            .state
            .windows
            .iter()
            .filter(|window| window.body().cycle == 0)
            .count(),
        1,
        "the store holds one cycle-0 window"
    );
    owner.close().await;
    joiner.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-044]
#[tokio::test(flavor = "multi_thread")]
async fn claim_response_carries_the_window_and_old_joiners_ignore_it() -> anyhow::Result<()> {
    let (owner, joiner, _) = joined_pair().await?;
    let owner_record = only_grant(&owner).await?;
    let owner_window = owner_record
        .state
        .windows
        .first()
        .expect("the owner minted cycle 0")
        .clone();

    // The holder stored the same artefact from the claim response.
    let held = joiner.state.ticket_store.newest_held_windows().await?;
    assert_eq!(held.len(), 1);
    assert_eq!(
        held[0].body().capability_id,
        owner_window.body().capability_id
    );
    assert_eq!(held[0].body().grant_id, owner_window.body().grant_id);

    // A response written before the field existed still decodes, and one with
    // it round-trips.
    let legacy: kinhive_backend::entitlement_claim::EntitlementClaimResponse =
        serde_json::from_str(r#"{"ok":true,"shareId":"s","capability":"Read"}"#)?;
    assert!(legacy.window.is_none());
    let encoded = encode_window_hex(&owner_window).expect("encode");
    let shaped = serde_json::json!({
        "ok": true,
        "shareId": "s",
        "capability": "Read",
        "window": encoded,
    });
    let decoded: kinhive_backend::entitlement_claim::EntitlementClaimResponse =
        serde_json::from_value(shaped)?;
    let round_trip =
        kinhive_backend::entitlement_claim::decode_window(decoded.window.as_deref().unwrap())
            .expect("decode");
    assert_eq!(round_trip, owner_window);
    owner.close().await;
    joiner.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-044]
#[tokio::test(flavor = "multi_thread")]
async fn largest_window_fits_the_claim_payload_cap() -> anyhow::Result<()> {
    let anchor = SecretKey::generate();
    let device = SecretKey::generate();
    let certificate = DeviceCertificate::issue(&anchor, &device, vec![0u8; 32]).expect("cert");
    let entries: Vec<ScopeEntry> = (0..4)
        .map(|_| ScopeEntry::plain(vec![b'a'; 1000]).expect("entry"))
        .collect();
    let body = OwnedWindowBody {
        version: WINDOW_VERSION,
        anchor: SpaceId::from_bytes(*anchor.public().as_bytes()),
        certificate,
        holder: SecretKey::generate().public(),
        rights: WindowRights::fetch_read_write(),
        write_scope: Some(WriteScope::new(entries).expect("scope")),
        not_before: now(),
        expiry: now() + 600,
        capability_id: [1u8; 16],
        line_id: [2u8; 16],
        grant_id: [3u8; 16],
        cycle: 0,
        epoch: 0,
        predecessor: None,
        extension: None,
    };
    let window = sign_window(body, &device).expect("window");
    let encoded = encode_window_hex(&window).expect("encode");
    assert!(
        encoded.len() <= CLAIM_PAYLOAD_CAP,
        "the largest window encodes to {} bytes, over the {CLAIM_PAYLOAD_CAP}-byte claim cap",
        encoded.len()
    );
    assert!(
        encoded.len() > 4_000,
        "the fixture is a maximal window, got {} bytes",
        encoded.len()
    );
    Ok(())
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-044]
#[tokio::test(flavor = "multi_thread")]
async fn read_only_node_does_not_issue() -> anyhow::Result<()> {
    let (owner, joiner, _) = joined_pair().await?;
    let record = only_grant(&joiner).await?;
    assert_eq!(record.state.node_id, owner.state.our_node_id);

    let device = joiner.state.endpoint.secret_key().clone();
    let locks = GrantLocks::default();
    let context = issuer_context(&joiner.state, &device);
    let window = window_service::ensure_cycle_zero(&context, &locks, &record, now()).await?;
    assert!(
        window.is_none(),
        "a node holding only a read capability holds no K and issues nothing"
    );
    let rebuilt = joiner
        .state
        .ticket_store
        .materialize_grant(&record.grant_id)
        .await?
        .expect("record");
    assert!(rebuilt.state.certificate.is_none());
    owner.close().await;
    joiner.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-049]
#[tokio::test(flavor = "multi_thread")]
async fn grant_record_keeps_the_plaintext_scope_once() -> anyhow::Result<()> {
    let (owner, joiner, _) = joined_pair().await?;
    let record = only_grant(&owner).await?;
    // A read grant is whole-Space: no plaintext prefix exists to copy, and the
    // window carries no scope at all.
    assert!(
        record.state.write_scope.is_none(),
        "None is the whole Space"
    );
    let window = record.state.windows.first().expect("window");
    assert!(window.body().write_scope.is_none());
    assert!(!matches!(
        record.state.capability.as_str(),
        "Write" | "write"
    ));
    owner.close().await;
    joiner.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-044]
#[tokio::test(flavor = "multi_thread")]
async fn local_join_stores_the_same_window() -> anyhow::Result<()> {
    // On the owner, issuer and holder are the same node: the record it writes
    // is the artefact the holder projection reads back.
    let (owner, joiner, _) = joined_pair().await?;
    let record = only_grant(&owner).await?;
    let held = owner.state.ticket_store.newest_held_windows().await?;
    assert_eq!(held.len(), 1);
    assert_eq!(
        held[0].body().capability_id,
        record.state.windows[0].body().capability_id
    );
    owner.close().await;
    joiner.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-046]
#[tokio::test(flavor = "multi_thread")]
async fn renewal_is_idempotent_per_grant_epoch_cycle() -> anyhow::Result<()> {
    let (owner, joiner, _) = joined_pair().await?;
    let held = joiner.state.ticket_store.newest_held_windows().await?;
    let window = held.first().expect("the joiner holds a window").clone();
    let owner_id = owner.state.endpoint.id();

    let first = renew_window_remote(&joiner.state.endpoint, owner_id, &window).await?;
    let second = renew_window_remote(&joiner.state.endpoint, owner_id, &window).await?;
    assert_eq!(first.len(), 1, "3b mints one line per grant");
    assert_eq!(
        first[0].body().capability_id,
        second[0].body().capability_id,
        "a second renewal of the same cycle returns the set already issued"
    );
    assert_eq!(first[0].body().cycle, 1);
    assert_eq!(
        first[0].body().predecessor,
        Some(window.body().capability_id)
    );
    let record = only_grant(&owner).await?;
    assert_eq!(
        record
            .state
            .windows
            .iter()
            .filter(|issued| issued.body().cycle == 1)
            .count(),
        1
    );
    owner.close().await;
    joiner.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-046]
#[tokio::test(flavor = "multi_thread")]
async fn renewal_returns_the_whole_line_set() -> anyhow::Result<()> {
    let (owner, joiner, _) = joined_pair().await?;
    let held = joiner.state.ticket_store.newest_held_windows().await?;
    let window = held.first().expect("window").clone();
    let set =
        renew_window_remote(&joiner.state.endpoint, owner.state.endpoint.id(), &window).await?;
    let record = only_grant(&owner).await?;
    assert_eq!(set.len(), record.state.line_ids().len());
    for renewed in &set {
        assert_eq!(renewed.body().grant_id, window.body().grant_id);
        assert_eq!(renewed.body().line_id, window.body().line_id);
        assert_eq!(renewed.body().epoch, window.body().epoch);
        assert_eq!(renewed.body().rights, window.body().rights);
    }
    owner.close().await;
    joiner.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-046]
#[tokio::test(flavor = "multi_thread")]
async fn closed_line_is_never_renewed() -> anyhow::Result<()> {
    let (owner, joiner, _) = joined_pair().await?;
    let record = only_grant(&owner).await?;
    let held = joiner.state.ticket_store.newest_held_windows().await?;
    let window = held.first().expect("window").clone();

    // The removal path closes the record and the snapshot in one batch; close
    // the record here the same way.
    kinhive_backend::event_emitter::emit_strict(
        &owner.state.ticket_store,
        &[window_service::grant_event(
            &record.grant_id,
            kinhive_backend::domain::grant_reducer::GrantEvent::Closed {
                prune_at: now() + 3_600,
            },
        )],
    )
    .await?;
    let device = owner.state.endpoint.secret_key().clone();
    let locks = GrantLocks::default();
    let context = issuer_context(&owner.state, &device);
    let renewed = window_service::renew(&context, &locks, &window, now()).await?;
    assert!(
        renewed.is_none(),
        "a closed grant is never renewed, even with a live window"
    );
    // The live grant's records never gained a cycle-1 window.
    let rebuilt = owner
        .state
        .ticket_store
        .materialize_grant(&record.grant_id)
        .await?
        .expect("record");
    assert!(rebuilt.state.windows.iter().all(|w| w.body().cycle == 0));
    owner.close().await;
    joiner.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-046]
#[tokio::test(flavor = "multi_thread")]
async fn expired_window_is_not_renewable() -> anyhow::Result<()> {
    let owner = TestNode::start().await?;
    let seeded = seed_grant_record(
        &owner,
        "Read",
        now().saturating_sub(1_000),
        now().saturating_sub(500),
    )
    .await?;
    let window = seeded.record.state.windows.first().expect("window").clone();
    let device = owner.state.endpoint.secret_key().clone();
    let locks = GrantLocks::default();
    let context = issuer_context(&owner.state, &device);
    let renewed = window_service::renew(&context, &locks, &window, now()).await?;
    assert!(renewed.is_none(), "an expired window is not renewable");
    owner.close().await;
    Ok(())
}

/// A grant record seeded with one signed window, and the device key that
/// signed it.
struct Seeded {
    record: kinhive_backend::store::window_store::GrantRecord,
    device: SecretKey,
    holder: iroh::EndpointId,
}

/// Seeds a grant record with one signed window on `node`, using the node's own
/// device key so the record is exactly the shape issuance writes.
async fn seed_grant_record(
    node: &TestNode,
    capability: &str,
    not_before: u64,
    expiry: u64,
) -> anyhow::Result<Seeded> {
    let anchor = SecretKey::generate();
    let device = SecretKey::generate();
    let holder = SecretKey::generate().public();
    let grant_id = new_grant_id();
    let certificate = DeviceCertificate::issue(&anchor, &device, vec![1u8; 8]).expect("cert");
    let body = OwnedWindowBody {
        version: WINDOW_VERSION,
        anchor: SpaceId::from_bytes(*anchor.public().as_bytes()),
        certificate: certificate.clone(),
        holder,
        rights: WindowRights::fetch_read(),
        write_scope: None::<WriteScope>,
        not_before,
        expiry,
        capability_id: [9u8; 16],
        line_id: [8u8; 16],
        grant_id: kinhive_backend::store::window_store::grant_key(&grant_id).expect("key"),
        cycle: 0,
        epoch: 0,
        predecessor: None,
        extension: None,
    };
    let window = sign_window(body, &device).expect("window");
    let events = vec![
        window_service::grant_event(
            &grant_id,
            kinhive_backend::domain::grant_reducer::GrantEvent::Created {
                node_id: holder.to_string(),
                share_id: "seeded-space".to_string(),
                capability: capability.to_string(),
                entitlement_id: None,
                epoch: 0,
                write_scope: None,
            },
        ),
        window_service::grant_event(
            &grant_id,
            kinhive_backend::domain::grant_reducer::GrantEvent::DeviceCertified { certificate },
        ),
        window_service::grant_event(
            &grant_id,
            kinhive_backend::domain::grant_reducer::GrantEvent::WindowIssued { window },
        ),
    ];
    kinhive_backend::event_emitter::emit_strict(&node.state.ticket_store, &events).await?;
    let record = node
        .state
        .ticket_store
        .materialize_grant(&grant_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("seeded grant missing"))?;
    Ok(Seeded {
        record,
        device,
        holder,
    })
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-045]
#[tokio::test(flavor = "multi_thread")]
async fn renewal_on_a_non_issuing_node_is_not_implemented() -> anyhow::Result<()> {
    let owner = TestNode::start().await?;
    let dispatch = SpaceDispatch::new(
        owner.state.ticket_store.clone(),
        owner.state.docs.clone(),
        owner.state.deny_snapshot.clone(),
        owner.state.endpoint.secret_key().clone(),
        GrantLocks::default(),
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
    );
    use kinhive_protocol::{Dispatch, SpaceOp};
    assert!(
        dispatch.required_right(SpaceOp::WindowRenew).is_none(),
        "a node with no signing material maps the operation to no right"
    );
    let issuing = SpaceDispatch::new(
        owner.state.ticket_store.clone(),
        owner.state.docs.clone(),
        owner.state.deny_snapshot.clone(),
        owner.state.endpoint.secret_key().clone(),
        GrantLocks::default(),
        Arc::new(std::sync::atomic::AtomicBool::new(true)),
    );
    assert_eq!(
        issuing.required_right(SpaceOp::WindowRenew),
        Some(kinhive_protocol::Right::Fetch)
    );
    owner.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-046]
#[tokio::test(flavor = "multi_thread")]
async fn unknown_line_is_refused_like_a_bad_proof() -> anyhow::Result<()> {
    let owner = TestNode::start().await?;
    let seeded = seed_grant_record(&owner, "Read", now(), now() + 600).await?;
    let window = seeded.record.state.windows.first().expect("window").clone();
    // The presented window names a line this grant never opened, but carries a
    // valid signature by the certified device: the service must refuse it on
    // the record, not on the signature.
    let mut body = window.body().clone();
    body.line_id = [0xEEu8; 16];
    body.capability_id = window_service::new_id_16();
    let tampered = sign_window(body, &seeded.device).expect("window");
    let device = owner.state.endpoint.secret_key().clone();
    let locks = GrantLocks::default();
    let context = issuer_context(&owner.state, &device);
    let renewed = window_service::renew(&context, &locks, &tampered, now()).await?;
    assert!(
        renewed.is_none(),
        "an unknown line is refused like any other invalid proof"
    );
    let _ = seeded.holder;
    owner.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-050]
#[tokio::test(flavor = "multi_thread")]
async fn stale_epoch_is_refused() -> anyhow::Result<()> {
    let snapshot = DenySnapshot::loaded_empty();
    let anchor = SecretKey::generate();
    let device = SecretKey::generate();
    let holder = SecretKey::generate();
    let certificate = DeviceCertificate::issue(&anchor, &device, vec![1u8; 8]).expect("cert");
    let key = [5u8; 16];
    let body = OwnedWindowBody {
        version: WINDOW_VERSION,
        anchor: SpaceId::from_bytes(*anchor.public().as_bytes()),
        certificate,
        holder: holder.public(),
        rights: WindowRights::fetch_read(),
        write_scope: None::<WriteScope>,
        not_before: now().saturating_sub(60),
        expiry: now().saturating_add(600),
        capability_id: [1u8; 16],
        line_id: [2u8; 16],
        grant_id: key,
        cycle: 0,
        epoch: 1,
        predecessor: None,
        extension: None,
    };
    let window = sign_window(body, &device).expect("window");

    snapshot.open_grant(key, 2);
    assert_eq!(
        verify_window(&window, &holder.public(), now(), 300, &snapshot),
        Err(WindowError::StaleEpoch {
            window: 1,
            current: 2
        })
    );
    assert_eq!(
        verify_window(
            &window,
            &holder.public(),
            now(),
            300,
            &DenySnapshot::loaded_empty()
        ),
        Err(WindowError::UnknownGrant),
        "a grant this node does not know is refused"
    );
    snapshot.open_grant(key, 1);
    assert!(verify_window(&window, &holder.public(), now(), 300, &snapshot).is_ok());
    Ok(())
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-046]
#[tokio::test(flavor = "multi_thread")]
async fn holder_renews_at_two_thirds_with_jitter() -> anyhow::Result<()> {
    let window = sample_window();
    let body = window.body();
    let span = body.expiry - body.not_before;
    assert_eq!(
        renewal_due_at(&window),
        body.not_before + span * 2 / 3,
        "the holder renews at the two-thirds point"
    );
    assert!(!renewal_is_due(&window, renewal_due_at(&window) - 1));
    assert!(renewal_is_due(&window, renewal_due_at(&window)));

    let mut jitter = renewal_jitter("test-node");
    let mut previous = Duration::ZERO;
    for attempt in 0..5 {
        let wait = renewal_retry_wait(attempt, &mut jitter);
        assert!(
            wait >= Duration::from_secs(5),
            "a retry never dials sooner than the ladder's floor"
        );
        assert!(
            wait <= Duration::from_secs(60) * 11 / 10,
            "a retry stays inside the ladder's ceiling plus its jitter band, got {wait:?}"
        );
        assert!(wait >= previous.max(Duration::from_secs(5)));
        previous = wait;
    }
    Ok(())
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-046]
#[tokio::test(flavor = "multi_thread")]
async fn revoked_peer_next_request_is_refused() -> anyhow::Result<()> {
    let (owner, joiner, _) = joined_pair().await?;
    let held = joiner.state.ticket_store.newest_held_windows().await?;
    let window = held.first().expect("window").clone();
    let owner_id = owner.state.endpoint.id();
    renew_window_remote(&joiner.state.endpoint, owner_id, &window).await?;

    let body = serde_json::json!({ "peerId": joiner.state.our_node_id }).to_string();
    let response = owner
        .app
        .clone()
        .oneshot(post_json("/api/peers/revoke", body)?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);

    let refused = renew_window_remote(&joiner.state.endpoint, owner_id, &window).await;
    assert!(
        refused.is_err(),
        "the funnel refuses a revoked grant's window on its next request"
    );
    owner.close().await;
    joiner.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-044]
#[tokio::test(flavor = "multi_thread")]
async fn refused_window_reaches_no_handler_and_sends_no_payload() -> anyhow::Result<()> {
    let owner = TestNode::start().await?;
    // A Space makes this node an issuer, so `WindowRenew` is implemented here
    // and the refusal under test is the proof's, not the operation's.
    create_share(&owner, "refused-window", None).await?;
    let seeded = seed_grant_record(&owner, "Read", now(), now() + 600).await?;
    let record = &seeded.record;

    let client = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
        .bind()
        .await?;
    let connection = client
        .connect(owner.state.endpoint.addr(), kinhive_protocol::SPACE_ALPN)
        .await?;
    // A window of a grant this node does not know.
    let refused_window = window_for_grant([0xABu8; 16], now(), now() + 600);
    let frame = encode_request_frame(&SpaceRequest::WindowRenew {
        proof: Proof::Owned(refused_window),
    })?;
    let (mut send, mut recv) = connection.open_bi().await?;
    send.write_all(&frame).await?;
    send.finish()?;
    assert_eq!(reset_code(&mut recv).await, 16, "ProofRefused");
    // The owner's known grant gained nothing.
    let rebuilt = owner
        .state
        .ticket_store
        .materialize_grant(&record.grant_id)
        .await?
        .expect("record");
    assert_eq!(rebuilt.state.windows.len(), 1);
    assert!(rebuilt.state.windows.iter().all(|w| w.body().cycle == 0));
    connection.close(0u32.into(), b"done");
    client.close().await;
    owner.close().await;
    Ok(())
}

async fn reset_code(recv: &mut RecvStream) -> u8 {
    let mut buf = [0u8; 8];
    match recv.read(&mut buf).await {
        Err(iroh::endpoint::ReadError::Reset(code)) => code.into_inner() as u8,
        other => panic!("expected a reset, got {other:?}"),
    }
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-044]
#[tokio::test(flavor = "multi_thread")]
async fn strict_mode_rejects_a_non_whitelisted_window_holder() -> anyhow::Result<()> {
    let data_dir = tempfile::tempdir()?;
    let hook = AuthHook::with_mode(AuthMode::Strict);
    let secret_key = kinhive_backend::load_or_create_secret_key(data_dir.path())?;
    let endpoint = iroh::Endpoint::builder(iroh::endpoint::presets::N0)
        .relay_mode(iroh::RelayMode::Disabled)
        .secret_key(secret_key)
        .hooks(hook.clone())
        .bind()
        .await?;
    let (_app, handles, _state) = kinhive_backend::create_app_from_endpoint(
        data_dir.path().to_path_buf(),
        hook,
        endpoint.clone(),
    )
    .await?;

    let stranger = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
        .bind()
        .await?;
    // The TLS handshake may complete before `after_handshake` rejects, so accept
    // either an immediate connect error or a connection closed with 403.
    if let Ok(connection) = stranger
        .connect(endpoint.addr(), kinhive_protocol::SPACE_ALPN)
        .await
    {
        let close = tokio::time::timeout(Duration::from_secs(5), connection.closed())
            .await
            .expect("Strict mode closes the connection");
        match close {
            iroh::endpoint::ConnectionError::ApplicationClosed(cause) => {
                assert_eq!(cause.error_code.into_inner(), 403);
            }
            other => panic!("expected a 403 application close, got {other:?}"),
        }
    }
    stranger.close().await;
    handles.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-044]
#[tokio::test(flavor = "multi_thread")]
async fn idle_control_connection_closes_at_the_strike_limit() -> anyhow::Result<()> {
    let owner = TestNode::start().await?;
    let server = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
        .bind()
        .await?;
    let config = AcceptConfig::new(
        Arc::new(tokio::sync::Semaphore::new(1)),
        Duration::from_millis(100),
        Duration::from_secs(60),
        2,
        8,
    );
    let dispatch = SpaceDispatch::new(
        owner.state.ticket_store.clone(),
        owner.state.docs.clone(),
        owner.state.deny_snapshot.clone(),
        server.secret_key().clone(),
        GrantLocks::default(),
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
    );
    let router = Router::builder(server.clone())
        .accept(
            kinhive_protocol::SPACE_ALPN,
            SpaceAcceptLoop::new(config, dispatch),
        )
        .spawn();

    let client = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
        .bind()
        .await?;
    let connection = client
        .connect(server.addr(), kinhive_protocol::SPACE_ALPN)
        .await?;
    let close = tokio::time::timeout(Duration::from_secs(5), connection.closed())
        .await
        .expect("an idle connection closes at the strike limit");
    match close {
        iroh::endpoint::ConnectionError::ApplicationClosed(cause) => {
            assert_eq!(cause.error_code.into_inner(), 18, "StrikeBudgetExhausted");
        }
        other => panic!("expected an application close, got {other:?}"),
    }
    client.close().await;
    router.shutdown().await?;
    server.close().await;
    owner.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-048]
#[tokio::test(flavor = "multi_thread")]
async fn node_without_the_publication_admits_no_receipt() -> anyhow::Result<()> {
    let space = SecretKey::generate();
    let body = FrozenReceiptBody {
        version: RECEIPT_VERSION,
        space: SpaceId::from_bytes(*space.public().as_bytes()),
        root: [9u8; 32],
        holder: SecretKey::generate().public(),
        rights: ReceiptRights::fetch(),
        receipt_id: [4u8; 16],
        issued_at: now(),
    };
    let receipt = sign_receipt(body, &space).expect("receipt");
    assert_eq!(
        HeldPublications::none().admit(&receipt),
        Err(kinhive_protocol::ReceiptError::NoPublicationHeld),
        "rung 3b holds no frozen publication"
    );
    Ok(())
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-048]
#[tokio::test(flavor = "multi_thread")]
async fn receipt_is_refused_at_dispatch() -> anyhow::Result<()> {
    let owner = TestNode::start().await?;
    // A Space makes `WindowRenew` implemented on this node, so the receipt is
    // refused by the funnel's proof check rather than as an unknown operation.
    create_share(&owner, "receipt-dispatch", None).await?;
    let space = SecretKey::generate();
    let body = FrozenReceiptBody {
        version: RECEIPT_VERSION,
        space: SpaceId::from_bytes(*space.public().as_bytes()),
        root: [9u8; 32],
        holder: SecretKey::generate().public(),
        rights: ReceiptRights::fetch(),
        receipt_id: [4u8; 16],
        issued_at: now(),
    };
    let receipt = sign_receipt(body, &space).expect("receipt");

    let client = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
        .bind()
        .await?;
    let connection = client
        .connect(owner.state.endpoint.addr(), kinhive_protocol::SPACE_ALPN)
        .await?;
    let frame = encode_request_frame(&SpaceRequest::WindowRenew {
        proof: Proof::Frozen(receipt),
    })?;
    let (mut send, mut recv) = connection.open_bi().await?;
    send.write_all(&frame).await?;
    send.finish()?;
    assert_eq!(reset_code(&mut recv).await, 16, "ProofRefused");
    connection.close(0u32.into(), b"done");
    client.close().await;
    owner.close().await;
    Ok(())
}
