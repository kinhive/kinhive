//! Integration tests for `/kinhive/space/0` session framing (`SpaceProtocol`),
//! capability-before-payload enforcement, `FRAME-1` unknown-discriminant
//! tolerance, strike/decode budgets, and cross-connection frame semaphore capping.
//!
//! Uses a test-local `#[rpc_requests]` enum so positional discriminant `0` on
//! `/kinhive/space/0` remains uncommitted while Story #374 Open Question 1 is
//! open.
//!
//! Spec: specs/authorization.md § "Space Protocol Capability Gate" [AUTH-044]

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use iroh::endpoint::VarInt;
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr};
use irpc::channel::{mpsc, oneshot};
use irpc::{Client, WithChannels, rpc_requests};
use kinhive_protocol::{
    BoundedBytes, CAPABILITY_WIRE_V0, Capability, CapabilityError, CapabilityVerifier,
    ERR_DECODE_LIMIT, ERR_STRIKE_LIMIT, ERR_UNAUTHORIZED, SPACE_ALPN, SpaceCapability, SpaceId,
    SpaceProtocol, SpaceProtocolConfig, SpaceRequestDispatcher, StrikeBudget, Verified,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SubscribeHeadsReq {
    capability: Capability,
    start_seq: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct FetchPageReq {
    capability: Capability,
    page_index: u32,
    hint: BoundedBytes<256>,
}

#[rpc_requests(message = TestSpaceMessage)]
#[derive(Debug, Serialize, Deserialize)]
enum TestSpaceProtocol {
    #[rpc(tx = mpsc::Sender<u64>)]
    SubscribeHeads(SubscribeHeadsReq),
    #[rpc(tx = oneshot::Sender<BoundedBytes<1024>>)]
    FetchPage(FetchPageReq),
}

/// Newer wire protocol appending a third variant (`tag = 2`) to exercise
/// `FRAME-1` unknown-discriminant tolerance on a `v1.0` server.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct CatalogQueryReq {
    capability: Capability,
}

#[rpc_requests(message = FutureSpaceMessage)]
#[derive(Debug, Serialize, Deserialize)]
enum FutureSpaceProtocol {
    #[rpc(tx = mpsc::Sender<u64>)]
    SubscribeHeads(SubscribeHeadsReq),
    #[rpc(tx = oneshot::Sender<BoundedBytes<1024>>)]
    FetchPage(FetchPageReq),
    #[rpc(tx = oneshot::Sender<u32>)]
    CatalogQuery(CatalogQueryReq),
}

#[derive(Default)]
struct InMemoryVerifier {
    grants: RwLock<HashMap<(SpaceId, [u8; 32]), SpaceCapability>>,
}

impl InMemoryVerifier {
    fn grant(&self, space: SpaceId, peer: iroh::PublicKey, kind: SpaceCapability) {
        self.grants
            .write()
            .expect("grants lock")
            .insert((space, *peer.as_bytes()), kind);
    }
}

impl CapabilityVerifier for InMemoryVerifier {
    async fn verify(
        &self,
        cap: &Capability,
        peer: &iroh::PublicKey,
    ) -> Result<Verified, CapabilityError> {
        if cap.version != CAPABILITY_WIRE_V0 {
            return Err(CapabilityError::UnsupportedVersion(cap.version));
        }
        if &cap.holder != peer.as_bytes() {
            return Err(CapabilityError::WrongPeer);
        }
        let grants = self.grants.read().expect("grants lock");
        let Some(&granted) = grants.get(&(cap.space, cap.holder)) else {
            return Err(CapabilityError::Revoked);
        };
        let allowed = matches!(
            (granted, cap.kind),
            (SpaceCapability::Write, _) | (SpaceCapability::Read, SpaceCapability::Read)
        );
        if !allowed {
            return Err(CapabilityError::InsufficientCapability {
                required: cap.kind,
                actual: granted,
            });
        }
        Ok(Verified::from_verified(cap, *peer))
    }
}

struct TestDispatcher {
    expected_space: SpaceId,
    verifier: Arc<InMemoryVerifier>,
    dispatched_count: Arc<AtomicUsize>,
}

impl SpaceRequestDispatcher<TestSpaceProtocol> for TestDispatcher {
    type Auth = Verified;

    async fn authorize(
        &self,
        request: &TestSpaceProtocol,
        peer: &iroh::PublicKey,
    ) -> Result<Self::Auth, CapabilityError> {
        let cap = match request {
            TestSpaceProtocol::SubscribeHeads(req) => &req.capability,
            TestSpaceProtocol::FetchPage(req) => &req.capability,
        };
        self.verifier
            .verify_for_space(cap, peer, &self.expected_space, SpaceCapability::Read)
            .await
    }

    async fn dispatch(&self, _auth: Self::Auth, _peer: iroh::PublicKey, message: TestSpaceMessage) {
        self.dispatched_count.fetch_add(1, Ordering::SeqCst);
        match message {
            TestSpaceMessage::SubscribeHeads(WithChannels { inner, tx, .. }) => {
                for offset in 0..3u64 {
                    if tx.send(inner.start_seq + offset).await.is_err() {
                        break;
                    }
                }
            }
            TestSpaceMessage::FetchPage(WithChannels { inner, tx, .. }) => {
                let payload = format!("page:{}", inner.page_index).into_bytes();
                let bounded = BoundedBytes::try_from_vec(payload).expect("small test payload");
                let _ = tx.send(bounded).await;
            }
        }
    }
}

fn loopback_addr(endpoint: &Endpoint) -> EndpointAddr {
    let mut addr = EndpointAddr::new(endpoint.id());
    for socket in endpoint.bound_sockets() {
        let ip = match socket.ip() {
            std::net::IpAddr::V4(ip) if ip.is_unspecified() => {
                std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)
            }
            std::net::IpAddr::V6(ip) if ip.is_unspecified() => {
                std::net::IpAddr::V6(std::net::Ipv6Addr::LOCALHOST)
            }
            ip => ip,
        };
        addr = addr.with_ip_addr(std::net::SocketAddr::new(ip, socket.port()));
    }
    addr
}

