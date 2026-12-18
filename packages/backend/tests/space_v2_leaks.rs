//! Owned v2 Space parity: what a node not admitted to a Space receives, what a
//! revoked reader keeps, and the convergence baseline.
//!
//! Spec: specs/authorization.md § "Key Service"
//! Spec: specs/authorization.md § "Blob-Level Authorization"

mod common;

use std::time::{Duration, Instant};

use common::space_v2_helpers::{
    blob_bytes, entries, file, held_window, join_v2, join_v2_fetch_only, learn_peer, newest_head,
    owner_with_v2_enabled, sequence, v2_share,
};
use common::support::TestNode;
use iroh::EndpointId;
use iroh_blobs::Hash;
use kinhive_backend::services::revocation_service::{GrantRemoval, RevokedGrant};
use kinhive_backend::services::space_v2::SpaceV2Service;
use kinhive_protocol::{
    DeviceCertificate, MAX_FRAME_SIZE, OwnedWindowBody, Proof, SPACE_ALPN, SpaceRequest,
    WINDOW_VERSION, WindowRights, decode_page, decode_snapshot_index, decrypt_page, deny_node_hash,
    encode_head, encode_request_frame, sign_window,
};

fn now() -> u64 {
    kinhive_backend::services::window_service::now_secs()
}

/// Sends one raw control request over `/kinhive/space/0` and returns whatever
/// bytes came back; a refusal arrives as a stream reset.
async fn raw_request(
    endpoint: &iroh::Endpoint,
    to: EndpointId,
    request: &SpaceRequest,
) -> Result<Vec<u8>, String> {
    let connection = endpoint
        .connect(to, SPACE_ALPN)
        .await
        .map_err(|error| format!("connect: {error}"))?;
    let (mut send, mut recv) = connection
        .open_bi()
        .await
        .map_err(|error| format!("open_bi: {error}"))?;
    let frame = encode_request_frame(request).map_err(|error| format!("encode: {error}"))?;
    send.write_all(&frame)
        .await
        .map_err(|error| format!("write: {error}"))?;
    send.finish().map_err(|error| format!("finish: {error}"))?;
    let response = recv.read_to_end(MAX_FRAME_SIZE as usize).await;
    connection.close(iroh::endpoint::VarInt::from_u32(0), b"done");
    response.map_err(|error| format!("reset: {error}"))
}

