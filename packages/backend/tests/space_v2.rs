//! Owned v2 Space integration tests: the engine flag, the key service, the
//! manifest log, the holder path and the serving toggle.
//!
//! Spec: specs/space-identity.md § "Space Engine"
//! Spec: specs/sync-reconciliation.md § "Manifest Log"
//! Spec: specs/authorization.md § "Key Service"

mod common;

use std::time::Duration;

use axum::body::Body;
use common::share_ticket_flow::create_share;
use common::space_v2_helpers::{
    blob_bytes, entries, file, held_head, held_window, invite_for, join_v2, join_v2_fetch_only,
    learn_peer, newest_head, owner_with_v2_enabled, sequence, v2_share,
};
use common::support::{TestNode, json_body, wait_until};
use http::{Request, StatusCode};
use iroh_blobs::Hash;
use kinhive_backend::config::AppConfig;
use kinhive_backend::domain::edge_reducer::EdgeCapability;
use kinhive_backend::domain::space_invite::SpaceInvite;
use kinhive_backend::mirror_state::PathKind;
use kinhive_backend::reconciler::{ReconciliationAction, ReconciliationInput, plan_reconciliation};
use kinhive_backend::services::revocation_service::{GrantRemoval, RevokedGrant};
use kinhive_backend::services::space_v2::{Freshness, SpaceV2Service};
use kinhive_backend::services::window_service;
use kinhive_protocol::{
    BoundedVec, EntryKind, HEAD_VERSION, HeadAcceptance, HeadBody, Right, SignedHead, SpaceId,
    TermCertificate, WindowRights, sign_head, verify_window,
};
use tower::ServiceExt;

fn now() -> u64 {
    window_service::now_secs()
}

#[allow(clippy::too_many_arguments)]
fn sign_head_for(
    owner: &TestNode,
    space_id: &str,
    term: u64,
    key_epoch: u64,
    seq: u64,
    root: [u8; 32],
    prev: Option<[u8; 32]>,
    denied_grants: Vec<[u8; 16]>,
    denied_nodes: Vec<[u8; 32]>,
) -> SignedHead {
    let space = space_id.parse::<SpaceId>().unwrap();
    let device = owner.state.endpoint.secret_key().clone();
    let k = owner.state.space_v2.k_secret(space_id).unwrap().unwrap();
    let space_state = &owner.state.space_v2.space(space_id).unwrap().state;
    let term_certificate = if term == 1 {
        space_state.term_certificate.clone().unwrap()
    } else {
        TermCertificate::issue(&k, device.public(), term).unwrap()
    };
    let device_certificate = space_state.device_certificate.clone().unwrap();
    let body = HeadBody {
        version: HEAD_VERSION,
        space,
        term,
        key_epoch,
        seq,
        root,
        prev,
        timestamp: now(),
        envelopes: None,
        denied_grants: BoundedVec::new(denied_grants).unwrap(),
        denied_nodes: BoundedVec::new(denied_nodes).unwrap(),
    };
    sign_head(body, term_certificate, device_certificate, &device).unwrap()
}

// ── Task 1: engine flag ─────────────────────────────────────────────────────

// Spec: specs/space-identity.md § "Space Engine" [SPACE-013]
#[tokio::test]
async fn v2_space_creates_no_docs_namespace() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-docs").await.unwrap();
    let mut list = std::pin::pin!(owner.state.docs.list().await.unwrap());
    assert!(
        futures_util::StreamExt::next(&mut list).await.is_none(),
        "creating a v2 share must not create an iroh-docs namespace"
    );
    assert!(owner.state.space_v2.is_v2(&space_id));
    assert!(owner.state.space_v2.serves_head_for(&space_id));
    assert!(owner.state.space_v2.serves_head());
}

// Spec: specs/space-identity.md § "Space Engine" [SPACE-013]
#[tokio::test]
async fn v2_invite_carries_no_doc_ticket() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-invite").await.unwrap();
    let (invite_string, entitlement) = invite_for(&owner, &space_id).await.unwrap();
    let invite = SpaceInvite::from_string_repr(&invite_string).unwrap();
    assert_eq!(invite.engine.as_deref(), Some("v2"));
    assert_eq!(invite.space_id, space_id);
    assert!(!invite.entitlement_id.is_empty());
    assert_eq!(invite.entitlement_id, entitlement);
    assert_eq!(invite.source_nodes.len(), 1);
    assert_eq!(invite.source_nodes[0].node_id, owner.state.our_node_id);
    let tickets = owner
        .state
        .ticket_store
        .list_projected_issued_tickets()
        .await
        .unwrap();
    let ticket = tickets
        .iter()
        .find(|ticket| ticket.share_id == space_id)
        .expect("v2 ticket recorded");
    assert_eq!(
        ticket.ticket,
        kinhive_backend::services::space_v2::v2_ticket_string(&space_id)
    );
    assert!(ticket.ticket.parse::<iroh_docs::DocTicket>().is_err());
}

// Spec: specs/space-identity.md § "Space Engine" [SPACE-013]
#[tokio::test]
async fn v2_space_refuses_a_write_invite() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-write-refusal").await.unwrap();
    let issued = kinhive_backend::services::share_service::issue_ticket(
        &owner.state,
        &space_id,
        "Write",
        None,
        None,
        1,
        Some(3600),
    )
    .await;
    let err = issued
        .err()
        .expect("a Write invite for a v2 space must be refused");
    assert!(format!("{err}").to_lowercase().contains("write"));
    let created = kinhive_backend::services::invite_service::create_invite(
        &owner.state,
        &space_id,
        None,
        None,
        Some(EdgeCapability::Write),
        Some(3600),
    )
    .await;
    let err = created
        .err()
        .expect("a Write edge invite for a v2 space must be refused");
    assert!(format!("{err}").to_lowercase().contains("write"));
}

// Spec: specs/space-identity.md § "Space Engine" [SPACE-013]
#[tokio::test]
async fn engine_is_fixed_at_creation() {
    let node = TestNode::start().await.unwrap();
    let v1_share = create_share(&node, "v1", None).await.unwrap();
    let v1_id = v1_share["id"].as_str().unwrap().to_owned();
    assert!(!node.state.space_v2.is_v2(&v1_id));

    node.state.space_v2.set_creation_enabled(true);
    let v2_id = v2_share(&node, "v2").await.unwrap();
    assert!(node.state.space_v2.is_v2(&v2_id));
    let heads_after_create = node
        .state
        .space_v2
        .space_state(&v2_id)
        .await
        .unwrap()
        .unwrap()
        .heads
        .len();

    node.state.space_v2.set_creation_enabled(false);
    assert!(!node.state.space_v2.is_v2(&v1_id));
    assert!(node.state.space_v2.is_v2(&v2_id));
    assert_eq!(
        node.state
            .space_v2
            .space_state(&v2_id)
            .await
            .unwrap()
            .unwrap()
            .heads
            .len(),
        heads_after_create
    );
}

// Spec: specs/space-identity.md § "Capability Levels" [SPACE-014]
#[tokio::test]
async fn fetch_only_grant_mints_a_fetch_window() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-fetch-window").await.unwrap();
    let holder = TestNode::start().await.unwrap();
    let window =
        SpaceV2Service::mint_fetch_only_window(&owner.state, &space_id, holder.state.endpoint.id())
            .await
            .unwrap();
    assert_eq!(window.body().rights, WindowRights::fetch());
    assert!(!window.body().rights.contains(Right::Read));
    assert!(window.body().rights.contains(Right::Fetch));
    assert_eq!(window.body().anchor.to_string(), space_id);
    let verified = verify_window(
        &window,
        &holder.state.endpoint.id(),
        now(),
        300,
        owner.state.deny_snapshot.as_ref(),
    );
    assert!(verified.is_ok(), "fetch-only window verifies: {verified:?}");
}

// ── Task 2: key service ─────────────────────────────────────────────────────

// Spec: specs/authorization.md § "Space Control Plane" [AUTH-051]
#[tokio::test]
async fn key_release_requires_read() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-k1-read").await.unwrap();
    let holder = TestNode::start().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    join_v2(&holder, &owner, &space_id, root.path())
        .await
        .unwrap();
    let owner_addr = owner.state.endpoint.addr();

    let fetch_only =
        SpaceV2Service::mint_fetch_only_window(&owner.state, &space_id, holder.state.endpoint.id())
            .await
            .unwrap();
    let refused = kinhive_backend::protocol::space::request_key_release_remote(
        &holder.state.endpoint,
        owner_addr.clone(),
        &fetch_only,
    )
    .await;
    assert!(refused.is_err(), "a Fetch-only window must not receive K1");
    let releases = owner
        .state
        .space_v2
        .space(&space_id)
        .unwrap()
        .state
        .releases;
    assert!(
        releases
            .iter()
            .all(|record| record.grant_id != hex::encode(fetch_only.body().grant_id))
    );

    let read_window = held_window(&holder, &space_id).await;
    assert!(read_window.body().rights.contains(Right::Read));
    let response = kinhive_backend::protocol::space::request_key_release_remote(
        &holder.state.endpoint,
        owner_addr,
        &read_window,
    )
    .await
    .unwrap();
    let (epoch, key) = owner
        .state
        .space_v2
        .key_store()
        .current_epoch(&space_id)
        .unwrap()
        .unwrap();
    assert_eq!(response.epoch, epoch);
    assert_eq!(response.key, key);
    let releases = owner
        .state
        .space_v2
        .space(&space_id)
        .unwrap()
        .state
        .releases;
    assert!(releases.iter().any(|record| record.epoch == epoch));
}

// Spec: specs/authorization.md § "Key Service" [AUTH-052]
#[tokio::test]
async fn fetch_only_holder_receives_no_key_material() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-fetch-only").await.unwrap();
    let content = b"fetch-only holders never receive key material".repeat(64);
    sequence(&owner, &space_id, &[file("a.bin", &content)])
        .await
        .unwrap();
    let holder = TestNode::start().await.unwrap();
    join_v2_fetch_only(&holder, &owner, &space_id, None)
        .await
        .unwrap();
    let window = held_window(&holder, &space_id).await;
    assert_eq!(window.body().rights, WindowRights::fetch());

    let outcome = SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    assert!(
        !outcome.key_pending,
        "a Fetch-only holder never waits for an epoch key"
    );
    let holder_space = holder.state.space_v2.space(&space_id).unwrap();
    assert!(holder_space.runtime.epoch_keys.is_empty());
    assert!(holder_space.runtime.entries.is_empty());
    assert!(holder_space.runtime.materialized.is_empty());
    assert!(holder_space.runtime.fetch_only);
    let content_hash = entries(&owner, &space_id)["a.bin"].live_refs()[0].hash;
    assert!(
        holder
            .state
            .space_v2
            .space_references_hash(&space_id, &content_hash),
        "the holder mirrors the ciphertext the storage sections name"
    );
    assert!(
        holder
            .state
            .blobs
            .blobs()
            .has(Hash::from(content_hash))
            .await
            .unwrap(),
        "the ciphertext blob is in the holder's store"
    );
    assert!(
        holder
            .state
            .space_v2
            .live_content_hashes()
            .contains(&Hash::from(content_hash)),
        "the fetch-only store copy is in the live set"
    );

    // The wire Head answer carries a signed head but never the epoch key.
    let head = kinhive_backend::protocol::space::request_head_remote(
        &holder.state.endpoint,
        owner.state.endpoint.addr(),
        &window,
    )
    .await
    .unwrap()
    .expect("owner serves Head to a Fetch window");
    let (_, epoch_key) = owner
        .state
        .space_v2
        .key_store()
        .current_epoch(&space_id)
        .unwrap()
        .unwrap();
    let encoded = kinhive_protocol::encode_head_response(Some(&head)).unwrap();
    assert!(
        !encoded
            .windows(epoch_key.len())
            .any(|window| window == epoch_key),
        "a Head response must never carry the epoch key"
    );
}