async fn bind_minimal_endpoint() -> Endpoint {
    Endpoint::builder(iroh::endpoint::presets::Minimal)
        .bind()
        .await
        .expect("bind minimal endpoint")
}

fn write_postcard_varint(mut value: u64, out: &mut Vec<u8>) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if value == 0 {
            break;
        }
    }
}

/// Spec: specs/authorization.md § "Space Protocol Capability Gate" [AUTH-044]
#[tokio::test]
async fn streaming_and_rpc_multiplex_after_capability_check() {
    let space = SpaceId::from_bytes([0x5a; 32]);
    let verifier = Arc::new(InMemoryVerifier::default());
    let dispatched = Arc::new(AtomicUsize::new(0));

    let server_ep = bind_minimal_endpoint().await;
    let addr = loopback_addr(&server_ep);
    let protocol = SpaceProtocol::new(TestDispatcher {
        expected_space: space,
        verifier: Arc::clone(&verifier),
        dispatched_count: Arc::clone(&dispatched),
    });
    let router = Router::builder(server_ep)
        .accept(SPACE_ALPN, protocol)
        .spawn();

    let client_ep = bind_minimal_endpoint().await;
    verifier.grant(space, client_ep.id(), SpaceCapability::Read);

    let conn = client_ep
        .connect(addr, SPACE_ALPN)
        .await
        .expect("connect /kinhive/space/0");
    let client: Client<TestSpaceProtocol> = Client::boxed(conn.clone());

    let cap = Capability::new(
        space,
        *client_ep.id().as_bytes(),
        SpaceCapability::Read,
        [0x01; 32],
        None,
        BoundedBytes::empty(),
    );

    let mut heads_rx = client
        .server_streaming(
            SubscribeHeadsReq {
                capability: cap.clone(),
                start_seq: 10,
            },
            8,
        )
        .await
        .expect("open server_streaming head subscription");

    let page = client
        .rpc(FetchPageReq {
            capability: cap,
            page_index: 7,
            hint: BoundedBytes::empty(),
        })
        .await
        .expect("rpc FetchPage over same connection");
    assert_eq!(page.as_slice(), b"page:7");

    let mut heads = Vec::new();
    while let Some(seq) = heads_rx.recv().await.expect("receive head") {
        heads.push(seq);
    }
    assert_eq!(heads, vec![10, 11, 12]);
    assert_eq!(dispatched.load(Ordering::SeqCst), 2);

    conn.close(VarInt::from_u32(0), b"done");
    router.shutdown().await.expect("shutdown router");
}