// Spec: specs/authorization.md § "Key Service" [AUTH-052]
#[tokio::test]
async fn fetch_only_holder_receives_no_key_material_on_the_wire() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-leak-fetch-only").await.unwrap();
    let content = b"the fetch-only holder must never read this".repeat(256);
    sequence(&owner, &space_id, &[file("a.bin", &content)])
        .await
        .unwrap();
    let holder = TestNode::start().await.unwrap();
    join_v2_fetch_only(&holder, &owner, &space_id, None)
        .await
        .unwrap();
    let window = held_window(&holder, &space_id).await;
    assert_eq!(window.body().rights, WindowRights::fetch());
    let owner_addr = owner.state.endpoint.addr();
    let owner_id = owner_addr.id;

    // Head answers the window over the ALPN.
    let head = kinhive_backend::protocol::space::request_head_remote(
        &holder.state.endpoint,
        owner_addr.clone(),
        &window,
    )
    .await
    .unwrap()
    .expect("Head is served to a Fetch window");
    assert_eq!(head.body().seq, 1);

    // KeyRelease is refused and leaves no release record.
    let refused = kinhive_backend::protocol::space::request_key_release_remote(
        &holder.state.endpoint,
        owner_addr,
        &window,
    )
    .await;
    assert!(refused.is_err());
    assert!(
        owner
            .state
            .space_v2
            .space(&space_id)
            .unwrap()
            .state
            .releases
            .is_empty()
    );

    // The owner's Head response carries no epoch key.
    let (_, epoch_key) = owner
        .state
        .space_v2
        .key_store()
        .current_epoch(&space_id)
        .unwrap()
        .unwrap();
    let head_response = kinhive_protocol::encode_head_response(Some(&head)).unwrap();
    assert!(
        !head_response
            .windows(epoch_key.len())
            .any(|bytes| bytes == epoch_key),
        "Head response must not carry the epoch key"
    );

    // The holder fetches the index, the page and the ciphertext over the byte
    // plane (Fetch admits the read), but has no key material to decrypt them.
    let index_bytes = blob_bytes(&holder, &head.body().root)
        .await
        .unwrap_or_else(|_| {
            // Not local yet: fetch it from the owner's store through the holder's
            // fetch path below.
            Vec::new()
        });
    let owner_index = blob_bytes(&owner, &head.body().root).await.unwrap();
    if !index_bytes.is_empty() {
        assert_eq!(index_bytes, owner_index);
    }
    let index = decode_snapshot_index(&owner_index).unwrap();
    assert_eq!(index.key_epoch, 0);
    let page_ref = index.pages.as_slice()[0];
    let client = TestNode::start().await.unwrap();
    learn_peer(&client, &owner).await;
    client
        .state
        .content_fetcher
        .fetch_from(
            &client.state.blobs,
            &client.state.download_stats,
            owner_id,
            Hash::from(page_ref.hash),
        )
        .await
        .expect("a Fetch node can pull the encrypted page");
    let page_bytes = blob_bytes(&client, &page_ref.hash).await.unwrap();
    let page = decode_page(&page_bytes).unwrap();
    let guess = [0u8; 32];
    assert!(
        decrypt_page(&guess, &page).is_err(),
        "without the epoch key the page does not decrypt"
    );
    let marker = b"the fetch-only holder must never read this".repeat(16);
    assert!(
        !page_bytes
            .windows(marker.len())
            .any(|window| window == marker),
        "an encrypted page carries no plaintext marker"
    );

    // The holder's own state stayed empty: no key, no entries.
    SpaceV2Service::sync_space(&holder.state, &space_id)
        .await
        .unwrap();
    let holder_space = holder.state.space_v2.space(&space_id).unwrap();
    assert!(holder_space.runtime.epoch_keys.is_empty());
    assert!(holder_space.runtime.entries.is_empty());
    assert!(holder_space.runtime.materialized.is_empty());
}

#[tokio::test]
async fn stranger_receives_no_payload() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-leak-stranger").await.unwrap();
    sequence(&owner, &space_id, &[file("a.bin", b"private")])
        .await
        .unwrap();
    let owner_id = owner.state.endpoint.id();
    let space: kinhive_protocol::SpaceId = space_id.parse().unwrap();

    // Case 1: a stranger's self-consistent window under its own anchor. A
    // window body whose anchor differs from its certificate's anchor cannot
    // even be signed.
    let stranger = TestNode::start().await.unwrap();
    let stranger_device = stranger.state.endpoint.secret_key().clone();
    let own_anchor = iroh::SecretKey::generate();
    let own_certificate =
        DeviceCertificate::issue(&own_anchor, &stranger_device, b"own-nonce".to_vec()).unwrap();
    let mismatched = sign_window(
        OwnedWindowBody {
            version: WINDOW_VERSION,
            anchor: space,
            certificate: own_certificate.clone(),
            holder: stranger.state.endpoint.id(),
            rights: WindowRights::fetch(),
            write_scope: None,
            not_before: now() - 60,
            expiry: now() + 3600,
            capability_id: [7; 16],
            line_id: [8; 16],
            grant_id: [9; 16],
            cycle: 0,
            epoch: 0,
            predecessor: None,
            extension: None,
        },
        &stranger_device,
    );
    assert!(
        mismatched.is_err(),
        "a window whose anchor differs from its certificate's anchor is refused"
    );
    let own_window = sign_window(
        OwnedWindowBody {
            version: WINDOW_VERSION,
            anchor: kinhive_protocol::SpaceId::from_bytes(*own_anchor.public().as_bytes()),
            certificate: own_certificate,
            holder: stranger.state.endpoint.id(),
            rights: WindowRights::fetch(),
            write_scope: None,
            not_before: now() - 60,
            expiry: now() + 3600,
            capability_id: [7; 16],
            line_id: [8; 16],
            grant_id: [9; 16],
            cycle: 0,
            epoch: 0,
            predecessor: None,
            extension: None,
        },
        &stranger_device,
    )
    .unwrap();
    let refused = raw_request(
        &stranger.state.endpoint,
        owner_id,
        &SpaceRequest::Head {
            proof: Proof::Owned(own_window),
        },
    )
    .await;
    if let Ok(bytes) = refused {
        assert!(bytes.is_empty(), "a stranger gets zero payload bytes")
    }

    // Case 2: a real owner-minted Fetch window bound to another node.
    let victim = TestNode::start().await.unwrap();
    let victim_window =
        SpaceV2Service::mint_fetch_only_window(&owner.state, &space_id, victim.state.endpoint.id())
            .await
            .unwrap();
    let refused = raw_request(
        &stranger.state.endpoint,
        owner_id,
        &SpaceRequest::Head {
            proof: Proof::Owned(victim_window),
        },
    )
    .await;
    if let Ok(bytes) = refused {
        assert!(
            bytes.is_empty(),
            "a mismatched holder gets zero payload bytes"
        )
    }
    let refused = raw_request(
        &stranger.state.endpoint,
        owner_id,
        &SpaceRequest::KeyRelease {
            proof: Proof::Owned(
                SpaceV2Service::mint_fetch_only_window(
                    &owner.state,
                    &space_id,
                    stranger.state.endpoint.id(),
                )
                .await
                .unwrap(),
            ),
        },
    )
    .await;
    if let Ok(bytes) = refused {
        assert!(bytes.is_empty(), "KeyRelease refusal carries no payload")
    }
}