// Spec: specs/authorization.md § "Key Service" [AUTH-052]
#[tokio::test]
async fn reader_receives_only_the_current_epoch() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-epochs").await.unwrap();
    sequence(&owner, &space_id, &[file("a.txt", b"one")])
        .await
        .unwrap();
    let holder = TestNode::start().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    join_v2(&holder, &owner, &space_id, root.path())
        .await
        .unwrap();
    SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    let window = held_window(&holder, &space_id).await;
    let owner_addr = owner.state.endpoint.addr();

    let (epoch0, key0) = owner
        .state
        .space_v2
        .key_store()
        .current_epoch(&space_id)
        .unwrap()
        .unwrap();
    assert_eq!(epoch0, 0);
    SpaceV2Service::rotate_epoch(&owner.state, &space_id, "scheduled", now())
        .await
        .unwrap();
    let head = newest_head(&owner, &space_id);
    assert_eq!(head.body().key_epoch, 1);
    let key1 = owner
        .state
        .space_v2
        .key_store()
        .epoch_key(&space_id, 1)
        .unwrap()
        .unwrap();
    assert_ne!(key0, key1);

    let response = kinhive_backend::protocol::space::request_key_release_remote(
        &holder.state.endpoint,
        owner_addr,
        &window,
    )
    .await
    .unwrap();
    assert_eq!(response.epoch, 1, "only the current epoch is released");
    assert_eq!(response.key, key1);
    assert_ne!(response.key, key0);

    // The holder catches up to the rotated epoch through the head's key_epoch.
    let outcome = SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    assert!(!outcome.key_pending);
    assert_eq!(
        holder
            .state
            .space_v2
            .space(&space_id)
            .unwrap()
            .runtime
            .epoch_keys
            .keys()
            .copied()
            .collect::<Vec<_>>(),
        vec![0, 1]
    );
    // The joiner's own key store holds no Space key material.
    assert!(!holder.state.space_v2.key_store().has_space_key(&space_id));
}

// Spec: specs/authorization.md § "Key Service" [AUTH-053]
#[tokio::test]
async fn read_revocation_rotates_in_the_same_batch() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-revoke").await.unwrap();
    sequence(&owner, &space_id, &[file("a.txt", b"one")])
        .await
        .unwrap();
    let holder = TestNode::start().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    join_v2(&holder, &owner, &space_id, root.path())
        .await
        .unwrap();
    SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();

    let db_path = owner.data_dir.path().join("tickets.sqlite3");
    let before_max: i64 = {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.query_row("SELECT COALESCE(MAX(id), 0) FROM events", [], |row| {
            row.get(0)
        })
        .unwrap()
    };
    let key0 = owner
        .state
        .space_v2
        .key_store()
        .epoch_key(&space_id, 0)
        .unwrap()
        .unwrap();

    let grants = owner
        .state
        .ticket_store
        .projected_peer_grants_for_share(&space_id)
        .await
        .unwrap();
    let grant = grants
        .iter()
        .find(|grant| grant.node_id == holder.state.endpoint.id().to_string())
        .expect("holder's grant")
        .clone();
    let grant_key = kinhive_backend::store::window_store::grant_key(&grant.grant_id).unwrap();
    let removal = GrantRemoval {
        grants: vec![RevokedGrant {
            node_id: grant.node_id.clone(),
            share_id: space_id.clone(),
        }],
        ..GrantRemoval::default()
    };
    kinhive_backend::services::revocation_service::revoke_grants(
        &owner.state,
        &removal,
        Vec::new(),
    )
    .await
    .unwrap();

    let space_state = owner.state.space_v2.space(&space_id).unwrap().state;
    assert_eq!(space_state.key_epoch, 1);
    let head = newest_head(&owner, &space_id);
    assert_eq!(head.body().key_epoch, 1);
    let key1 = owner
        .state
        .space_v2
        .key_store()
        .epoch_key(&space_id, 1)
        .unwrap()
        .unwrap();
    assert_ne!(key0, key1);
    assert!(
        head.body().denied_grants.as_slice().contains(&grant_key),
        "the rotation head carries the revoked grant id"
    );

    // The grant event and the rotation head are in one contiguous append.
    let conn = rusqlite::Connection::open(&db_path).unwrap();
    let mut stmt = conn
        .prepare("SELECT id, stream_id, payload FROM events WHERE id > ?1 ORDER BY id")
        .unwrap();
    let rows: Vec<(i64, String, String)> = stmt
        .query_map([before_max], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .unwrap()
        .map(|row| row.unwrap())
        .collect();
    assert!(!rows.is_empty());
    let min = rows.first().unwrap().0;
    let max = rows.last().unwrap().0;
    assert_eq!(
        max - min + 1,
        rows.len() as i64,
        "revocation events share one contiguous batch"
    );
    assert!(rows.iter().any(|(_, stream, payload)| {
        stream == &format!("spacev2:{space_id}")
            && payload.contains("HeadSigned")
            && payload.contains("\"key_epoch\":1")
    }));
    assert!(
        rows.iter()
            .any(|(_, stream, _)| { stream == &format!("grant:{}", grant.grant_id) })
    );
}

#[tokio::test]
async fn scheduled_rotation_is_disabled_by_default() {
    let config = AppConfig::default();
    assert_eq!(config.space_v2_rotation_interval_secs, None);
    assert!(
        !kinhive_backend::services::space_v2::key_service::scheduled_rotation_due(
            &config,
            0,
            u64::MAX,
        )
    );
    let node = owner_with_v2_enabled().await.unwrap();
    assert!(
        SpaceV2Service::start_rotation_loop(node.state.clone()).is_none(),
        "the scheduled rotation loop spawns no task while the interval is unset"
    );
    let configured = AppConfig {
        space_v2_rotation_interval_secs: Some(600),
        ..AppConfig::default()
    };
    assert!(
        !kinhive_backend::services::space_v2::key_service::scheduled_rotation_due(
            &configured,
            100,
            699,
        )
    );
    assert!(
        kinhive_backend::services::space_v2::key_service::scheduled_rotation_due(
            &configured,
            100,
            700,
        )
    );
}

#[tokio::test]
async fn k2_envelope_opens_only_for_its_holder() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-k2").await.unwrap();
    let holder = TestNode::start().await.unwrap();
    let other = TestNode::start().await.unwrap();
    assert!(
        !owner.state.space_v2.space(&space_id).unwrap().state.k2,
        "K2 ships off by default"
    );
    let holder_key = holder.state.endpoint.secret_key().clone();
    let other_key = other.state.endpoint.secret_key().clone();
    let envelope_hash =
        SpaceV2Service::publish_envelopes(&owner.state, &space_id, &[holder_key.public()], now())
            .await
            .unwrap();
    let (_, epoch_key) = owner
        .state
        .space_v2
        .key_store()
        .current_epoch(&space_id)
        .unwrap()
        .unwrap();
    let opened = SpaceV2Service::open_envelope_from_set(
        &owner.state,
        &space_id,
        &envelope_hash,
        &holder_key,
    )
    .await
    .unwrap();
    assert_eq!(opened, Some(epoch_key));
    let denied =
        SpaceV2Service::open_envelope_from_set(&owner.state, &space_id, &envelope_hash, &other_key)
            .await
            .unwrap();
    assert_eq!(denied, None);
    // K2's envelope set does not name the holder: its lookup is keyed.
    let blob = blob_bytes(&owner, &envelope_hash).await.unwrap();
    let holder_id = holder_key.public();
    let holder_id_bytes = holder_id.as_bytes();
    assert!(
        !blob
            .windows(holder_id_bytes.len())
            .any(|window| window == holder_id_bytes)
    );

    owner.state.space_v2.set_k2(&space_id, true).await.unwrap();
    assert!(owner.state.space_v2.space(&space_id).unwrap().state.k2);
}

#[tokio::test]
async fn purge_destroys_every_epoch_key_and_the_space_secret() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-purge").await.unwrap();
    sequence(&owner, &space_id, &[file("a.txt", b"one")])
        .await
        .unwrap();
    SpaceV2Service::rotate_epoch(&owner.state, &space_id, "scheduled", now())
        .await
        .unwrap();
    assert!(owner.state.space_v2.key_store().has_space_key(&space_id));
    assert!(
        owner
            .state
            .space_v2
            .key_store()
            .epoch_key(&space_id, 0)
            .unwrap()
            .is_some()
    );
    assert!(
        owner
            .state
            .space_v2
            .key_store()
            .epoch_key(&space_id, 1)
            .unwrap()
            .is_some()
    );

    owner.state.space_v2.purge(&space_id).await.unwrap();
    assert!(!owner.state.space_v2.key_store().has_space_key(&space_id));
    assert!(
        owner
            .state
            .space_v2
            .key_store()
            .load_space(&space_id)
            .unwrap()
            .is_none()
    );
    let state = owner.state.space_v2.space(&space_id).unwrap().state;
    assert!(state.purged);
    let purged_epochs = state.key_epochs.to_vec();
    assert_eq!(purged_epochs, vec![0, 1]);
    assert!(!owner.state.space_v2.is_owner(&space_id));
}

// ── Task 3: manifest log ────────────────────────────────────────────────────

// Spec: specs/sync-reconciliation.md § "Manifest Log" [SYNC-020]
#[tokio::test]
async fn one_head_per_sequenced_change() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-sequencer").await.unwrap();
    let genesis_heads = owner
        .state
        .space_v2
        .space(&space_id)
        .unwrap()
        .state
        .heads
        .len();
    assert_eq!(genesis_heads, 1);

    let outcome = sequence(&owner, &space_id, &[file("a.txt", b"one")])
        .await
        .unwrap();
    assert!(outcome.sequenced);
    assert_eq!(outcome.seq, 1);
    let heads = owner.state.space_v2.space(&space_id).unwrap().state.heads;
    assert_eq!(heads.len(), 2);

    let repeat = sequence(&owner, &space_id, &[file("a.txt", b"one")])
        .await
        .unwrap();
    assert!(!repeat.sequenced, "an unchanged snapshot signs no head");
    assert_eq!(repeat.seq, 1);
    assert_eq!(
        owner
            .state
            .space_v2
            .space(&space_id)
            .unwrap()
            .state
            .heads
            .len(),
        2
    );

    let second = sequence(
        &owner,
        &space_id,
        &[file("a.txt", b"one"), file("b.txt", b"two")],
    )
    .await
    .unwrap();
    assert!(second.sequenced);
    assert_eq!(second.seq, 2);
    assert_eq!(
        owner
            .state
            .space_v2
            .space(&space_id)
            .unwrap()
            .state
            .heads
            .len(),
        3
    );
}

// Spec: specs/sync-reconciliation.md § "Manifest Log" [SYNC-021]
#[tokio::test]
async fn tombstone_keeps_the_removed_version_reference() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-tombstone").await.unwrap();
    sequence(&owner, &space_id, &[file("a.bin", b"content")])
        .await
        .unwrap();
    let before = entries(&owner, &space_id);
    let (old_key, old_refs) = match &before["a.bin"].kind {
        EntryKind::File {
            content_key,
            ciphertexts,
            ..
        } => (*content_key, ciphertexts.as_slice().to_vec()),
        other => panic!("expected a file entry, got {other:?}"),
    };
    assert_eq!(old_refs.len(), 1);

    let outcome = sequence(&owner, &space_id, &[]).await.unwrap();
    assert!(outcome.sequenced);
    assert_eq!(outcome.seq, 2);
    let after = entries(&owner, &space_id);
    match &after["a.bin"].kind {
        EntryKind::Tombstone {
            last_size,
            last_content_key,
            last_ciphertexts,
            removed_seq,
        } => {
            assert_eq!(*last_size, 7);
            assert_eq!(*last_content_key, old_key);
            assert_eq!(last_ciphertexts.as_slice(), old_refs.as_slice());
            assert_eq!(*removed_seq, 2);
        }
        other => panic!("expected a tombstone, got {other:?}"),
    }
    assert!(after["a.bin"].is_tombstone());
    assert!(after["a.bin"].live_refs().is_empty());
}

// Spec: specs/space-identity.md § "Zero-Byte File Handling" [SPACE-015]
#[tokio::test]
async fn written_empty_is_not_a_tombstone() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-empty").await.unwrap();
    let outcome = sequence(&owner, &space_id, &[file("empty.txt", b"")])
        .await
        .unwrap();
    assert!(outcome.sequenced);
    let entry = entries(&owner, &space_id)["empty.txt"].clone();
    assert!(entry.is_written_empty());
    assert!(!entry.is_tombstone());
    assert!(entry.live_refs().is_empty());
    match &entry.kind {
        EntryKind::File {
            size, ciphertexts, ..
        } => {
            assert_eq!(*size, 0);
            assert!(ciphertexts.is_empty());
        }
        other => panic!("expected a file entry, got {other:?}"),
    }
    // Repeating the empty file signs nothing.
    let repeat = sequence(&owner, &space_id, &[file("empty.txt", b"")])
        .await
        .unwrap();
    assert!(!repeat.sequenced);
}

