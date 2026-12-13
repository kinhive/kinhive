//! Fixtures for the `/kinhive/space/0` loopback tests.
//!
//! A test-only `irpc` service, a dispatcher that records handler starts, two
//! real `iroh` endpoints joined through a test-only `Router`, and raw-frame
//! writers for the misuse cases.
//!
//! Spec: specs/authorization.md § "Space Control Plane"

#![allow(dead_code)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use iroh::endpoint::{
    ApplicationClose, Connection, ConnectionError, ReadError, RecvStream, SendStream,
};
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointId, SecretKey, endpoint::presets};
use kinhive_protocol::frozen::{FrozenReceiptBody, RECEIPT_VERSION, sign_receipt};
use kinhive_protocol::owned::{DeviceCertificate, OwnedWindowBody, WINDOW_VERSION, sign_window};
use kinhive_protocol::{
    AcceptConfig, Admitted, AllowAll, CarriesProof, DenyView, Dispatch, FrozenReceipt, OwnedWindow,
    Proof, ReceiptRights, Right, SPACE_ALPN, ScopeEntry, SpaceAcceptLoop, SpaceId, WindowRights,
    WriteScope,
};
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;

/// The operations the test service implements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestOp {
    /// A request/response operation consuming Fetch.
    Fetch,
    /// A long-lived server-streaming operation consuming Fetch.
    Subscribe,
    /// An operation no right admits.
    Unimplemented,
}

/// The test-only service.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum TestRequest {
    /// Requests a one-byte response.
    Fetch { proof: Proof, note: u8 },
    /// Starts a handler that writes nothing and holds its streams.
    Subscribe { proof: Proof, note: u8 },
    /// Names an operation this service does not implement.
    Unimplemented { proof: Proof },
}

impl irpc::Service for TestRequest {
    type Message = ();
}

impl CarriesProof for TestRequest {
    type Op = TestOp;

    fn proof(&self) -> &Proof {
        match self {
            Self::Fetch { proof, .. }
            | Self::Subscribe { proof, .. }
            | Self::Unimplemented { proof } => proof,
        }
    }

    fn operation(&self) -> TestOp {
        match self {
            Self::Fetch { .. } => TestOp::Fetch,
            Self::Subscribe { .. } => TestOp::Subscribe,
            Self::Unimplemented { .. } => TestOp::Unimplemented,
        }
    }
}

/// The dispatcher the loop under test calls.
#[derive(Debug, Clone)]
pub struct TestDispatch {
    now: u64,
    started: Arc<AtomicUsize>,
    payload: u8,
    deny: AllowAll,
}

impl TestDispatch {
    /// Builds a dispatcher whose clock reads `now`.
    pub fn new(now: u64) -> Self {
        Self {
            now,
            started: Arc::new(AtomicUsize::new(0)),
            payload: 0x42,
            deny: AllowAll,
        }
    }

    /// The counter of handler starts.
    pub fn started(&self) -> Arc<AtomicUsize> {
        Arc::clone(&self.started)
    }
}

impl Dispatch<TestRequest> for TestDispatch {
    fn required_right(&self, operation: TestOp) -> Option<Right> {
        match operation {
            TestOp::Fetch | TestOp::Subscribe => Some(Right::Fetch),
            TestOp::Unimplemented => None,
        }
    }

    fn deny_view(&self) -> &dyn DenyView {
        &self.deny
    }

    fn now(&self) -> u64 {
        self.now
    }

    fn spawn(&self, admitted: Admitted<TestRequest>, mut rx: RecvStream, mut tx: SendStream) {
        let started = Arc::clone(&self.started);
        let payload = self.payload;
        let operation = admitted.operation();
        let request = admitted.into_request();
        tokio::spawn(async move {
            started.fetch_add(1, Ordering::SeqCst);
            if operation == TestOp::Subscribe {
                let mut buf = [0u8; 1];
                let _ = rx.read(&mut buf).await;
                return;
            }
            let _ = request;
            tx.write_all(&[payload]).await.ok();
            tx.finish().ok();
        });
    }
}

/// A running server with one loopback Space ALPN.
pub struct Harness {
    /// The test-only router.
    pub router: Router,
    /// The server endpoint.
    pub endpoint: Endpoint,
    /// The dispatcher the loop calls.
    pub dispatch: TestDispatch,
    /// The configuration the loop runs with.
    pub config: AcceptConfig,
}

impl Harness {
    /// Shuts the router down.
    pub async fn shutdown(self) {
        self.router.shutdown().await.expect("router shutdown");
    }

    /// Connects a fresh client endpoint and returns it with the connection.
    pub async fn connect(&self) -> (Endpoint, Connection) {
        let client = Endpoint::builder(presets::Minimal)
            .bind()
            .await
            .expect("bind client endpoint");
        let connection = client
            .connect(self.endpoint.addr(), SPACE_ALPN)
            .await
            .expect("connect");
        (client, connection)
    }
}