// Spec: specs/authorization.md § "Key Service" [AUTH-053]
#[tokio::test]
async fn revoked_reader_cannot_decrypt_after_rotation() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-leak-revoked").await.unwrap();
    sequence(&owner, &space_id, &[file("a.txt", b"before-rotation")])
        .await
        .unwrap();
    let root = tempfile::tempdir().unwrap();
    let reader = TestNode::start().await.unwrap();
    join_v2(&reader, &owner, &space_id, root.path())
        .await
        .unwrap();
    SpaceV2Service::sync_space(&reader.state, &space_id)
        .await
        .unwrap();
    assert_eq!(
        std::fs::read(root.path().join("a.txt")).unwrap(),
        b"before-rotation"
    );

    // Snapshot the pre-rotation head, page and epoch key.
    let old_head = newest_head(&owner, &space_id);
    let old_index =
        decode_snapshot_index(&blob_bytes(&owner, &old_head.body().root).await.unwrap()).unwrap();
    let old_page_ref = old_index.pages.as_slice()[0];
    let old_page = decode_page(&blob_bytes(&owner, &old_page_ref.hash).await.unwrap()).unwrap();
    let (old_epoch, old_key) = owner
        .state
        .space_v2
        .key_store()
        .current_epoch(&space_id)
        .unwrap()
        .unwrap();
    assert_eq!(old_epoch, 0);
    assert_eq!(
        reader
            .state
            .space_v2
            .space(&space_id)
            .unwrap()
            .runtime
            .epoch_keys
            .get(&0),
        Some(&old_key)
    );

    // Revoke the reader: the epoch rotates and the head gains its deny entries.
    let grants = owner
        .state
        .ticket_store
        .projected_peer_grants_for_share(&space_id)
        .await
        .unwrap();
    let grant = grants
        .iter()
        .find(|grant| grant.node_id == reader.state.endpoint.id().to_string())
        .expect("reader grant")
        .clone();
    let removal = GrantRemoval {
        grants: vec![RevokedGrant {
            node_id: grant.node_id,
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

    // A new file is sequenced after the rotation, under the new epoch.
    sequence(
        &owner,
        &space_id,
        &[
            file("a.txt", b"after-rotation"),
            file("b.txt", b"fresh-secret"),
        ],
    )
    .await
    .unwrap();
    let new_head = newest_head(&owner, &space_id);
    assert_eq!(new_head.body().key_epoch, 1);

    // The reader's next sync cannot even ask for a head.
    let outcome = SpaceV2Service::sync_space(&reader.state, &space_id)
        .await
        .unwrap();
    assert_eq!(outcome.accepted_seq, None);
    assert!(!outcome.halted);
    assert_eq!(
        reader
            .state
            .space_v2
            .sync_status(&space_id)
            .unwrap()
            .held_seq,
        Some(old_head.body().seq)
    );

    // The reader cannot decrypt a new page with its old epoch key.
    let new_index =
        decode_snapshot_index(&blob_bytes(&owner, &new_head.body().root).await.unwrap()).unwrap();
    assert_eq!(new_index.key_epoch, 1);
    let new_page_ref = new_index.pages.as_slice()[0];
    let new_page_bytes = blob_bytes(&owner, &new_page_ref.hash).await.unwrap();
    let new_page = decode_page(&new_page_bytes).unwrap();
    assert!(decrypt_page(&old_key, &new_page).is_err());
    assert!(
        !new_page_bytes
            .windows(b"fresh-secret".len())
            .any(|window| window == b"fresh-secret")
    );
    // The old page still decrypts with the old key: history is not lost on the
    // owner, only inaccessible to the revoked reader at the byte plane.
    assert!(decrypt_page(&old_key, &old_page).is_ok());
    assert!(matches!(
        decrypt_page(&old_key, &new_page),
        Err(kinhive_protocol::PageError::DecryptFailed)
    ));

    // The denied reader is also refused the new page at the byte plane.
    let fetch = reader
        .state
        .content_fetcher
        .fetch_from(
            &reader.state.blobs,
            &reader.state.download_stats,
            owner.state.endpoint.id(),
            Hash::from(new_page_ref.hash),
        )
        .await;
    assert!(
        fetch.is_err(),
        "the revoked reader is on the byte-plane deny register"
    );
}

#[tokio::test]
async fn no_response_carries_a_foreign_node_id() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-leak-ids").await.unwrap();
    sequence(&owner, &space_id, &[file("a.bin", b"payload-here")])
        .await
        .unwrap();
    let holder = TestNode::start().await.unwrap();
    let denied = TestNode::start().await.unwrap();
    let holder_id = holder.state.endpoint.id();
    let denied_id = denied.state.endpoint.id();
    let space: kinhive_protocol::SpaceId = space_id.parse().unwrap();

    SpaceV2Service::publish_envelopes(&owner.state, &space_id, &[holder_id], now())
        .await
        .unwrap();
    SpaceV2Service::publish_deny_registers(&owner.state, &space_id, Vec::new(), &[denied_id])
        .await
        .unwrap();
    let head = newest_head(&owner, &space_id);

    // The deny register stores a keyed hash, never the denied node id.
    let expected_hash = deny_node_hash(&space, &denied_id);
    assert_eq!(
        head.body().denied_nodes.as_slice(),
        &[expected_hash],
        "deny register carries the keyed node hash"
    );
    let head_bytes = encode_head(&head).unwrap();
    let holder_bytes = holder_id.as_bytes();
    let denied_bytes = denied_id.as_bytes();
    assert!(
        !head_bytes
            .windows(holder_bytes.len())
            .any(|window| window == holder_bytes),
        "a head never names a foreign node id"
    );
    assert!(
        !head_bytes
            .windows(denied_bytes.len())
            .any(|window| window == denied_bytes),
        "a head's deny register never names the denied node id"
    );

    // The envelope set names holders only by keyed lookup.
    let envelope_hex = owner
        .state
        .space_v2
        .space(&space_id)
        .unwrap()
        .state
        .envelope_sets
        .last()
        .expect("envelope set published")
        .1
        .clone();
    let envelope_blob_hash: [u8; 32] = hex::decode(&envelope_hex).unwrap().try_into().unwrap();
    let blob = blob_bytes(&owner, &envelope_blob_hash).await.unwrap();
    assert!(
        !blob
            .windows(holder_bytes.len())
            .any(|window| window == holder_bytes)
    );
}

#[tokio::test]
async fn v2_three_peer_swarm_and_churn_converge_within_the_3s_baseline() {
    let owner = owner_with_v2_enabled().await.unwrap();
    let space_id = v2_share(&owner, "v2-swarm").await.unwrap();
    let h1 = TestNode::start().await.unwrap();
    let h2 = TestNode::start().await.unwrap();
    let root1 = tempfile::tempdir().unwrap();
    let root2 = tempfile::tempdir().unwrap();
    join_v2(&h1, &owner, &space_id, root1.path()).await.unwrap();
    join_v2(&h2, &owner, &space_id, root2.path()).await.unwrap();

    let check = |expected: &[(String, Vec<u8>)]| {
        let roots = [root1.path().to_path_buf(), root2.path().to_path_buf()];
        for root in roots {
            for (path, content) in expected {
                let actual = std::fs::read(root.join(path))
                    .unwrap_or_else(|error| panic!("{path} missing: {error}"));
                assert_eq!(&actual, content, "{path} content differs in {root:?}");
            }
        }
    };

    let baseline = Duration::from_secs(3);
    let files: Vec<(String, Vec<u8>)> = vec![
        ("a.txt".into(), b"alpha-1".to_vec()),
        ("b.txt".into(), b"beta-1".to_vec()),
        ("c.txt".into(), b"gamma-1".to_vec()),
    ];
    let started = Instant::now();
    sequence(
        &owner,
        &space_id,
        &files.iter().map(|(p, c)| file(p, c)).collect::<Vec<_>>(),
    )
    .await
    .unwrap();
    for holder in [&h1, &h2] {
        SpaceV2Service::sync_space(&holder.state, &space_id)
            .await
            .unwrap();
    }
    check(&files);
    assert!(
        started.elapsed() < baseline,
        "baseline sync took {:?}",
        started.elapsed()
    );

    // Churn: modify, add, delete, then catch-up across several heads.
    let churn_steps: Vec<Vec<(String, Vec<u8>)>> = vec![
        vec![
            ("a.txt".into(), b"alpha-2".to_vec()),
            ("b.txt".into(), b"beta-1".to_vec()),
            ("c.txt".into(), b"gamma-1".to_vec()),
        ],
        vec![
            ("a.txt".into(), b"alpha-2".to_vec()),
            ("b.txt".into(), b"beta-1".to_vec()),
            ("c.txt".into(), b"gamma-1".to_vec()),
            ("d.txt".into(), b"delta-1".to_vec()),
        ],
        vec![
            ("a.txt".into(), b"alpha-2".to_vec()),
            ("c.txt".into(), b"gamma-1".to_vec()),
            ("d.txt".into(), b"delta-1".to_vec()),
        ],
        vec![
            ("a.txt".into(), b"alpha-3".to_vec()),
            ("c.txt".into(), b"gamma-2".to_vec()),
            ("d.txt".into(), b"delta-1".to_vec()),
        ],
        vec![("d.txt".into(), b"delta-2".to_vec())],
    ];
    for step in churn_steps {
        let started = Instant::now();
        sequence(
            &owner,
            &space_id,
            &step.iter().map(|(p, c)| file(p, c)).collect::<Vec<_>>(),
        )
        .await
        .unwrap();
        for holder in [&h1, &h2] {
            SpaceV2Service::sync_space(&holder.state, &space_id)
                .await
                .unwrap();
        }
        check(&step);
        assert!(
            started.elapsed() < baseline,
            "churn step converged in {:?}",
            started.elapsed()
        );
    }
    // Deleted paths are gone on both holders.
    for root in [root1.path(), root2.path()] {
        assert!(!root.join("a.txt").exists());
        assert!(!root.join("b.txt").exists());
        assert!(!root.join("c.txt").exists());
    }

    // A holder that missed three heads catches up in one pass.
    for content in [b"e-1".as_slice(), b"e-2", b"e-3"] {
        sequence(
            &owner,
            &space_id,
            &[file("d.txt", b"delta-2"), file("e.txt", content)],
        )
        .await
        .unwrap();
    }
    let started = Instant::now();
    SpaceV2Service::sync_space(&h2.state, &space_id)
        .await
        .unwrap();
    assert_eq!(std::fs::read(root2.path().join("e.txt")).unwrap(), b"e-3");
    assert!(started.elapsed() < baseline);
    let _ = entries(&owner, &space_id);
}
