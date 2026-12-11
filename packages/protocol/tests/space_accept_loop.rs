//! Loopback tests for the `/kinhive/space/0` accept loop and authorization
//! funnel.
//!
//! Each test binds real `iroh` endpoints on the local host and joins them
//! through a test-only `Router`; nothing here mounts a production router.
//!
//! Spec: specs/authorization.md § "Space Control Plane"

mod support;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use iroh::SecretKey;
use kinhive_protocol::{Proof, SpaceErrorCode, SpaceId, WindowRights, verify_receipt};
use support::{
    Owner, TestDispatch, TestRequest, close_code, config, encode_frame, length_prefix, receipt,
    reset_code, send_frame, send_partial, start,
};

const NOW: u64 = 1_800_000_000;

async fn wait_for(counter: &AtomicUsize, target: usize, limit: Duration) {
    let deadline = Instant::now() + limit;
    while counter.load(Ordering::SeqCst) < target {
        assert!(
            Instant::now() < deadline,
            "the handler did not start in time"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn refused_proof_reaches_no_handler_and_sends_no_payload() {
    let harness = start(
        config(4, Duration::from_secs(10), 8, 8),
        TestDispatch::new(NOW),
    )
    .await;
    let started = harness.dispatch.started();
    let (client, connection) = harness.connect().await;

    let owner = Owner::new();
    let proof = owner.window(client.id(), WindowRights::fetch(), NOW);
    let frame = encode_frame(&TestRequest::Unimplemented { proof });
    let (_send, mut recv) = send_frame(&connection, &frame).await;

    assert_eq!(
        reset_code(&mut recv).await,
        SpaceErrorCode::OperationNotImplemented.code()
    );
    assert_eq!(started.load(Ordering::SeqCst), 0);
    harness.shutdown().await;
}

#[tokio::test]
async fn admitted_request_reaches_its_handler() {
    let harness = start(
        config(4, Duration::from_secs(10), 8, 8),
        TestDispatch::new(NOW),
    )
    .await;
    let started = harness.dispatch.started();
    let (client, connection) = harness.connect().await;

    let owner = Owner::new();
    let proof = owner.window(client.id(), WindowRights::fetch_read(), NOW);
    let frame = encode_frame(&TestRequest::Fetch { proof, note: 7 });
    let (_send, mut recv) = send_frame(&connection, &frame).await;

    let mut buf = [0u8; 1];
    let read = tokio::time::timeout(Duration::from_secs(5), recv.read(&mut buf))
        .await
        .expect("the handler must answer")
        .expect("a response byte");
    assert_eq!(read, Some(1));
    assert_eq!(buf, [0x42]);
    wait_for(&started, 1, Duration::from_secs(5)).await;
    harness.shutdown().await;
}

#[tokio::test]
async fn unimplemented_operation_is_refused_even_with_a_valid_window() {
    let harness = start(
        config(4, Duration::from_secs(10), 8, 8),
        TestDispatch::new(NOW),
    )
    .await;
    let started = harness.dispatch.started();
    let (client, connection) = harness.connect().await;

    let owner = Owner::new();
    let proof = owner.window(client.id(), WindowRights::fetch_read_write(), NOW);
    let frame = encode_frame(&TestRequest::Unimplemented { proof });
    let (_send, mut recv) = send_frame(&connection, &frame).await;

    assert_eq!(
        reset_code(&mut recv).await,
        SpaceErrorCode::OperationNotImplemented.code()
    );
    assert_eq!(started.load(Ordering::SeqCst), 0);
    harness.shutdown().await;
}

#[tokio::test]
async fn frozen_receipt_is_refused_at_dispatch_in_rung_3a() {
    let harness = start(
        config(4, Duration::from_secs(10), 8, 8),
        TestDispatch::new(NOW),
    )
    .await;
    let started = harness.dispatch.started();
    let (client, connection) = harness.connect().await;

    let space_key = SecretKey::generate();
    let receipt = receipt(&space_key, client.id(), NOW);
    let space = SpaceId::from_bytes(*space_key.public().as_bytes());
    assert!(
        verify_receipt(&receipt, space, &[9u8; 32]).is_ok(),
        "the receipt itself verifies"
    );

    let frame = encode_frame(&TestRequest::Fetch {
        proof: Proof::Frozen(receipt),
        note: 0,
    });
    let (_send, mut recv) = send_frame(&connection, &frame).await;

    assert_eq!(
        reset_code(&mut recv).await,
        SpaceErrorCode::ProofRefused.code()
    );
    assert_eq!(started.load(Ordering::SeqCst), 0);
    harness.shutdown().await;
}

#[tokio::test]
async fn oversize_and_malformed_frames_close_the_connection_at_the_strike_limit() {
    let harness = start(
        config(1, Duration::from_secs(30), 2, 8),
        TestDispatch::new(NOW),
    )
    .await;

    let (_client, connection) = harness.connect().await;
    for _ in 0..2 {
        let frame = length_prefix(kinhive_protocol::MAX_FRAME_SIZE + 1);
        let keep = send_frame(&connection, &frame).await;
        drop(keep);
    }
    assert_eq!(
        close_code(&connection).await,
        SpaceErrorCode::StrikeBudgetExhausted.code(),
        "two oversize frames exhaust a budget of two strikes"
    );

    let (_client, connection) = harness.connect().await;
    for _ in 0..2 {
        let mut frame = length_prefix(64);
        frame.extend_from_slice(&[0u8; 3]);
        let keep = send_frame(&connection, &frame).await;
        drop(keep);
    }
    assert_eq!(
        close_code(&connection).await,
        SpaceErrorCode::StrikeBudgetExhausted.code(),
        "two truncated frames exhaust a budget of two strikes"
    );
    harness.shutdown().await;
}

#[tokio::test]
async fn decode_failures_are_tolerated_below_their_budget_and_close_above_it() {
    let harness = start(
        config(1, Duration::from_secs(30), 1, 3),
        TestDispatch::new(NOW),
    )
    .await;
    let started = harness.dispatch.started();
    let (client, connection) = harness.connect().await;

    let mut unknown_discriminant = length_prefix(1);
    unknown_discriminant.push(0x7f);

    for _ in 0..2 {
        let keep = send_frame(&connection, &unknown_discriminant).await;
        drop(keep);
    }

    let owner = Owner::new();
    let proof = owner.window(client.id(), WindowRights::fetch(), NOW);
    let frame = encode_frame(&TestRequest::Fetch { proof, note: 0 });
    let (_send, mut recv) = send_frame(&connection, &frame).await;
    let mut buf = [0u8; 1];
    let read = tokio::time::timeout(Duration::from_secs(5), recv.read(&mut buf))
        .await
        .expect("the connection survives below the decode budget")
        .expect("a response byte");
    assert_eq!(read, Some(1));
    wait_for(&started, 1, Duration::from_secs(5)).await;

    let keep = send_frame(&connection, &unknown_discriminant).await;
    drop(keep);
    assert_eq!(
        close_code(&connection).await,
        SpaceErrorCode::DecodeBudgetExhausted.code(),
        "the third decode failure exhausts a budget of three"
    );
    harness.shutdown().await;
}

#[tokio::test]
async fn quiet_connections_delay_a_valid_request_by_at_most_one_deadline() {
    let deadline = Duration::from_millis(400);
    let harness = start(config(1, deadline, 1, 8), TestDispatch::new(NOW)).await;
    let started = harness.dispatch.started();
    let owner = Owner::new();

    let (quiet_client, quiet) = harness.connect().await;
    let proof = owner.window(quiet_client.id(), WindowRights::fetch(), NOW);
    let quiet_stream = send_frame(
        &quiet,
        &encode_frame(&TestRequest::Subscribe { proof, note: 0 }),
    )
    .await;
    wait_for(&started, 1, Duration::from_secs(5)).await;

    tokio::time::sleep(deadline / 2).await;

    let (valid_client, valid) = harness.connect().await;
    let proof = owner.window(valid_client.id(), WindowRights::fetch(), NOW);
    let frame = encode_frame(&TestRequest::Fetch { proof, note: 0 });
    let sent = Instant::now();
    let (_send, mut recv) = send_frame(&valid, &frame).await;
    let mut buf = [0u8; 1];
    let read = tokio::time::timeout(deadline + Duration::from_secs(3), recv.read(&mut buf))
        .await
        .expect("a valid request is admitted within one deadline")
        .expect("a response byte");
    let elapsed = sent.elapsed();

    assert_eq!(read, Some(1));
    assert!(
        elapsed <= deadline + Duration::from_secs(2),
        "the request waited {elapsed:?}, longer than one deadline plus margin"
    );
    assert!(
        elapsed >= deadline / 4,
        "the request did not wait for the quiet connection's permit at all ({elapsed:?})"
    );

    drop(quiet_stream);
    drop(quiet);
    harness.shutdown().await;
}

#[tokio::test]
async fn read_deadline_applies_while_handlers_are_active() {
    let deadline = Duration::from_millis(400);
    let harness = start(config(1, deadline, 1, 8), TestDispatch::new(NOW)).await;
    let started = harness.dispatch.started();
    let owner = Owner::new();

    let (client, connection) = harness.connect().await;
    let proof = owner.window(client.id(), WindowRights::fetch(), NOW);
    let stream = send_frame(
        &connection,
        &encode_frame(&TestRequest::Subscribe { proof, note: 0 }),
    )
    .await;
    wait_for(&started, 1, Duration::from_secs(5)).await;

    let mut partial = length_prefix(64);
    partial.extend_from_slice(&[0u8; 2]);
    let partial_stream = send_partial(&connection, &partial).await;

    let code = tokio::time::timeout(deadline * 4, close_code(&connection))
        .await
        .expect("the deadline closes the connection while a handler is active");
    assert_eq!(code, SpaceErrorCode::StrikeBudgetExhausted.code());
    assert!(started.load(Ordering::SeqCst) >= 1);

    drop(partial_stream);
    drop(stream);
    harness.shutdown().await;
}

#[tokio::test]
async fn long_lived_handler_holds_no_permit() {
    let deadline = Duration::from_millis(400);
    let harness = start(config(1, deadline, 1, 8), TestDispatch::new(NOW)).await;
    let started = harness.dispatch.started();
    let owner = Owner::new();

    let (streaming_client, streaming) = harness.connect().await;
    let proof = owner.window(streaming_client.id(), WindowRights::fetch(), NOW);
    let stream = send_frame(
        &streaming,
        &encode_frame(&TestRequest::Subscribe { proof, note: 0 }),
    )
    .await;
    wait_for(&started, 1, Duration::from_secs(5)).await;

    let (client, connection) = harness.connect().await;
    let proof = owner.window(client.id(), WindowRights::fetch(), NOW);
    let frame = encode_frame(&TestRequest::Fetch { proof, note: 0 });
    let (_send, mut recv) = send_frame(&connection, &frame).await;
    let mut buf = [0u8; 1];
    let read = tokio::time::timeout(deadline + Duration::from_secs(3), recv.read(&mut buf))
        .await
        .expect("a running streaming handler must not hold the only frame permit")
        .expect("a response byte");
    assert_eq!(read, Some(1));
    wait_for(&started, 2, Duration::from_secs(5)).await;

    drop(stream);
    harness.shutdown().await;
}