/// Spec: specs/authorization.md § "Space Protocol Capability Gate" [AUTH-044]
#[tokio::test]
async fn rejected_capability_sends_zero_payload_and_trips_strike_budget() {
    let space = SpaceId::from_bytes([0x6b; 32]);
    let verifier = Arc::new(InMemoryVerifier::default());
    let dispatched = Arc::new(AtomicUsize::new(0));

    let server_ep = bind_minimal_endpoint().await;
    let addr = loopback_addr(&server_ep);
    let config = SpaceProtocolConfig::default().with_strike_budget(StrikeBudget::new(3, 16));
    let protocol = SpaceProtocol::with_config(
        TestDispatcher {
            expected_space: space,
            verifier: Arc::clone(&verifier),
            dispatched_count: Arc::clone(&dispatched),
        },
        config,
    );
    let router = Router::builder(server_ep)
        .accept(SPACE_ALPN, protocol)
        .spawn();

    let intruder_ep = bind_minimal_endpoint().await;
    let conn = intruder_ep
        .connect(addr, SPACE_ALPN)
        .await
        .expect("connect /kinhive/space/0");
    let client: Client<TestSpaceProtocol> = Client::boxed(conn.clone());

    let ungranted_cap = Capability::new(
        space,
        *intruder_ep.id().as_bytes(),
        SpaceCapability::Read,
        [0x99; 32],
        None,
        BoundedBytes::empty(),
    );

    // Strikes 1 and 2 reset the stream with ERR_UNAUTHORIZED (16) before any
    // handler runs or any payload byte is emitted, while keeping the connection open.
    for _ in 0..2 {
        let mut rx = client
            .server_streaming(
                SubscribeHeadsReq {
                    capability: ungranted_cap.clone(),
                    start_seq: 1,
                },
                4,
            )
            .await
            .expect("send request frame");
        let recv_err = rx
            .recv()
            .await
            .expect_err("unauthorized stream must reset with zero items");
        assert_eq!(
            recv_err.remote_code(),
            Some(irpc::rpc::ErrorCode::Other(VarInt::from_u32(
                ERR_UNAUTHORIZED
            )))
        );
        assert_eq!(dispatched.load(Ordering::SeqCst), 0);
        assert!(conn.close_reason().is_none());
    }

    // Strike 3 reaches max_strikes=3 and closes the QUIC connection with ERR_STRIKE_LIMIT (17).
    let mut rx3 = client
        .server_streaming(
            SubscribeHeadsReq {
                capability: ungranted_cap,
                start_seq: 1,
            },
            4,
        )
        .await
        .expect("send 3rd unauthorized request");
    let _ = rx3.recv().await;

    let close_reason = tokio::time::timeout(Duration::from_secs(5), conn.closed())
        .await
        .expect("connection closes at max_strikes");
    match close_reason {
        iroh::endpoint::ConnectionError::ApplicationClosed(close) => {
            assert_eq!(close.error_code, VarInt::from_u32(ERR_STRIKE_LIMIT));
        }
        other => panic!("expected ApplicationClosed(ERR_STRIKE_LIMIT), got {other:?}"),
    }
    assert_eq!(dispatched.load(Ordering::SeqCst), 0);

    router.shutdown().await.expect("shutdown router");
}