// Spec: specs/sync-reconciliation.md § "Manifest Log" [SYNC-021]
#[tokio::test]
async fn compaction_keeps_every_head_and_drops_old_page_sets() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-compact").await.unwrap();
    sequence(&owner, &space_id, &[file("a.txt", b"one")])
        .await
        .unwrap();
    sequence(&owner, &space_id, &[file("a.txt", b"two")])
        .await
        .unwrap();
    sequence(&owner, &space_id, &[file("a.txt", b"three")])
        .await
        .unwrap();
    let heads_before = owner
        .state
        .space_v2
        .space(&space_id)
        .unwrap()
        .state
        .heads
        .len();
    assert_eq!(heads_before, 4);
    let page_set_seqs: Vec<u64> = owner
        .state
        .space_v2
        .space(&space_id)
        .unwrap()
        .runtime
        .page_sets
        .keys()
        .copied()
        .collect();
    assert!(page_set_seqs.contains(&1));
    assert!(page_set_seqs.contains(&2));
    assert!(page_set_seqs.contains(&3));

    let dropped = owner
        .state
        .space_v2
        .compact(&owner.state, &space_id, 2)
        .await
        .unwrap();
    assert_eq!(dropped, 2, "genesis and seq-1 page sets dropped");
    let state = owner.state.space_v2.space(&space_id).unwrap();
    assert_eq!(state.state.heads.len(), heads_before, "every head is kept");
    assert_eq!(state.state.compaction_checkpoint, Some(2));
    let retained: Vec<u64> = state.runtime.page_sets.keys().copied().collect();
    assert_eq!(retained, vec![2, 3]);
}

#[tokio::test]
async fn history_bytes_stay_in_the_sequencer_live_set_until_compaction() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-history").await.unwrap();
    let ref_of = |owner: &TestNode, space: &str, path: &str| -> [u8; 32] {
        entries(owner, space)[path].live_refs()[0].hash
    };
    sequence(&owner, &space_id, &[file("a.txt", b"one")])
        .await
        .unwrap();
    let h1 = ref_of(&owner, &space_id, "a.txt");
    sequence(&owner, &space_id, &[file("a.txt", b"two")])
        .await
        .unwrap();
    let h2 = ref_of(&owner, &space_id, "a.txt");
    sequence(&owner, &space_id, &[file("a.txt", b"three")])
        .await
        .unwrap();
    let h3 = ref_of(&owner, &space_id, "a.txt");

    let live = owner.state.space_v2.live_content_hashes();
    assert!(
        live.contains(&Hash::from(h1)),
        "history ref h1 is live until compaction"
    );
    assert!(live.contains(&Hash::from(h2)));
    assert!(live.contains(&Hash::from(h3)));

    owner
        .state
        .space_v2
        .compact(&owner.state, &space_id, 3)
        .await
        .unwrap();
    let live = owner.state.space_v2.live_content_hashes();
    assert!(
        !live.contains(&Hash::from(h1)),
        "h1 dropped with its page set"
    );
    assert!(
        !live.contains(&Hash::from(h2)),
        "h2 dropped with its page set"
    );
    assert!(live.contains(&Hash::from(h3)));
}

// ── Task 4: holder path ─────────────────────────────────────────────────────

// Spec: specs/sync-reconciliation.md § "Manifest Log" [SYNC-020]
#[tokio::test]
async fn holder_accepts_the_highest_term_then_seq() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-tracker").await.unwrap();
    let holder = TestNode::start().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    join_v2(&holder, &owner, &space_id, root.path())
        .await
        .unwrap();

    let h_t1_s5 = sign_head_for(
        &owner,
        &space_id,
        1,
        0,
        5,
        [1; 32],
        Some([9; 32]),
        vec![],
        vec![],
    );
    let same = holder
        .state
        .space_v2
        .offer_head(&space_id, &h_t1_s5)
        .unwrap();
    assert_eq!(same, HeadAcceptance::Accepted);
    assert_eq!(
        holder
            .state
            .space_v2
            .offer_head(&space_id, &h_t1_s5)
            .unwrap(),
        HeadAcceptance::Duplicate
    );
    let h_t2_s0 = sign_head_for(&owner, &space_id, 2, 0, 0, [2; 32], None, vec![], vec![]);
    assert_eq!(
        holder
            .state
            .space_v2
            .offer_head(&space_id, &h_t2_s0)
            .unwrap(),
        HeadAcceptance::Accepted
    );
    let h_t1_s9 = sign_head_for(
        &owner,
        &space_id,
        1,
        0,
        9,
        [3; 32],
        Some([8; 32]),
        vec![],
        vec![],
    );
    assert_eq!(
        holder
            .state
            .space_v2
            .offer_head(&space_id, &h_t1_s9)
            .unwrap(),
        HeadAcceptance::LowerTerm
    );
    let h_t2_s3 = sign_head_for(
        &owner,
        &space_id,
        2,
        0,
        3,
        [4; 32],
        Some(h_t2_s0.hash()),
        vec![],
        vec![],
    );
    assert_eq!(
        holder
            .state
            .space_v2
            .offer_head(&space_id, &h_t2_s3)
            .unwrap(),
        HeadAcceptance::Accepted
    );
    let held = holder
        .state
        .space_v2
        .space(&space_id)
        .unwrap()
        .runtime
        .held_verified
        .unwrap();
    assert_eq!((held.term(), held.seq()), (2, 3));
}

// Spec: specs/sync-reconciliation.md § "Manifest Log" [SYNC-020]
#[tokio::test]
async fn equivocating_heads_halt_the_space() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-equivocation").await.unwrap();
    let holder = TestNode::start().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    join_v2(&holder, &owner, &space_id, root.path())
        .await
        .unwrap();

    let first = sign_head_for(
        &owner,
        &space_id,
        1,
        0,
        4,
        [5; 32],
        Some([0; 32]),
        vec![],
        vec![],
    );
    let conflicting = sign_head_for(
        &owner,
        &space_id,
        1,
        0,
        4,
        [6; 32],
        Some([1; 32]),
        vec![],
        vec![],
    );
    assert_eq!(
        holder.state.space_v2.offer_head(&space_id, &first).unwrap(),
        HeadAcceptance::Accepted
    );
    assert_eq!(
        holder
            .state
            .space_v2
            .offer_head(&space_id, &conflicting)
            .unwrap(),
        HeadAcceptance::Equivocation
    );
    let status = holder.state.space_v2.sync_status(&space_id).unwrap();
    assert!(status.halted);

    let later = sign_head_for(
        &owner,
        &space_id,
        1,
        0,
        5,
        [7; 32],
        Some(first.hash()),
        vec![],
        vec![],
    );
    assert_eq!(
        holder.state.space_v2.offer_head(&space_id, &later).unwrap(),
        HeadAcceptance::Halted
    );
    let outcome = SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    assert!(outcome.halted);
}

// Spec: specs/authorization.md § "Space Control Plane" [AUTH-051]
#[tokio::test]
async fn provider_refuses_a_window_revoked_in_its_head() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-provider-deny").await.unwrap();
    sequence(&owner, &space_id, &[file("a.txt", b"one")])
        .await
        .unwrap();
    let provider = TestNode::start().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    join_v2(&provider, &owner, &space_id, root.path())
        .await
        .unwrap();
    SpaceV2Service::sync_space(&provider.state, &space_id)
        .await
        .unwrap();
    provider
        .state
        .space_v2
        .set_serving(&space_id, true)
        .await
        .unwrap();

    let client = TestNode::start().await.unwrap();
    let window =
        SpaceV2Service::mint_fetch_only_window(&owner.state, &space_id, client.state.endpoint.id())
            .await
            .unwrap();
    let provider_addr = provider.state.endpoint.addr();

    // Before the deny register names its grant, the serving provider answers.
    let allowed = kinhive_backend::protocol::space::request_head_remote(
        &client.state.endpoint,
        provider_addr.clone(),
        &window,
    )
    .await
    .unwrap();
    assert!(
        allowed.is_some(),
        "a serving provider answers Head to a Fetch window"
    );

    // A verified head that revokes the window's grant makes the provider refuse.
    let held = held_head(&provider, &space_id);
    let denied = sign_head_for(
        &owner,
        &space_id,
        2,
        0,
        100,
        [7; 32],
        Some(held.hash()),
        vec![window.body().grant_id],
        vec![],
    );
    assert_eq!(
        provider
            .state
            .space_v2
            .offer_head(&space_id, &denied)
            .unwrap(),
        HeadAcceptance::Accepted
    );
    let refused = kinhive_backend::protocol::space::request_head_remote(
        &client.state.endpoint,
        provider_addr,
        &window,
    )
    .await;
    assert!(
        refused.is_err(),
        "a window revoked in the provider's head is refused"
    );
}

// Spec: specs/authorization.md § "Space Control Plane" [AUTH-051]
#[tokio::test]
async fn head_requires_fetch() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-head-fetch").await.unwrap();
    sequence(&owner, &space_id, &[file("a.txt", b"one")])
        .await
        .unwrap();
    let fetcher = TestNode::start().await.unwrap();
    let window = SpaceV2Service::mint_fetch_only_window(
        &owner.state,
        &space_id,
        fetcher.state.endpoint.id(),
    )
    .await
    .unwrap();
    assert_eq!(window.body().rights, WindowRights::fetch());
    let head = kinhive_backend::protocol::space::request_head_remote(
        &fetcher.state.endpoint,
        owner.state.endpoint.addr(),
        &window,
    )
    .await
    .unwrap();
    let head = head.expect("a Fetch-only window admits Head");
    assert_eq!(head.body().seq, 1);
    assert_eq!(head.body().term, 1);
}

// Spec: specs/sync-reconciliation.md § "Manifest Log" [SYNC-022]
#[tokio::test]
async fn v2_reconciler_input_is_the_decrypted_diff() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-reconciler").await.unwrap();
    sequence(
        &owner,
        &space_id,
        &[file("a.txt", b"alpha"), file("b.txt", b"beta")],
    )
    .await
    .unwrap();
    let holder = TestNode::start().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    join_v2(&holder, &owner, &space_id, root.path())
        .await
        .unwrap();
    SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();

    let manifest = holder.state.space_v2.v2_manifest_input(&space_id);
    assert_eq!(manifest.len(), 2);
    assert_eq!(manifest[0].relative_path, "a.txt");
    assert_eq!(manifest[1].relative_path, "b.txt");
    let owner_entries = entries(&owner, &space_id);
    assert_eq!(
        manifest[0].content_hash,
        hex::encode(owner_entries["a.txt"].live_refs()[0].hash)
    );
    assert_eq!(
        manifest[1].content_hash,
        hex::encode(owner_entries["b.txt"].live_refs()[0].hash)
    );
    assert_eq!(manifest[0].last_seen_revision, "1");
    let plan = plan_reconciliation(ReconciliationInput {
        share_id: space_id.clone(),
        current_tracked_entries: Vec::new(),
        incoming_manifest: manifest,
        known_local_extras: Vec::new(),
        selection: kinhive_backend::fs::selection::SelectionMatcher::empty(),
    });
    assert_eq!(plan.actions.len(), 2);
    let mut created = std::collections::BTreeMap::new();
    for action in &plan.actions {
        match action {
            ReconciliationAction::Create {
                relative_path,
                content_hash,
                last_seen_revision,
            } => {
                created.insert(
                    relative_path.clone(),
                    (content_hash.clone(), last_seen_revision.clone()),
                );
            }
            other => panic!("expected Create, got {other:?}"),
        }
    }
    for path in ["a.txt", "b.txt"] {
        let (hash, revision) = created.get(path).expect("created action");
        assert_eq!(hash, &hex::encode(owner_entries[path].live_refs()[0].hash));
        assert_eq!(revision, "1");
    }

    // b.txt removed: its destination file goes and the manifest input drops it.
    sequence(&owner, &space_id, &[file("a.txt", b"alpha")])
        .await
        .unwrap();
    SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    let manifest = holder.state.space_v2.v2_manifest_input(&space_id);
    assert_eq!(manifest.len(), 1);
    assert_eq!(manifest[0].relative_path, "a.txt");
    assert!(!root.path().join("b.txt").exists());
    assert_eq!(std::fs::read(root.path().join("a.txt")).unwrap(), b"alpha");
}

// Spec: specs/sync-reconciliation.md § "Manifest Log" [SYNC-022]
#[tokio::test]
async fn sync_status_reports_sampled_heads() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-status").await.unwrap();
    sequence(&owner, &space_id, &[file("a.txt", b"one")])
        .await
        .unwrap();
    let holder = TestNode::start().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    join_v2(&holder, &owner, &space_id, root.path())
        .await
        .unwrap();
    SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    let status = holder.state.space_v2.sync_status(&space_id).unwrap();
    assert_eq!(status.held_term, Some(1));
    assert_eq!(status.held_seq, Some(1));
    assert!(!status.halted);
    let sample = status
        .sampled
        .iter()
        .find(|sample| sample.node_id == owner.state.our_node_id)
        .expect("owner sampled");
    assert!(sample.ok);
    assert_eq!(sample.term, Some(1));
    assert_eq!(sample.seq, Some(1));
}