/// Starts a server loop with `config` and `dispatch`.
pub async fn start(config: AcceptConfig, dispatch: TestDispatch) -> Harness {
    let endpoint = Endpoint::builder(presets::Minimal)
        .bind()
        .await
        .expect("bind server endpoint");
    let router = Router::builder(endpoint.clone())
        .accept(
            SPACE_ALPN,
            SpaceAcceptLoop::new(config.clone(), dispatch.clone()),
        )
        .spawn();
    Harness {
        router,
        endpoint,
        dispatch,
        config,
    }
}

/// A configuration whose permit pool, deadline and budgets a test chooses.
pub fn config(
    permits: usize,
    read_deadline: Duration,
    strike_limit: u32,
    decode_limit: u32,
) -> AcceptConfig {
    AcceptConfig::new(
        Arc::new(Semaphore::new(permits)),
        read_deadline,
        Duration::from_secs(60),
        strike_limit,
        decode_limit,
    )
}

/// Encodes a request the way `/kinhive/space/0` frames it.
pub fn encode_frame(request: &TestRequest) -> Vec<u8> {
    let body = postcard::to_stdvec(request).expect("encode request");
    let mut frame = postcard::to_stdvec(&(body.len() as u64)).expect("encode length");
    frame.extend_from_slice(&body);
    frame
}

/// Encodes the length prefix a frame of `len` bytes declares.
pub fn length_prefix(len: u64) -> Vec<u8> {
    postcard::to_stdvec(&len).expect("encode length")
}

/// Opens a stream and writes one complete frame.
pub async fn send_frame(connection: &Connection, frame: &[u8]) -> (SendStream, RecvStream) {
    let (mut send, recv) = connection.open_bi().await.expect("open bi");
    send.write_all(frame).await.expect("write frame");
    send.finish().expect("finish request stream");
    (send, recv)
}

/// Opens a stream and writes `frame` without finishing it.
pub async fn send_partial(connection: &Connection, frame: &[u8]) -> (SendStream, RecvStream) {
    let (mut send, recv) = connection.open_bi().await.expect("open bi");
    send.write_all(frame).await.expect("write frame");
    (send, recv)
}

/// The code a reset stream carries.
pub async fn reset_code(recv: &mut RecvStream) -> u8 {
    let mut buf = [0u8; 8];
    match recv.read(&mut buf).await {
        Err(ReadError::Reset(code)) => code.into_inner() as u8,
        other => panic!("expected a reset, got {other:?}"),
    }
}

/// The code a closed connection carries.
pub async fn close_code(connection: &Connection) -> u8 {
    match connection.closed().await {
        ConnectionError::ApplicationClosed(ApplicationClose { error_code, .. }) => {
            error_code.into_inner() as u8
        }
        other => panic!("expected an application close, got {other:?}"),
    }
}

/// An owner with an anchor key and a certified device key.
pub struct Owner {
    anchor: SecretKey,
    device: SecretKey,
}

impl Owner {
    /// Builds a fresh owner.
    pub fn new() -> Self {
        Self {
            anchor: SecretKey::generate(),
            device: SecretKey::generate(),
        }
    }

    /// The Space anchor this owner signs under.
    pub fn space(&self) -> SpaceId {
        SpaceId::from_bytes(*self.anchor.public().as_bytes())
    }

    /// Signs an owned window bound to `holder`.
    pub fn window(&self, holder: EndpointId, rights: WindowRights, now: u64) -> Proof {
        let certificate = DeviceCertificate::issue(&self.anchor, &self.device, vec![1u8; 16])
            .expect("certificate");
        let write_scope = rights.contains(Right::Write).then(|| {
            WriteScope::new(vec![ScopeEntry::plain(b"docs".to_vec()).expect("entry")])
                .expect("scope")
        });
        let body = OwnedWindowBody {
            version: WINDOW_VERSION,
            anchor: self.space(),
            certificate,
            holder,
            rights,
            write_scope,
            not_before: now.saturating_sub(60),
            expiry: now + 3600,
            capability_id: [7u8; 16],
            line_id: [8u8; 16],
            grant_id: [6u8; 16],
            cycle: 0,
            epoch: 0,
            predecessor: None,
            extension: None,
        };
        Proof::Owned(sign_window(body, &self.device).expect("sign window"))
    }

    /// The device key that signs windows for this owner.
    pub fn device(&self) -> &SecretKey {
        &self.device
    }
}

impl Default for Owner {
    fn default() -> Self {
        Self::new()
    }
}

/// Signs a frozen receipt for `holder`.
pub fn receipt(space: &SecretKey, holder: EndpointId, now: u64) -> FrozenReceipt {
    let body = FrozenReceiptBody {
        version: RECEIPT_VERSION,
        space: SpaceId::from_bytes(*space.public().as_bytes()),
        root: [9u8; 32],
        holder,
        rights: ReceiptRights::fetch(),
        receipt_id: [4u8; 16],
        issued_at: now,
    };
    sign_receipt(body, space).expect("sign receipt")
}

/// The owned window a valid proof carries.
pub fn owned(proof: &Proof) -> &OwnedWindow {
    match proof {
        Proof::Owned(window) => window,
        Proof::Frozen(_) => panic!("expected an owned window"),
    }
}