/// Spec: specs/authorization.md § "Space Protocol Capability Gate" [AUTH-044]
#[tokio::test]
async fn malformed_and_oversize_frames_trip_strike_budget() {
    let space = SpaceId::from_bytes([0x7c; 32]);
    let verifier = Arc::new(InMemoryVerifier::default());
    let dispatched = Arc::new(AtomicUsize::new(0));

    let server_ep = bind_minimal_endpoint().await;
    let addr = loopback_addr(&server_ep);
    let config = SpaceProtocolConfig::default().with_strike_budget(StrikeBudget::new(3, 16));
    let protocol = SpaceProtocol::with_config(
        TestDispatcher {
            expected_space: space,
            verifier,
            dispatched_count: Arc::clone(&dispatched),
        },
        config,
    );
    let router = Router::builder(server_ep)
        .accept(SPACE_ALPN, protocol)
        .spawn();

    let client_ep = bind_minimal_endpoint().await;
    let conn = client_ep
        .connect(addr, SPACE_ALPN)
        .await
        .expect("connect /kinhive/space/0");

    // Strike 1: oversize varint length prefix (MAX_MESSAGE_SIZE + 1) -> MaxSizeExceeded.
    {
        let (mut send, mut recv) = conn.open_bi().await.expect("open stream 1");
        let mut prefix = Vec::new();
        write_postcard_varint(irpc::rpc::MAX_MESSAGE_SIZE + 1, &mut prefix);
        send.write_all(&prefix)
            .await
            .expect("write oversize prefix");
        let _ = send.finish();
        let _ = recv.read_to_end(64).await;
        assert!(conn.close_reason().is_none());
    }

    // Strike 2: truncated frame (declares 64 bytes, sends 3 bytes then EOF) -> Malformed.
    {
        let (mut send, mut recv) = conn.open_bi().await.expect("open stream 2");
        let mut frame = Vec::new();
        write_postcard_varint(64, &mut frame);
        frame.extend_from_slice(&[1, 2, 3]);
        send.write_all(&frame).await.expect("write truncated frame");
        let _ = send.finish();
        let _ = recv.read_to_end(64).await;
        assert!(conn.close_reason().is_none());
    }

    // Strike 3: another oversize frame reaches max_strikes=3 and closes the connection.
    {
        let (mut send, _recv) = conn.open_bi().await.expect("open stream 3");
        let mut prefix = Vec::new();
        write_postcard_varint(irpc::rpc::MAX_MESSAGE_SIZE + 4096, &mut prefix);
        let _ = send.write_all(&prefix).await;
        let _ = send.finish();
    }

    let close_reason = tokio::time::timeout(Duration::from_secs(5), conn.closed())
        .await
        .expect("connection closes at max_strikes after malformed/oversize frames");
    match close_reason {
        iroh::endpoint::ConnectionError::ApplicationClosed(close) => {
            assert_eq!(close.error_code, VarInt::from_u32(ERR_STRIKE_LIMIT));
        }
        other => panic!("expected ApplicationClosed(ERR_STRIKE_LIMIT), got {other:?}"),
    }
    assert_eq!(dispatched.load(Ordering::SeqCst), 0);

    router.shutdown().await.expect("shutdown router");
}

/// Spec: specs/authorization.md § "Space Protocol Capability Gate" [AUTH-044]
#[tokio::test]
async fn unknown_discriminant_is_tolerated_past_strike_limit_and_capped_by_decode_budget() {
    let space = SpaceId::from_bytes([0x8d; 32]);
    let verifier = Arc::new(InMemoryVerifier::default());
    let dispatched = Arc::new(AtomicUsize::new(0));

    let server_ep = bind_minimal_endpoint().await;
    let addr = loopback_addr(&server_ep);
    // max_strikes = 3, max_decode_failures = 6
    let config = SpaceProtocolConfig::default().with_strike_budget(StrikeBudget::new(3, 6));
    let protocol = SpaceProtocol::with_config(
        TestDispatcher {
            expected_space: space,
            verifier: Arc::clone(&verifier),
            dispatched_count: Arc::clone(&dispatched),
        },
        config,
    );
    let router = Router::builder(server_ep)
        .accept(SPACE_ALPN, protocol)
        .spawn();

    let client_ep = bind_minimal_endpoint().await;
    verifier.grant(space, client_ep.id(), SpaceCapability::Read);

    let conn = client_ep
        .connect(addr, SPACE_ALPN)
        .await
        .expect("connect /kinhive/space/0");
    let v1_client: Client<TestSpaceProtocol> = Client::boxed(conn.clone());
    let v1_1_client: Client<FutureSpaceProtocol> = Client::boxed(conn.clone());

    let cap = Capability::new(
        space,
        *client_ep.id().as_bytes(),
        SpaceCapability::Read,
        [0x44; 32],
        None,
        BoundedBytes::empty(),
    );

    // Send 4 unknown-discriminant requests (tag = 2), exceeding max_strikes = 3.
    // Under FRAME-1 / skip_bad_requests semantics, the connection MUST stay open.
    for _ in 0..4 {
        let res = v1_1_client
            .rpc(CatalogQueryReq {
                capability: cap.clone(),
            })
            .await;
        assert!(
            res.is_err(),
            "v1.0 server must reject unknown tag=2 request"
        );
        assert!(conn.close_reason().is_none());
    }

    // Known v1.0 request on the exact same QUIC connection still succeeds.
    let page = v1_client
        .rpc(FetchPageReq {
            capability: cap.clone(),
            page_index: 42,
            hint: BoundedBytes::empty(),
        })
        .await
        .expect("known FetchPage succeeds after unknown-discriminant probes");
    assert_eq!(page.as_slice(), b"page:42");
    assert_eq!(dispatched.load(Ordering::SeqCst), 1);

    // Sending 2 more unknown-discriminant requests reaches max_decode_failures = 6
    // and closes the connection with ERR_DECODE_LIMIT (18).
    for _ in 0..2 {
        let _ = v1_1_client
            .rpc(CatalogQueryReq {
                capability: cap.clone(),
            })
            .await;
    }

    let close_reason = tokio::time::timeout(Duration::from_secs(5), conn.closed())
        .await
        .expect("connection closes at max_decode_failures");
    match close_reason {
        iroh::endpoint::ConnectionError::ApplicationClosed(close) => {
            assert_eq!(close.error_code, VarInt::from_u32(ERR_DECODE_LIMIT));
        }
        other => panic!("expected ApplicationClosed(ERR_DECODE_LIMIT), got {other:?}"),
    }

    router.shutdown().await.expect("shutdown router");
}