#[tokio::test]
async fn one_known_source_declares_freshness_unguaranteed() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-freshness").await.unwrap();
    sequence(&owner, &space_id, &[file("a.txt", b"one")])
        .await
        .unwrap();
    let holder = TestNode::start().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    join_v2(&holder, &owner, &space_id, root.path())
        .await
        .unwrap();
    SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    let status = holder.state.space_v2.sync_status(&space_id).unwrap();
    assert_eq!(status.freshness, Freshness::Unguaranteed);
}

// ── Task 5: serving toggle and live set ─────────────────────────────────────

// Spec: specs/sync-reconciliation.md § "Serving Toggle and Store Copies" [SYNC-023]
// Spec: specs/sync-reconciliation.md § "Freeing a Mirrored Path" [SYNC-024]
#[tokio::test]
async fn serving_off_releases_the_store_copy_after_verified_write() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-release").await.unwrap();
    let content = b"release after the verified write".repeat(8192);
    sequence(&owner, &space_id, &[file("a.bin", &content)])
        .await
        .unwrap();
    let hash = entries(&owner, &space_id)["a.bin"].live_refs()[0].hash;
    let holder = TestNode::start().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    join_v2(&holder, &owner, &space_id, root.path())
        .await
        .unwrap();
    assert!(!holder.state.space_v2.serving(&space_id));
    SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();

    assert_eq!(std::fs::read(root.path().join("a.bin")).unwrap(), content);
    let verified = holder
        .state
        .space_v2
        .space(&space_id)
        .unwrap()
        .runtime
        .materialized
        .contains_key("a.bin");
    assert!(verified);

    wait_until(
        Duration::from_secs(30),
        Duration::from_millis(500),
        || async { Ok(!holder.state.blobs.blobs().has(Hash::from(hash)).await?) },
    )
    .await
    .expect("the store copy is released after a verified write");
    assert_eq!(std::fs::read(root.path().join("a.bin")).unwrap(), content);
}

// Spec: specs/sync-reconciliation.md § "Serving Toggle and Store Copies" [SYNC-023]
#[tokio::test]
async fn serving_on_keeps_and_serves_the_store_copy() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-serving-on").await.unwrap();
    let content = b"served from the store copy".repeat(4096);
    sequence(&owner, &space_id, &[file("a.bin", &content)])
        .await
        .unwrap();
    let hash = entries(&owner, &space_id)["a.bin"].live_refs()[0].hash;
    let holder = TestNode::start().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    join_v2(&holder, &owner, &space_id, root.path())
        .await
        .unwrap();
    holder
        .state
        .space_v2
        .set_serving(&space_id, true)
        .await
        .unwrap();
    SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    assert_eq!(std::fs::read(root.path().join("a.bin")).unwrap(), content);

    // Let at least one GC sweep pass: the serving store copy stays.
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(
        holder
            .state
            .blobs
            .blobs()
            .has(Hash::from(hash))
            .await
            .unwrap()
    );

    // Another peer fetches it from the serving holder over the byte plane.
    let client = TestNode::start().await.unwrap();
    learn_peer(&client, &holder).await;
    client
        .state
        .content_fetcher
        .fetch_from(
            &client.state.blobs,
            &client.state.download_stats,
            holder.state.endpoint.id(),
            Hash::from(hash),
        )
        .await
        .expect("serving holder serves its store copy");
    assert!(
        client
            .state
            .blobs
            .blobs()
            .has(Hash::from(hash))
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn rematerialisation_refetches_a_released_hash() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-rematerialise").await.unwrap();
    let content = b"refetch after release".repeat(4096);
    sequence(&owner, &space_id, &[file("a.bin", &content)])
        .await
        .unwrap();
    let hash = entries(&owner, &space_id)["a.bin"].live_refs()[0].hash;
    let holder = TestNode::start().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    join_v2(&holder, &owner, &space_id, root.path())
        .await
        .unwrap();
    SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    wait_until(
        Duration::from_secs(30),
        Duration::from_millis(500),
        || async { Ok(!holder.state.blobs.blobs().has(Hash::from(hash)).await?) },
    )
    .await
    .expect("released");
    std::fs::remove_file(root.path().join("a.bin")).unwrap();

    SpaceV2Service::materialize_entry(&holder.state, &space_id, "a.bin")
        .await
        .unwrap()
        .expect("entry materialized");
    assert_eq!(std::fs::read(root.path().join("a.bin")).unwrap(), content);
    assert!(
        holder
            .state
            .blobs
            .blobs()
            .has(Hash::from(hash))
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn release_never_deletes_a_hash_another_live_set_references() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-protected").await.unwrap();
    let content = b"still referenced by the owner live set".repeat(1024);
    sequence(&owner, &space_id, &[file("a.bin", &content)])
        .await
        .unwrap();
    let hash = entries(&owner, &space_id)["a.bin"].live_refs()[0].hash;
    assert!(
        owner
            .state
            .space_v2
            .live_content_hashes()
            .contains(&Hash::from(hash))
    );

    owner
        .state
        .space_v2
        .stage_release(&owner.state, &space_id, &[hash])
        .await
        .unwrap();
    wait_until(
        Duration::from_secs(30),
        Duration::from_millis(500),
        || async {
            Ok(owner
                .state
                .mirror_state
                .list_pending_reclaims(&space_id)
                .await?
                .is_empty())
        },
    )
    .await
    .expect("the staged reclaim plan completes");
    assert!(
        owner
            .state
            .blobs
            .blobs()
            .has(Hash::from(hash))
            .await
            .unwrap(),
        "a hash a live set references is never deleted"
    );
}

// Spec: specs/authorization.md § "Space Control Plane" [AUTH-054]
#[tokio::test]
async fn v2_hash_is_refused_to_a_requester_in_the_head_deny_register() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-deny-register").await.unwrap();
    sequence(&owner, &space_id, &[file("a.bin", b"before")])
        .await
        .unwrap();
    let h1 = entries(&owner, &space_id)["a.bin"].live_refs()[0].hash;

    let allowed_client = TestNode::start().await.unwrap();
    learn_peer(&allowed_client, &owner).await;
    allowed_client
        .state
        .content_fetcher
        .fetch_from(
            &allowed_client.state.blobs,
            &allowed_client.state.download_stats,
            owner.state.endpoint.id(),
            Hash::from(h1),
        )
        .await
        .expect("a non-denied requester fetches a v2 hash");

    let denied_client = TestNode::start().await.unwrap();
    learn_peer(&denied_client, &owner).await;
    SpaceV2Service::publish_deny_registers(
        &owner.state,
        &space_id,
        Vec::new(),
        &[denied_client.state.endpoint.id()],
    )
    .await
    .unwrap();
    sequence(&owner, &space_id, &[file("a.bin", b"after")])
        .await
        .unwrap();
    let h2 = entries(&owner, &space_id)["a.bin"].live_refs()[0].hash;
    assert!(!owner.state.space_v2.serves_hash_to(
        &space_id,
        &denied_client.state.our_node_id,
        &Hash::from(h2)
    ));
    assert!(owner.state.space_v2.serves_hash_to(
        &space_id,
        &allowed_client.state.our_node_id,
        &Hash::from(h2)
    ));
    let refused = denied_client
        .state
        .content_fetcher
        .fetch_from(
            &denied_client.state.blobs,
            &denied_client.state.download_stats,
            owner.state.endpoint.id(),
            Hash::from(h2),
        )
        .await;
    assert!(
        refused.is_err(),
        "a denied requester is refused the byte plane"
    );
}

#[tokio::test]
async fn two_copies_disk_measurement_serving_off_and_on() {
    fn dir_bytes(root: &std::path::Path) -> u64 {
        walkdir::WalkDir::new(root)
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.metadata().ok())
            .filter(|meta| meta.is_file())
            .map(|meta| meta.len())
            .sum()
    }

    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-two-copies").await.unwrap();
    let content: Vec<u8> = (0..512 * 1024u32)
        .map(|i| ((i.wrapping_mul(2_654_435_761)) >> 13) as u8)
        .collect();
    sequence(&owner, &space_id, &[file("a.bin", &content)])
        .await
        .unwrap();
    let hash = entries(&owner, &space_id)["a.bin"].live_refs()[0].hash;

    // Serving off: the store copy is released after the verified write, so the
    // node holds the destination file plus the small manifest blobs.
    let off_holder = TestNode::start().await.unwrap();
    let off_root = tempfile::tempdir().unwrap();
    join_v2(&off_holder, &owner, &space_id, off_root.path())
        .await
        .unwrap();
    SpaceV2Service::sync_space(&off_holder.state, &space_id)
        .await
        .unwrap();
    assert_eq!(
        std::fs::read(off_root.path().join("a.bin")).unwrap(),
        content
    );
    let off_store_before = dir_bytes(&off_holder.data_dir.path().join("blobs"));
    wait_until(
        Duration::from_secs(30),
        Duration::from_millis(500),
        || async { Ok(!off_holder.state.blobs.blobs().has(Hash::from(hash)).await?) },
    )
    .await
    .expect("serving-off release");
    let off_store_after = dir_bytes(&off_holder.data_dir.path().join("blobs"));
    let off_dest = dir_bytes(off_root.path());
    assert!(
        off_store_before.saturating_sub(off_store_after) >= content.len() as u64,
        "the released store copy accounted for the content"
    );
    assert_eq!(off_dest, content.len() as u64);

    // Serving on: the store copy stays and the destination file exists too.
    let on_holder = TestNode::start().await.unwrap();
    let on_root = tempfile::tempdir().unwrap();
    join_v2(&on_holder, &owner, &space_id, on_root.path())
        .await
        .unwrap();
    on_holder
        .state
        .space_v2
        .set_serving(&space_id, true)
        .await
        .unwrap();
    SpaceV2Service::sync_space(&on_holder.state, &space_id)
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_secs(5)).await;
    let on_store = dir_bytes(&on_holder.data_dir.path().join("blobs"));
    let on_dest = dir_bytes(on_root.path());
    assert!(
        on_holder
            .state
            .blobs
            .blobs()
            .has(Hash::from(hash))
            .await
            .unwrap()
    );
    assert_eq!(on_dest, content.len() as u64);
    assert!(
        on_store > off_store_after,
        "serving on keeps the store copy"
    );
    println!(
        "two copies measurement: content={}B serving-off store before={}B after={}B dest={}B; serving-on store={}B dest={}B",
        content.len(),
        off_store_before,
        off_store_after,
        off_dest,
        on_store,
        on_dest
    );
}

#[tokio::test]
async fn v2_live_set_does_not_read_documents() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-live-set").await.unwrap();
    sequence(&owner, &space_id, &[file("a.bin", b"live")])
        .await
        .unwrap();
    let hash = entries(&owner, &space_id)["a.bin"].live_refs()[0].hash;
    // No documents exist on the node; the live set still protects the hash.
    let mut list = std::pin::pin!(owner.state.docs.list().await.unwrap());
    assert!(futures_util::StreamExt::next(&mut list).await.is_none());
    let live = owner.state.space_v2.live_content_hashes();
    assert_eq!(live.len(), 1);
    assert!(live.contains(&Hash::from(hash)));
}

#[tokio::test]
async fn a_failed_sequence_pass_stages_its_blob_for_reclaim() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-failed-pass").await.unwrap();
    let mut missing = file("b.bin", b"never read");
    missing.source = std::path::PathBuf::from("/nonexistent/kinhive-v2-source.bin");
    let result = sequence(
        &owner,
        &space_id,
        &[file("a.bin", b"already sealed"), missing],
    )
    .await;
    assert!(result.is_err(), "the missing source fails the pass");
    let staged = owner
        .state
        .mirror_state
        .list_pending_reclaims(&space_id)
        .await
        .unwrap();
    assert_eq!(
        staged.len(),
        1,
        "the blob sealed before the failure is staged for reclaim: {staged:?}"
    );
}

#[tokio::test]
async fn revoked_reader_cannot_release_the_rotated_epoch() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-revoke-release").await.unwrap();
    sequence(&owner, &space_id, &[file("a.txt", b"one")])
        .await
        .unwrap();
    let holder = TestNode::start().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    join_v2(&holder, &owner, &space_id, root.path())
        .await
        .unwrap();
    let window = held_window(&holder, &space_id).await;

    let released = owner
        .state
        .space_v2
        .release_current_epoch(&space_id, &window, now())
        .await
        .unwrap()
        .expect("a Read holder gets the current epoch");
    assert_eq!(released.epoch, 0);

    let grants = owner
        .state
        .ticket_store
        .projected_peer_grants_for_share(&space_id)
        .await
        .unwrap();
    let grant = grants
        .iter()
        .find(|grant| grant.node_id == holder.state.endpoint.id().to_string())
        .expect("holder's grant")
        .clone();
    let removal = GrantRemoval {
        grants: vec![RevokedGrant {
            node_id: grant.node_id.clone(),
            share_id: space_id.clone(),
        }],
        ..GrantRemoval::default()
    };
    kinhive_backend::services::revocation_service::revoke_grants(
        &owner.state,
        &removal,
        Vec::new(),
    )
    .await
    .unwrap();
    assert_eq!(newest_head(&owner, &space_id).body().key_epoch, 1);

    let refused = owner
        .state
        .space_v2
        .release_current_epoch(&space_id, &window, now())
        .await
        .unwrap();
    assert!(
        refused.is_none(),
        "the revoked window cannot release the rotated epoch"
    );
}

#[tokio::test]
async fn serving_holder_refuses_a_hash_to_a_node_in_its_held_head_deny_register() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-holder-deny").await.unwrap();
    sequence(&owner, &space_id, &[file("a.txt", b"one")])
        .await
        .unwrap();
    let content_hash = entries(&owner, &space_id)["a.txt"].live_refs()[0].hash;

    let holder = TestNode::start().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    join_v2(&holder, &owner, &space_id, root.path())
        .await
        .unwrap();
    SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    holder
        .state
        .space_v2
        .set_serving(&space_id, true)
        .await
        .unwrap();

    let denied = TestNode::start().await.unwrap();
    let denied_id = denied.state.endpoint.id().to_string();
    SpaceV2Service::publish_deny_registers(
        &owner.state,
        &space_id,
        Vec::new(),
        &[denied.state.endpoint.id()],
    )
    .await
    .unwrap();
    SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();

    assert!(
        !holder
            .state
            .space_v2
            .serves_hash_to(&space_id, &denied_id, &Hash::from(content_hash)),
        "the holder reads the deny register from the head it accepted"
    );
    let other = TestNode::start().await.unwrap();
    assert!(
        holder.state.space_v2.serves_hash_to(
            &space_id,
            &other.state.our_node_id,
            &Hash::from(content_hash)
        ),
        "any other node is still served"
    );
}

/// A copy of a node's data directory without its blob store.
fn data_without_blobs(source: &std::path::Path) -> tempfile::TempDir {
    let copy = tempfile::tempdir().unwrap();
    for entry in walkdir::WalkDir::new(source) {
        let entry = entry.unwrap();
        let rel = entry.path().strip_prefix(source).unwrap();
        let name = rel.to_string_lossy();
        if name.starts_with("blobs") || name.starts_with("docs") {
            continue;
        }
        let target = copy.path().join(rel);
        if entry.file_type().is_dir() {
            std::fs::create_dir_all(&target).unwrap();
        } else if entry.file_type().is_file() {
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::copy(entry.path(), &target).unwrap();
        }
    }
    copy
}

/// Spec: specs/space-identity.md § "Space Engine" [SPACE-016]
#[tokio::test]
async fn missing_owner_page_refuses_to_sign() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-missing-page").await.unwrap();
    sequence(&owner, &space_id, &[file("a.txt", b"one")])
        .await
        .unwrap();
    let healthy = owner.close_returning_dir().await;

    // A node restored from its events and keys alone: it refuses to serve
    // rather than sign over the missing snapshot, and says what to do.
    let restored = data_without_blobs(healthy.path());
    let key_file = restored
        .path()
        .join("keys")
        .join(format!("{space_id}.json"));
    let err = match TestNode::start_in(restored).await {
        Ok(_) => panic!("a restore without the snapshot blobs must refuse to start"),
        Err(err) => format!("{err:#}"),
    };
    for part in [
        "snapshot index",
        "v2-missing-page",
        space_id.as_str(),
        key_file.to_str().unwrap(),
    ] {
        assert!(err.contains(part), "the failure names {part}: {err}");
    }
}

/// A snapshot blob the store lists but cannot read is named like a missing
/// one.
///
/// Spec: specs/space-identity.md § "Space Engine" [SPACE-016]
#[tokio::test]
async fn a_damaged_snapshot_page_is_named_in_the_startup_error() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-damaged-page").await.unwrap();
    // Long paths grow the pages past the size the store keeps inline, so some
    // are files of their own.
    let dirs = vec!["d".repeat(200); 50].join("/");
    let files: Vec<_> = (0..300)
        .map(|n| {
            let mut input = file("x", b"x");
            input.path = format!("{dirs}/{n:03}.txt");
            input
        })
        .collect();
    sequence(&owner, &space_id, &files).await.unwrap();
    let pages: Vec<String> = owner
        .state
        .space_v2
        .space(&space_id)
        .unwrap()
        .runtime
        .pages
        .keys()
        .map(hex::encode)
        .collect();
    let data = owner.close_returning_dir().await;
    let mut damaged = Vec::new();
    for entry in walkdir::WalkDir::new(data.path().join("blobs")) {
        let entry = entry.unwrap();
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(page) = pages.iter().find(|page| name == format!("{page}.data")) {
            std::fs::write(entry.path(), b"").unwrap();
            damaged.push(page.clone());
        }
    }
    assert!(!damaged.is_empty(), "some page is stored as a file");
    let err = match TestNode::start_in(data).await {
        Ok(_) => panic!("a damaged snapshot must refuse to start"),
        Err(err) => format!("{err:#}"),
    };
    assert!(
        damaged
            .iter()
            .any(|page| err.contains(&format!("snapshot page {page} is unreadable"))),
        "the failure names the damaged page: {err}"
    );
}

/// The way out the startup error names: without its key file the damaged
/// Space no longer blocks the start and can be removed for good.
///
/// Spec: specs/space-identity.md § "Space Engine" [SPACE-016]
#[tokio::test]
async fn a_damaged_owned_space_is_given_up_by_moving_its_key_file() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-give-up").await.unwrap();
    sequence(&owner, &space_id, &[file("a.txt", b"one")])
        .await
        .unwrap();
    let healthy = owner.close_returning_dir().await;
    let restored = data_without_blobs(healthy.path());
    let key_file = restored
        .path()
        .join("keys")
        .join(format!("{space_id}.json"));
    let away = tempfile::tempdir().unwrap();
    std::fs::copy(&key_file, away.path().join("key.json")).unwrap();
    std::fs::remove_file(&key_file).unwrap();

    let node = TestNode::start_in(restored).await.unwrap();
    kinhive_backend::services::share_service::remove_share(&node.state, &space_id, false)
        .await
        .unwrap();
    assert!(!node.state.space_v2.knows(&space_id));

    // Removed for good: even a key file put back does not revive it.
    let data = node.close_returning_dir().await;
    std::fs::copy(away.path().join("key.json"), &key_file).unwrap();
    let node = TestNode::start_in(data).await.unwrap();
    assert!(!node.state.space_v2.knows(&space_id));
}

#[tokio::test]
async fn owner_serves_pages_and_content_after_restart() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-owner-restart").await.unwrap();
    sequence(&owner, &space_id, &[file("a.txt", b"one")])
        .await
        .unwrap();
    let content_hash = entries(&owner, &space_id)["a.txt"].live_refs()[0].hash;
    let dir = owner.close_returning_dir().await;
    let owner = TestNode::start_in(dir).await.unwrap();

    assert!(
        owner
            .state
            .space_v2
            .space_references_hash(&space_id, &content_hash)
    );
    let holder = TestNode::start().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    join_v2(&holder, &owner, &space_id, root.path())
        .await
        .unwrap();
    let outcome = SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    assert!(!outcome.key_pending);
    assert_eq!(std::fs::read(root.path().join("a.txt")).unwrap(), b"one");
    assert!(owner.state.space_v2.serves_hash_to(
        &space_id,
        &holder.state.our_node_id,
        &Hash::from(content_hash)
    ));
}

#[tokio::test]
async fn holder_resumes_v2_sync_after_restart() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-holder-restart").await.unwrap();
    sequence(&owner, &space_id, &[file("a.txt", b"one")])
        .await
        .unwrap();
    let holder = TestNode::start().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    join_v2(&holder, &owner, &space_id, root.path())
        .await
        .unwrap();
    SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    let held_seq = held_head(&holder, &space_id).body().seq;

    let dir = holder.close_returning_dir().await;
    let holder = TestNode::start_in(dir).await.unwrap();
    assert!(holder.state.space_v2.is_v2(&space_id));
    assert!(
        holder
            .state
            .space_v2
            .space(&space_id)
            .unwrap()
            .runtime
            .join
            .is_some()
    );
    assert_eq!(held_head(&holder, &space_id).body().seq, held_seq);

    let lower = sign_head_for(
        &owner,
        &space_id,
        1,
        0,
        held_seq.saturating_sub(1),
        [3; 32],
        None,
        vec![],
        vec![],
    );
    assert_eq!(
        holder.state.space_v2.offer_head(&space_id, &lower).unwrap(),
        HeadAcceptance::Older,
        "a lower head stays rejected after the restart"
    );

    sequence(&owner, &space_id, &[file("a.txt", b"two")])
        .await
        .unwrap();
    let outcome = SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    assert_eq!(outcome.accepted_seq, Some(held_seq + 1));
    assert_eq!(std::fs::read(root.path().join("a.txt")).unwrap(), b"two");
}

#[tokio::test]
async fn shares_list_includes_v2_spaces() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-listed").await.unwrap();
    let listed = |node: &TestNode| {
        let app = node.app.clone();
        async move {
            let resp = app
                .oneshot(
                    Request::builder()
                        .uri("/api/sharesList")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::OK);
            json_body(resp).await.unwrap()
        }
    };
    let json = listed(&owner).await;
    let ids: Vec<&str> = json
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|space| space["id"].as_str())
        .collect();
    assert!(
        ids.contains(&space_id.as_str()),
        "an owned v2 Space is listed: {json}"
    );

    let holder = TestNode::start().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    join_v2(&holder, &owner, &space_id, root.path())
        .await
        .unwrap();
    let json = listed(&holder).await;
    let ids: Vec<&str> = json
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|space| space["id"].as_str())
        .collect();
    assert!(
        ids.contains(&space_id.as_str()),
        "a joined v2 Space is listed: {json}"
    );
}

#[tokio::test]
async fn v2_holder_does_not_overwrite_a_local_only_file() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-local-only").await.unwrap();
    sequence(&owner, &space_id, &[file("a.txt", b"from-owner")])
        .await
        .unwrap();
    let holder = TestNode::start().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("a.txt"), b"local-only").unwrap();
    join_v2(&holder, &owner, &space_id, root.path())
        .await
        .unwrap();
    let outcome = SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    assert!(
        outcome
            .failures
            .iter()
            .any(|failure| failure.contains("a.txt")),
        "the collision is reported: {:?}",
        outcome.failures
    );
    assert_eq!(
        std::fs::read(root.path().join("a.txt")).unwrap(),
        b"local-only"
    );
    let conflicts = holder
        .state
        .mirror_state
        .list_active_conflicts(&space_id)
        .await
        .unwrap();
    assert!(
        conflicts
            .iter()
            .any(|conflict| conflict.relative_path == "a.txt"),
        "the collision is recorded as a conflict: {conflicts:?}"
    );
}

#[tokio::test]
async fn v2_holder_refuses_to_write_through_a_symlinked_directory() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-symlink-dir").await.unwrap();
    sequence(&owner, &space_id, &[file("evil/payload.txt", b"escaped")])
        .await
        .unwrap();
    let holder = TestNode::start().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), root.path().join("evil")).unwrap();
    join_v2(&holder, &owner, &space_id, root.path())
        .await
        .unwrap();
    let outcome = SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    assert!(
        !outcome.failures.is_empty(),
        "the symlinked directory fails"
    );
    assert!(
        !outside.path().join("payload.txt").exists(),
        "nothing is written through the symlink"
    );
}

#[tokio::test]
async fn v2_tombstone_does_not_delete_a_local_only_file() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-local-only-tombstone").await.unwrap();
    sequence(&owner, &space_id, &[file("a.txt", b"from-owner")])
        .await
        .unwrap();
    let holder = TestNode::start().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("a.txt"), b"local-only").unwrap();
    join_v2(&holder, &owner, &space_id, root.path())
        .await
        .unwrap();
    SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    sequence(&owner, &space_id, &[]).await.unwrap();
    SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    assert_eq!(
        std::fs::read(root.path().join("a.txt")).unwrap(),
        b"local-only",
        "a path the mirror never materialised is not deleted"
    );
}

#[tokio::test]
async fn v2_holder_replaces_a_file_with_a_directory() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-file-to-dir").await.unwrap();
    let holder = TestNode::start().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    join_v2(&holder, &owner, &space_id, root.path())
        .await
        .unwrap();
    sequence(&owner, &space_id, &[file("a", b"file")])
        .await
        .unwrap();
    SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    assert_eq!(std::fs::read(root.path().join("a")).unwrap(), b"file");

    sequence(&owner, &space_id, &[file("a/b.txt", b"nested")])
        .await
        .unwrap();
    SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    assert_eq!(
        std::fs::read(root.path().join("a/b.txt")).unwrap(),
        b"nested"
    );

    sequence(&owner, &space_id, &[file("a", b"back-to-file")])
        .await
        .unwrap();
    SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    assert_eq!(
        std::fs::read(root.path().join("a")).unwrap(),
        b"back-to-file"
    );
}