/// Spec: specs/authorization.md § "Space Protocol Capability Gate" [AUTH-044]
#[tokio::test]
async fn shared_semaphore_caps_in_flight_frame_reads_across_connections() {
    let space = SpaceId::from_bytes([0x9e; 32]);
    let verifier = Arc::new(InMemoryVerifier::default());
    let dispatched = Arc::new(AtomicUsize::new(0));

    let server_ep = bind_minimal_endpoint().await;
    let addr = loopback_addr(&server_ep);
    let config = SpaceProtocolConfig::default()
        .with_max_in_flight_frames(1)
        .with_idle_timeout(Duration::from_secs(30));
    let protocol = SpaceProtocol::with_config(
        TestDispatcher {
            expected_space: space,
            verifier: Arc::clone(&verifier),
            dispatched_count: Arc::clone(&dispatched),
        },
        config,
    );
    let router = Router::builder(server_ep)
        .accept(SPACE_ALPN, protocol.clone())
        .spawn();

    let slow_peer = bind_minimal_endpoint().await;
    let fast_peer = bind_minimal_endpoint().await;
    verifier.grant(space, fast_peer.id(), SpaceCapability::Read);

    // Peer 1 connects and starts streaming an incomplete frame, holding the single
    // shared frame-read permit inside read_request_raw.
    let slow_conn = slow_peer
        .connect(addr.clone(), SPACE_ALPN)
        .await
        .expect("connect slow peer");
    let (mut slow_send, _slow_recv) = slow_conn.open_bi().await.expect("open slow stream");
    let mut partial = Vec::new();
    write_postcard_varint(32, &mut partial);
    partial.extend_from_slice(&[0u8; 4]);
    slow_send
        .write_all(&partial)
        .await
        .expect("write partial frame");

    tokio::time::timeout(Duration::from_secs(2), async {
        while protocol.available_frame_permits() != 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("slow peer holds the single frame permit");

    // Peer 2 connects and sends a valid FetchPage request; it must wait while
    // Peer 1 holds the single permit.
    let fast_conn = fast_peer
        .connect(addr, SPACE_ALPN)
        .await
        .expect("connect fast peer");
    let fast_client: Client<TestSpaceProtocol> = Client::boxed(fast_conn.clone());
    let fast_cap = Capability::new(
        space,
        *fast_peer.id().as_bytes(),
        SpaceCapability::Read,
        [0x55; 32],
        None,
        BoundedBytes::empty(),
    );

    let rpc_task = tokio::spawn(async move {
        fast_client
            .rpc(FetchPageReq {
                capability: fast_cap,
                page_index: 9,
                hint: BoundedBytes::empty(),
            })
            .await
    });

    tokio::time::sleep(Duration::from_millis(120)).await;
    assert!(
        !rpc_task.is_finished(),
        "second connection must block before read_request_raw while the single permit is held"
    );

    // Releasing Peer 1's connection returns the permit and unblocks Peer 2.
    slow_conn.close(VarInt::from_u32(0), b"release");

    let page = tokio::time::timeout(Duration::from_secs(5), rpc_task)
        .await
        .expect("fast peer completes once permit releases")
        .expect("join rpc task")
        .expect("rpc succeeds");
    assert_eq!(page.as_slice(), b"page:9");

    fast_conn.close(VarInt::from_u32(0), b"done");
    router.shutdown().await.expect("shutdown router");
}