#[tokio::test]
async fn one_failing_path_does_not_block_others_and_is_retried() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-retry").await.unwrap();
    sequence(
        &owner,
        &space_id,
        &[file("x.txt", b"x"), file("bad.txt", b"owner")],
    )
    .await
    .unwrap();
    let holder = TestNode::start().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("bad.txt"), b"local-only").unwrap();
    join_v2(&holder, &owner, &space_id, root.path())
        .await
        .unwrap();
    let outcome = SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    assert_eq!(
        std::fs::read(root.path().join("x.txt")).unwrap(),
        b"x",
        "one failing path does not block the others"
    );
    assert!(
        outcome
            .failures
            .iter()
            .any(|failure| failure.contains("bad.txt")),
        "the colliding path is reported: {:?}",
        outcome.failures
    );
    assert!(
        holder
            .state
            .space_v2
            .space(&space_id)
            .unwrap()
            .runtime
            .materialized_seq
            .is_none(),
        "the head is not fully materialised yet"
    );

    // Clearing the collision lets the duplicate head retry materialisation.
    std::fs::remove_file(root.path().join("bad.txt")).unwrap();
    let outcome = SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    assert!(outcome.failures.is_empty(), "{:?}", outcome.failures);
    assert_eq!(
        std::fs::read(root.path().join("bad.txt")).unwrap(),
        b"owner"
    );
    assert_eq!(
        holder
            .state
            .space_v2
            .space(&space_id)
            .unwrap()
            .runtime
            .materialized_seq,
        Some((
            held_head(&holder, &space_id).body().term,
            held_head(&holder, &space_id).body().seq
        ))
    );
}

#[tokio::test]
async fn unchanged_entries_are_not_refetched_on_the_next_head() {
    use std::os::unix::fs::MetadataExt;
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-unchanged").await.unwrap();
    sequence(
        &owner,
        &space_id,
        &[file("a.txt", b"alpha"), file("b.txt", b"beta")],
    )
    .await
    .unwrap();
    let holder = TestNode::start().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    join_v2(&holder, &owner, &space_id, root.path())
        .await
        .unwrap();
    SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    let a_before = std::fs::metadata(root.path().join("a.txt")).unwrap();
    let b_inode = std::fs::metadata(root.path().join("b.txt")).unwrap().ino();

    sequence(
        &owner,
        &space_id,
        &[file("a.txt", b"alpha"), file("b.txt", b"beta-v2")],
    )
    .await
    .unwrap();
    let outcome = SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    assert_eq!(outcome.materialized, vec!["b.txt".to_owned()]);
    let a_after = std::fs::metadata(root.path().join("a.txt")).unwrap();
    assert_eq!(a_before.ino(), a_after.ino(), "a.txt was not rewritten");
    assert_eq!(std::fs::read(root.path().join("a.txt")).unwrap(), b"alpha");
    assert_ne!(
        b_inode,
        std::fs::metadata(root.path().join("b.txt")).unwrap().ino(),
        "b.txt was rewritten"
    );
    assert_eq!(
        std::fs::read(root.path().join("b.txt")).unwrap(),
        b"beta-v2"
    );
}

#[tokio::test]
async fn removing_a_v2_space_forgets_it_and_stages_its_hashes() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-remove").await.unwrap();
    sequence(&owner, &space_id, &[file("a.txt", b"alpha")])
        .await
        .unwrap();
    let content_hash = entries(&owner, &space_id)["a.txt"].live_refs()[0].hash;
    assert!(
        owner
            .state
            .mirror_state
            .list_pending_reclaims(&space_id)
            .await
            .unwrap()
            .is_empty()
    );
    kinhive_backend::services::share_service::remove_share(&owner.state, &space_id, false)
        .await
        .unwrap();
    assert!(
        !owner.state.space_v2.knows(&space_id),
        "a removed Space leaves the service cache"
    );
    assert!(!owner.state.space_v2.is_v2(&space_id));
    assert!(!owner.state.space_v2.is_owner(&space_id));
    let pending = owner
        .state
        .mirror_state
        .list_pending_reclaims(&space_id)
        .await
        .unwrap();
    assert!(
        pending.contains(&hex::encode(content_hash)),
        "the content hash is staged for reclaim: {pending:?}"
    );
    assert!(
        !owner
            .state
            .space_v2
            .live_content_hashes()
            .contains(&iroh_blobs::Hash::from(content_hash)),
        "the removed Space no longer protects its bytes"
    );
}

#[tokio::test]
async fn compacting_stages_the_hashes_of_dropped_page_sets() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-compact-stage").await.unwrap();
    sequence(&owner, &space_id, &[file("a.txt", b"one")])
        .await
        .unwrap();
    let old_hash = entries(&owner, &space_id)["a.txt"].live_refs()[0].hash;
    sequence(&owner, &space_id, &[file("a.txt", b"two")])
        .await
        .unwrap();
    let new_hash = entries(&owner, &space_id)["a.txt"].live_refs()[0].hash;
    let head_seq = newest_head(&owner, &space_id).body().seq;
    let compacted = owner
        .state
        .space_v2
        .compact(&owner.state, &space_id, head_seq)
        .await
        .unwrap();
    assert!(compacted >= 1, "at least one page set was dropped");
    let pending = owner
        .state
        .mirror_state
        .list_pending_reclaims(&space_id)
        .await
        .unwrap();
    assert!(
        pending.contains(&hex::encode(old_hash)),
        "the dropped version's content ref is staged: {pending:?}"
    );
    assert!(
        !pending.contains(&hex::encode(new_hash)),
        "a hash a retained set still names stays live: {pending:?}"
    );
}

#[tokio::test]
async fn deny_registers_prune_once_the_revocation_window_closes() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-deny-prune").await.unwrap();
    sequence(&owner, &space_id, &[file("a.txt", b"one")])
        .await
        .unwrap();
    let holder = TestNode::start().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    join_v2(&holder, &owner, &space_id, root.path())
        .await
        .unwrap();
    SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    let grants = owner
        .state
        .ticket_store
        .projected_peer_grants_for_share(&space_id)
        .await
        .unwrap();
    let grant = grants
        .iter()
        .find(|grant| grant.node_id == holder.state.endpoint.id().to_string())
        .expect("holder's grant")
        .clone();
    let grant_key = kinhive_backend::store::window_store::grant_key(&grant.grant_id).unwrap();
    let removal = GrantRemoval {
        grants: vec![RevokedGrant {
            node_id: grant.node_id.clone(),
            share_id: space_id.clone(),
        }],
        ..GrantRemoval::default()
    };
    kinhive_backend::services::revocation_service::revoke_grants(
        &owner.state,
        &removal,
        Vec::new(),
    )
    .await
    .unwrap();
    let node_hash = kinhive_protocol::deny_node_hash(
        &space_id.parse::<kinhive_protocol::SpaceId>().unwrap(),
        &holder.state.endpoint.id(),
    );
    let head = newest_head(&owner, &space_id);
    assert!(head.body().denied_grants.as_slice().contains(&grant_key));
    assert!(head.body().denied_nodes.as_slice().contains(&node_hash));
    let record = owner
        .state
        .ticket_store
        .materialize_grant(&grant.grant_id)
        .await
        .unwrap()
        .unwrap();
    let prune_at = record
        .state
        .closed_prune_at
        .expect("a closed grant carries its prune instant");

    SpaceV2Service::rotate_epoch(
        &owner.state,
        &space_id,
        "test-keep",
        prune_at.saturating_sub(1),
    )
    .await
    .unwrap();
    let kept = newest_head(&owner, &space_id);
    assert!(
        kept.body().denied_grants.as_slice().contains(&grant_key),
        "the entry stays listed until the horizon passes"
    );
    assert!(kept.body().denied_nodes.as_slice().contains(&node_hash));

    SpaceV2Service::rotate_epoch(&owner.state, &space_id, "test-prune", prune_at)
        .await
        .unwrap();
    let pruned = newest_head(&owner, &space_id);
    assert!(
        !pruned.body().denied_grants.as_slice().contains(&grant_key),
        "the entry is pruned once its revocation window closed"
    );
    assert!(!pruned.body().denied_nodes.as_slice().contains(&node_hash));
}

#[tokio::test]
async fn a_reinvited_node_is_served_again() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-reinvite").await.unwrap();
    sequence(&owner, &space_id, &[file("a.txt", b"one")])
        .await
        .unwrap();
    let holder = TestNode::start().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    join_v2(&holder, &owner, &space_id, root.path())
        .await
        .unwrap();
    SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();

    let grants = owner
        .state
        .ticket_store
        .projected_peer_grants_for_share(&space_id)
        .await
        .unwrap();
    let grant = grants
        .iter()
        .find(|grant| grant.node_id == holder.state.endpoint.id().to_string())
        .expect("holder's grant")
        .clone();
    let removal = GrantRemoval {
        grants: vec![RevokedGrant {
            node_id: grant.node_id.clone(),
            share_id: space_id.clone(),
        }],
        ..GrantRemoval::default()
    };
    kinhive_backend::services::revocation_service::revoke_grants(
        &owner.state,
        &removal,
        Vec::new(),
    )
    .await
    .unwrap();
    let space_key = space_id.parse::<kinhive_protocol::SpaceId>().unwrap();
    let node_hash = kinhive_protocol::deny_node_hash(&space_key, &holder.state.endpoint.id());
    assert!(
        newest_head(&owner, &space_id)
            .body()
            .denied_nodes
            .as_slice()
            .contains(&node_hash)
    );

    // A fresh active grant for the same node (normally minted by a claim)
    // un-denies it: readmission signs a head without its hash.
    let fresh_grant = "0123456789abcdef0123456789abcdef";
    let events = vec![window_service::grant_event(
        fresh_grant,
        kinhive_backend::domain::grant_reducer::GrantEvent::Created {
            node_id: holder.state.endpoint.id().to_string(),
            share_id: space_id.clone(),
            capability: "Read".to_owned(),
            entitlement_id: None,
            epoch: 0,
            write_scope: None,
        },
    )];
    kinhive_backend::store::event_emitter::emit_strict(&owner.state.ticket_store, &events)
        .await
        .unwrap();
    SpaceV2Service::readmit_node(
        &owner.state.space_v2,
        &owner.state.ticket_store,
        owner.state.endpoint.secret_key(),
        &space_id,
        holder.state.endpoint.id(),
        window_service::now_secs(),
    )
    .await
    .unwrap();
    let head = newest_head(&owner, &space_id);
    assert!(
        !head.body().denied_nodes.as_slice().contains(&node_hash),
        "an active grant un-denies the node"
    );
    assert!(
        head.body()
            .denied_grants
            .as_slice()
            .contains(&kinhive_backend::store::window_store::grant_key(&grant.grant_id).unwrap()),
        "the revoked grant stays listed until its prune instant"
    );
    let _ = fresh_grant;
}

#[tokio::test]
async fn creating_a_v2_space_with_a_root_publishes_its_files() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(root.path().join("sub")).unwrap();
    std::fs::write(root.path().join("a.txt"), b"hello").unwrap();
    std::fs::write(root.path().join("sub/b.txt"), b"world").unwrap();
    let created = kinhive_backend::services::share_service::create_share(
        owner.state.clone(),
        "v2-root-publish".to_owned(),
        Some(root.path().to_str().unwrap().to_owned()),
    )
    .await
    .unwrap();
    let space_id = created.id.to_string();
    let published = entries(&owner, &space_id);
    assert_eq!(
        published.get("a.txt").map(|entry| entry.live_refs().len()),
        Some(1),
        "the initial head names the root's files: {:?}",
        published.keys().collect::<Vec<_>>()
    );
    assert!(published.contains_key("sub/b.txt"));

    let holder = TestNode::start().await.unwrap();
    let mirror = tempfile::tempdir().unwrap();
    join_v2(&holder, &owner, &space_id, mirror.path())
        .await
        .unwrap();
    SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    assert_eq!(
        std::fs::read(mirror.path().join("a.txt")).unwrap(),
        b"hello"
    );
    assert_eq!(
        std::fs::read(mirror.path().join("sub/b.txt")).unwrap(),
        b"world"
    );
}

async fn rooted_v2_share(owner: &TestNode, name: &str, root: &std::path::Path) -> String {
    kinhive_backend::services::share_service::create_share(
        owner.state.clone(),
        name.to_owned(),
        Some(root.to_str().unwrap().to_owned()),
    )
    .await
    .unwrap()
    .id
    .to_string()
}

/// The present (not tombstoned) paths of the owner's snapshot.
fn live_paths(owner: &TestNode, space_id: &str) -> Vec<String> {
    entries(owner, space_id)
        .into_iter()
        .filter(|(_, entry)| !entry.is_tombstone())
        .map(|(path, _)| path)
        .collect()
}

async fn wait_for_paths(owner: &TestNode, space_id: &str, expected: &[&str]) {
    let result = wait_until(
        Duration::from_secs(20),
        Duration::from_millis(100),
        || async { Ok(live_paths(owner, space_id) == expected) },
    )
    .await;
    assert!(
        result.is_ok(),
        "expected {expected:?}, published {:?}",
        live_paths(owner, space_id)
    );
}

/// Spec: specs/watcher-behavior.md § "Owned Spaces (v2)" [WATCH-013]
#[tokio::test]
async fn a_change_under_an_owned_v2_root_signs_a_head() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("a.txt"), b"one").unwrap();
    std::fs::write(root.path().join("gone.txt"), b"gone").unwrap();
    let space_id = rooted_v2_share(&owner, "v2-watch", root.path()).await;
    let first = newest_head(&owner, &space_id).body().seq;
    let holder = TestNode::start().await.unwrap();
    let mirror = tempfile::tempdir().unwrap();
    join_v2(&holder, &owner, &space_id, mirror.path())
        .await
        .unwrap();

    std::fs::write(root.path().join("a.txt"), b"two").unwrap();
    std::fs::remove_file(root.path().join("gone.txt")).unwrap();
    std::fs::create_dir(root.path().join("sub")).unwrap();
    std::fs::write(root.path().join("sub/new.txt"), b"new").unwrap();
    wait_for_paths(&owner, &space_id, &["a.txt", "sub/new.txt"]).await;
    assert!(entries(&owner, &space_id)["gone.txt"].is_tombstone());

    let result = wait_until(
        Duration::from_secs(20),
        Duration::from_millis(200),
        || async {
            let _ = SpaceV2Service::sync_space(&holder.state, &space_id).await;
            Ok(
                std::fs::read(mirror.path().join("a.txt")).is_ok_and(|bytes| bytes == b"two")
                    && mirror.path().join("sub/new.txt").exists()
                    && !mirror.path().join("gone.txt").exists(),
            )
        },
    )
    .await;
    assert!(result.is_ok(), "the holder follows the owner's edits");

    // Reading the tree must not wake the watcher into signing more heads.
    let settled = newest_head(&owner, &space_id).body().seq;
    assert!(settled > first);
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(newest_head(&owner, &space_id).body().seq, settled);
}

/// Spec: specs/watcher-behavior.md § "Owned Spaces (v2)" [WATCH-013]
#[tokio::test]
async fn an_owned_v2_root_publishes_through_the_ignore_and_reserved_name_rules() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join(".kinhiveignore"), b"*.log\n").unwrap();
    std::fs::write(root.path().join(".kinhive-select"), b"a.txt\n").unwrap();
    std::fs::write(root.path().join(".bl-tmp-1-0"), b"partial").unwrap();
    std::fs::write(root.path().join("a.txt"), b"a").unwrap();
    std::fs::write(root.path().join("b.log"), b"b").unwrap();
    let space_id = rooted_v2_share(&owner, "v2-ignore", root.path()).await;
    assert_eq!(live_paths(&owner, &space_id), ["a.txt"]);

    std::fs::write(root.path().join(".kinhiveignore"), b"a.txt\n").unwrap();
    wait_for_paths(&owner, &space_id, &["b.log"]).await;
}

/// Spec: specs/watcher-behavior.md § "Owned Spaces (v2)" [WATCH-013]
#[tokio::test]
async fn an_owned_v2_watcher_resumes_after_restart() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("a.txt"), b"a").unwrap();
    std::fs::write(root.path().join("offline-delete.txt"), b"x").unwrap();
    let space_id = rooted_v2_share(&owner, "v2-watch-restart", root.path()).await;

    let data = owner.close_returning_dir().await;
    std::fs::remove_file(root.path().join("offline-delete.txt")).unwrap();
    std::fs::write(root.path().join("offline.txt"), b"offline").unwrap();
    let owner = TestNode::start_in(data).await.unwrap();
    wait_for_paths(&owner, &space_id, &["a.txt", "offline.txt"]).await;
    std::fs::write(root.path().join("online.txt"), b"online").unwrap();
    wait_for_paths(&owner, &space_id, &["a.txt", "offline.txt", "online.txt"]).await;
}

/// An unmounted disk leaves an empty mount point: no deletion is published.
///
/// Spec: specs/watcher-behavior.md § "Owned Spaces (v2)" [WATCH-014]
#[tokio::test]
async fn an_emptied_mount_point_publishes_no_deletions() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("disk");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("a.txt"), b"a").unwrap();
    let space_id = rooted_v2_share(&owner, "v2-unmounted", &root).await;

    let data = owner.close_returning_dir().await;
    std::fs::rename(&root, parent.path().join("away")).unwrap();
    std::fs::create_dir(&root).unwrap();
    let owner = TestNode::start_in(data).await.unwrap();
    let before = newest_head(&owner, &space_id).body().seq;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(live_paths(&owner, &space_id), ["a.txt"]);
    assert_eq!(newest_head(&owner, &space_id).body().seq, before);
}

/// Deleting the last file of a root the watcher knows is a real deletion.
///
/// Spec: specs/watcher-behavior.md § "Owned Spaces (v2)" [WATCH-014]
#[tokio::test]
async fn deleting_the_last_file_of_a_watched_root_is_published() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("a.txt"), b"a").unwrap();
    let space_id = rooted_v2_share(&owner, "v2-last-file", root.path()).await;
    std::fs::remove_file(root.path().join("a.txt")).unwrap();
    wait_for_paths(&owner, &space_id, &[]).await;
}

/// Spec: specs/watcher-behavior.md § "Owned Spaces (v2)" [WATCH-015]
#[cfg(unix)]
#[tokio::test]
async fn an_unreadable_path_keeps_its_published_entry() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |path: &std::path::Path, mode| {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    let owner = owner_with_v2_enabled().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("dir");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("inner.txt"), b"inner").unwrap();
    std::fs::write(root.path().join("locked.txt"), b"locked").unwrap();
    let space_id = rooted_v2_share(&owner, "v2-unreadable", root.path()).await;

    std::fs::write(root.path().join("locked.txt"), b"locked, edited").unwrap();
    mode(&root.path().join("locked.txt"), 0o000);
    mode(&dir, 0o000);
    if std::fs::read_dir(&dir).is_ok() {
        return; // running as root: permission bits do not apply
    }
    std::fs::write(root.path().join("new.txt"), b"new").unwrap();
    wait_for_paths(
        &owner,
        &space_id,
        &["dir/inner.txt", "locked.txt", "new.txt"],
    )
    .await;
    mode(&dir, 0o755);
}

/// Spec: specs/watcher-behavior.md § "Watcher Lifecycle" [WATCH-006]
#[tokio::test]
async fn removing_an_owned_v2_space_stops_its_watcher() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("a.txt"), b"a").unwrap();
    let space_id = rooted_v2_share(&owner, "v2-watch-stop", root.path()).await;
    let doc_id = space_id
        .parse::<kinhive_backend::domain::space::SpaceId>()
        .unwrap();
    assert!(owner.state.watchers.has_watcher(&doc_id).await);
    kinhive_backend::services::share_service::remove_share(&owner.state, &space_id, false)
        .await
        .unwrap();
    assert!(!owner.state.watchers.has_watcher(&doc_id).await);
    std::fs::write(root.path().join("b.txt"), b"b").unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(!owner.state.space_v2.knows(&space_id));
}

/// A refused removal keeps the mirror row, reports the path and is retried:
/// the leftover never becomes a local-only file blocking its own path.
///
/// Spec: specs/sync-reconciliation.md § "Manifest Log" [SYNC-025]
#[cfg(unix)]
#[tokio::test]
async fn a_refused_removal_is_reported_and_retried() {
    use std::os::unix::fs::PermissionsExt;
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-refused-removal").await.unwrap();
    sequence(
        &owner,
        &space_id,
        &[file("d/a.txt", b"a"), file("k.txt", b"k")],
    )
    .await
    .unwrap();
    let holder = TestNode::start().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    join_v2(&holder, &owner, &space_id, root.path())
        .await
        .unwrap();
    SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    let dir = root.path().join("d");
    let mode = |mode| {
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    mode(0o555);
    if std::fs::write(dir.join("probe"), b"").is_ok() {
        return; // running as root: permission bits do not apply
    }
    sequence(&owner, &space_id, &[file("k.txt", b"k")])
        .await
        .unwrap();
    let outcome = SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    assert!(
        outcome
            .failures
            .iter()
            .any(|failure| failure.starts_with("d/a.txt")),
        "the refused removal is reported: {:?}",
        outcome.failures
    );
    let conflicts = || async {
        holder
            .state
            .mirror_state
            .list_active_conflicts(&space_id)
            .await
            .unwrap()
            .len()
    };
    assert_eq!(conflicts().await, 1);

    mode(0o755);
    let outcome = SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    assert!(outcome.failures.is_empty(), "{:?}", outcome.failures);
    assert!(
        !dir.exists(),
        "the retry removes the file and its directory"
    );
    assert_eq!(conflicts().await, 0);

    sequence(
        &owner,
        &space_id,
        &[file("d/a.txt", b"again"), file("k.txt", b"k")],
    )
    .await
    .unwrap();
    SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    assert_eq!(std::fs::read(dir.join("a.txt")).unwrap(), b"again");
}

/// A v2 holder joined to `space_id` with an empty mirror root.
async fn v2_holder(owner: &TestNode, space_id: &str) -> (TestNode, tempfile::TempDir) {
    let holder = TestNode::start().await.unwrap();
    let root = tempfile::tempdir().unwrap();
    join_v2(&holder, owner, space_id, root.path())
        .await
        .unwrap();
    (holder, root)
}

async fn sync_cleanly(holder: &TestNode, space_id: &str) -> Vec<String> {
    let outcome = SpaceV2Service::sync_space(&holder.state, space_id)
        .await
        .unwrap();
    assert!(outcome.failures.is_empty(), "{:?}", outcome.failures);
    outcome.materialized
}

/// `.kinhive-select` narrows what a v2 holder fetches, and changing it
/// re-plans the held head without waiting for a new one.
///
/// Spec: specs/sync-reconciliation.md § "Manifest Log" [SYNC-022]
#[tokio::test]
async fn the_selection_narrows_what_a_v2_holder_fetches() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-select").await.unwrap();
    sequence(
        &owner,
        &space_id,
        &[file("photos/a.jpg", b"a"), file("skip.bin", b"skip me")],
    )
    .await
    .unwrap();
    let skipped = Hash::from(entries(&owner, &space_id)["skip.bin"].live_refs()[0].hash);
    let (holder, root) = v2_holder(&owner, &space_id).await;
    let select = root.path().join(".kinhive-select");
    std::fs::write(&select, "+ photos/\n").unwrap();

    assert_eq!(sync_cleanly(&holder, &space_id).await, ["photos/a.jpg"]);
    assert!(!root.path().join("skip.bin").exists());
    assert!(
        !holder.state.blobs.blobs().has(skipped).await.unwrap(),
        "an unselected path is never fetched"
    );
    let mirror = &holder.state.mirror_state;
    let row = mirror
        .get_entry(&space_id, "skip.bin")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.path_kind, PathKind::Available);

    std::fs::write(&select, "+ skip.bin\n").unwrap();
    assert_eq!(sync_cleanly(&holder, &space_id).await, ["skip.bin"]);
    assert_eq!(
        std::fs::read(root.path().join("skip.bin")).unwrap(),
        b"skip me"
    );
    assert!(
        root.path().join("photos/a.jpg").exists(),
        "a newly excluded path keeps its file"
    );
    assert!(sync_cleanly(&holder, &space_id).await.is_empty());
}

/// On a case-insensitive root a colliding name takes an alias, and later
/// updates and removals follow the name map instead of the plain name.
///
/// Spec: specs/sync-reconciliation.md § "Manifest Log" [SYNC-022]
#[tokio::test]
async fn v2_paths_go_through_the_name_policy_and_the_name_map() {
    use kinhive_backend::sync::{FsCapabilities, LocalNamePolicy, NameTarget};
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-names").await.unwrap();
    sequence(
        &owner,
        &space_id,
        &[file("d/A.txt", b"upper"), file("d/a.txt", b"lower")],
    )
    .await
    .unwrap();
    let (holder, root) = v2_holder(&owner, &space_id).await;
    holder.state.mirror_state.set_local_name_policy(
        &space_id,
        LocalNamePolicy::for_target(
            NameTarget::Posix,
            FsCapabilities {
                case_insensitive: true,
                normalization_insensitive: false,
            },
        ),
    );
    sync_cleanly(&holder, &space_id).await;
    let plain = root.path().join("d/A.txt");
    let alias = root.path().join("d/a\u{F000} (case conflict 1).txt");
    assert_eq!(std::fs::read(&plain).unwrap(), b"upper");
    assert_eq!(std::fs::read(&alias).unwrap(), b"lower");
    assert!(!root.path().join("d/a.txt").exists());

    sequence(
        &owner,
        &space_id,
        &[file("d/A.txt", b"upper"), file("d/a.txt", b"lower 2")],
    )
    .await
    .unwrap();
    sync_cleanly(&holder, &space_id).await;
    assert_eq!(std::fs::read(&alias).unwrap(), b"lower 2");

    sequence(&owner, &space_id, &[file("d/A.txt", b"upper")])
        .await
        .unwrap();
    sync_cleanly(&holder, &space_id).await;
    assert!(!alias.exists(), "the removal follows the name map");
    assert_eq!(std::fs::read(&plain).unwrap(), b"upper");
}

/// A freed path stays freed across heads and comes back on restore, from the
/// owner's current version.
///
/// Spec: specs/sync-reconciliation.md § "Freeing a Mirrored Path" [SYNC-018]
#[tokio::test]
async fn a_freed_v2_path_stays_freed_until_restored() {
    use kinhive_backend::services::mirror_free::{free_path, restore_path};
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-freed").await.unwrap();
    sequence(&owner, &space_id, &[file("a.txt", b"one")])
        .await
        .unwrap();
    let (holder, root) = v2_holder(&owner, &space_id).await;
    sync_cleanly(&holder, &space_id).await;
    let target = root.path().join("a.txt");

    free_path(&holder.state, &space_id, "a.txt").await.unwrap();
    assert!(!target.exists());
    sequence(&owner, &space_id, &[file("a.txt", b"two!")])
        .await
        .unwrap();
    sync_cleanly(&holder, &space_id).await;
    assert!(!target.exists(), "a new head does not undo the free");

    let restored = restore_path(&holder.state, &space_id, "a.txt")
        .await
        .unwrap();
    assert_eq!(restored.restored_bytes, 4);
    assert_eq!(std::fs::read(&target).unwrap(), b"two!");
    let row = holder
        .state
        .mirror_state
        .get_entry(&space_id, "a.txt")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.path_kind, PathKind::Mirrored);
}

/// A mirrored file the user replaced with a symlink is no longer the mirror's:
/// its removal settles and leaves the replacement alone.
///
/// Spec: specs/sync-reconciliation.md § "Manifest Log" [SYNC-025]
#[cfg(unix)]
#[tokio::test]
async fn removing_a_path_the_user_replaced_leaves_the_replacement() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-replaced").await.unwrap();
    sequence(
        &owner,
        &space_id,
        &[file("a.txt", b"a"), file("k.txt", b"k")],
    )
    .await
    .unwrap();
    let (holder, root) = v2_holder(&owner, &space_id).await;
    sync_cleanly(&holder, &space_id).await;
    let link = root.path().join("a.txt");
    std::fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink("k.txt", &link).unwrap();

    sequence(&owner, &space_id, &[file("k.txt", b"k")])
        .await
        .unwrap();
    sync_cleanly(&holder, &space_id).await;
    assert!(link.symlink_metadata().unwrap().is_symlink());
    let mirror = &holder.state.mirror_state;
    assert!(
        mirror
            .get_entry(&space_id, "a.txt")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        mirror
            .list_active_conflicts(&space_id)
            .await
            .unwrap()
            .is_empty()
    );
}

fn files_in(root: &std::path::Path) -> usize {
    std::fs::read_dir(root).unwrap().count()
}

/// A pass cut off at any point owns every file it wrote: neither the next pass
/// nor a restarted node mistakes one for a local-only file.
///
/// Spec: specs/sync-reconciliation.md § "Manifest Log" [SYNC-026]
#[tokio::test(flavor = "multi_thread")]
async fn an_interrupted_pass_leaves_no_file_behind_as_local_only() {
    const FILES: usize = 300;
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-interrupted").await.unwrap();
    let snapshot: Vec<_> = (0..FILES)
        .map(|n| file(&format!("f{n:04}.txt"), format!("content {n}").as_bytes()))
        .collect();
    sequence(&owner, &space_id, &snapshot).await.unwrap();
    let (holder, root) = v2_holder(&owner, &space_id).await;
    // Cut off a pass right after each of many new files appeared: that is
    // where a file can be on disk without its row.
    let mut cuts = 0;
    while files_in(root.path()) < FILES / 2 {
        let state = holder.state.clone();
        let id = space_id.clone();
        let before = files_in(root.path());
        let pass = tokio::spawn(async move { SpaceV2Service::sync_space(&state, &id).await });
        while files_in(root.path()) == before && !pass.is_finished() {
            tokio::task::yield_now().await;
        }
        pass.abort();
        let _ = pass.await;
        cuts += 1;
    }
    assert!(cuts > 5, "the pass was cut off repeatedly: {cuts}");
    let data = holder.close_returning_dir().await;
    let holder = TestNode::start_in(data).await.unwrap();
    sync_cleanly(&holder, &space_id).await;
    assert_eq!(files_in(root.path()), FILES);
    let mirror = &holder.state.mirror_state;
    let conflicts = mirror.list_active_conflicts(&space_id).await.unwrap();
    assert!(conflicts.is_empty(), "{conflicts:?}");
    let rows = mirror.list_mirrored_entries_sorted(&space_id).await;
    let rows = rows.unwrap();
    assert_eq!(rows.len(), FILES);
    assert!(rows.iter().all(|row| row.content_hash.is_some()));
}

/// Restoring a path never replaces a file the user put there, whether the path
/// was freed or excluded by the selection.
///
/// Spec: specs/sync-reconciliation.md § "Freeing a Mirrored Path" [SYNC-024]
#[tokio::test]
async fn restoring_a_v2_path_refuses_to_overwrite_a_local_file() {
    use kinhive_backend::services::mirror_free::{free_path, restore_path};
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-restore-blocked").await.unwrap();
    sequence(
        &owner,
        &space_id,
        &[file("a.txt", b"owner a"), file("b.txt", b"owner b")],
    )
    .await
    .unwrap();
    let (holder, root) = v2_holder(&owner, &space_id).await;
    std::fs::write(root.path().join(".kinhive-select"), "+ a.txt\n").unwrap();
    sync_cleanly(&holder, &space_id).await;
    free_path(&holder.state, &space_id, "a.txt").await.unwrap();

    for (path, kind) in [("a.txt", PathKind::Freed), ("b.txt", PathKind::Available)] {
        let local = root.path().join(path);
        std::fs::write(&local, b"mine").unwrap();
        let err = restore_path(&holder.state, &space_id, path)
            .await
            .expect_err("the local file is in the way");
        assert!(format!("{err:?}").contains("Local-only file"), "{err:?}");
        assert_eq!(std::fs::read(&local).unwrap(), b"mine");
        let row = holder
            .state
            .mirror_state
            .get_entry(&space_id, path)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.path_kind, kind, "a refused restore changes nothing");
        std::fs::remove_file(&local).unwrap();
        restore_path(&holder.state, &space_id, path).await.unwrap();
        assert!(std::fs::read(&local).unwrap().starts_with(b"owner"));
    }
}

/// A local file at an excluded path is no conflict; once the path is selected
/// it blocks the shared file before any content is fetched.
///
/// Spec: specs/sync-reconciliation.md § "Manifest Log" [SYNC-022]
#[tokio::test]
async fn a_blocked_v2_path_is_refused_before_its_content_is_fetched() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-blocked-early").await.unwrap();
    sequence(&owner, &space_id, &[file("a.txt", b"owner")])
        .await
        .unwrap();
    let content = Hash::from(entries(&owner, &space_id)["a.txt"].live_refs()[0].hash);
    let (holder, root) = v2_holder(&owner, &space_id).await;
    let select = root.path().join(".kinhive-select");
    std::fs::write(&select, "- a.txt\n").unwrap();
    std::fs::write(root.path().join("a.txt"), b"mine").unwrap();
    sync_cleanly(&holder, &space_id).await;

    std::fs::write(&select, "+ a.txt\n").unwrap();
    let outcome = SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    assert_eq!(outcome.failures.len(), 1, "{:?}", outcome.failures);
    assert_eq!(std::fs::read(root.path().join("a.txt")).unwrap(), b"mine");
    assert!(!holder.state.blobs.blobs().has(content).await.unwrap());
}

/// Purging a joined Space removes the files it stored under an alias.
///
/// Spec: specs/sync-reconciliation.md § "Peer Path Safety" [DOC-KEY-010]
#[tokio::test]
async fn purging_a_v2_space_follows_the_name_map() {
    use kinhive_backend::sync::{FsCapabilities, LocalNamePolicy, NameTarget};
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-purge-alias").await.unwrap();
    sequence(&owner, &space_id, &[file("d/a.txt", b"shared")])
        .await
        .unwrap();
    let (holder, root) = v2_holder(&owner, &space_id).await;
    let mine = root.path().join("d/A.txt");
    std::fs::create_dir(root.path().join("d")).unwrap();
    std::fs::write(&mine, b"mine").unwrap();
    holder.state.mirror_state.set_local_name_policy(
        &space_id,
        LocalNamePolicy::for_target(
            NameTarget::Posix,
            FsCapabilities {
                case_insensitive: true,
                normalization_insensitive: false,
            },
        ),
    );
    sync_cleanly(&holder, &space_id).await;
    assert_eq!(files_in(&root.path().join("d")), 2);

    kinhive_backend::services::share_service::remove_share(&holder.state, &space_id, true)
        .await
        .unwrap();
    assert_eq!(files_in(&root.path().join("d")), 1, "the alias is gone");
    assert_eq!(std::fs::read(&mine).unwrap(), b"mine");
}

/// After a restart without the owner the node cannot tell what is shared, and
/// a restore says so instead of blaming the owner.
///
/// Spec: specs/sync-reconciliation.md § "Freeing a Mirrored Path" [SYNC-024]
#[tokio::test]
async fn restoring_before_the_first_sync_asks_to_try_again() {
    use kinhive_backend::services::mirror_free::{free_path, restore_path};
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-restore-offline").await.unwrap();
    sequence(&owner, &space_id, &[file("a.txt", b"a")])
        .await
        .unwrap();
    let (holder, _root) = v2_holder(&owner, &space_id).await;
    sync_cleanly(&holder, &space_id).await;
    free_path(&holder.state, &space_id, "a.txt").await.unwrap();
    let data = holder.close_returning_dir().await;
    let _owner = owner.close_returning_dir().await;

    let holder = TestNode::start_in(data).await.unwrap();
    let err = restore_path(&holder.state, &space_id, "a.txt")
        .await
        .expect_err("no snapshot is loaded");
    assert!(format!("{err:?}").contains("try again"), "{err:?}");
}

/// Freeing a path while a pass is about to update it wins over that pass.
///
/// Spec: specs/sync-reconciliation.md § "Freeing a Mirrored Path" [SYNC-024]
#[tokio::test(flavor = "multi_thread")]
async fn a_path_freed_during_a_pass_stays_freed() {
    const FILES: usize = 200;
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-free-race").await.unwrap();
    let snapshot = |version: &str| -> Vec<_> {
        (0..FILES)
            .map(|n| file(&format!("f{n:04}.txt"), format!("{version} {n}").as_bytes()))
            .collect()
    };
    sequence(&owner, &space_id, &snapshot("one")).await.unwrap();
    let (holder, root) = v2_holder(&owner, &space_id).await;
    sync_cleanly(&holder, &space_id).await;
    sequence(&owner, &space_id, &snapshot("two")).await.unwrap();

    let state = holder.state.clone();
    let id = space_id.clone();
    let pass = tokio::spawn(async move { SpaceV2Service::sync_space(&state, &id).await });
    let first = root.path().join("f0000.txt");
    wait_until(
        Duration::from_secs(30),
        Duration::from_millis(1),
        || async { Ok(std::fs::read(&first)?.starts_with(b"two")) },
    )
    .await
    .unwrap();
    let last = format!("f{:04}.txt", FILES - 1);
    assert!(
        std::fs::read(root.path().join(&last))
            .unwrap()
            .starts_with(b"one"),
        "the pass has not reached the freed path yet"
    );
    kinhive_backend::services::mirror_free::free_path(&holder.state, &space_id, &last)
        .await
        .unwrap();
    pass.await.unwrap().unwrap();
    assert!(!root.path().join(&last).exists());
}
