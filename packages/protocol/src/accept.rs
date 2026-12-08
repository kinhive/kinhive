//! The accept loop and the single authorization funnel.
//!
//! One loop serves one connection. Each turn acquires a shared frame permit,
//! reads one request under a deadline that does not depend on how many handlers
//! are active, decides authorization while the permit is still held, and
//! releases the permit before a long-lived handler is spawned. A closed or
//! failed read ends the loop; misuse is counted against two budgets.

use std::fmt;
use std::marker::PhantomData;
use std::sync::Arc;
use std::time::Duration;

use iroh::EndpointId;
use iroh::endpoint::{Connection, RecvStream, SendStream};
use iroh::protocol::{AcceptError, ProtocolHandler};
use irpc::Service;
use irpc::rpc::read_request_raw;
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;

use crate::frozen::FrozenReceipt;
use crate::owned::{DenyView, OwnedWindow, VerifiedWindow, verify_window};
use crate::rights::Right;
use crate::wire::{Outcome, SpaceErrorCode, StrikeBudget, Verdict};

/// The proof a control-plane request carries in its first message.
///
/// Append-only: a later release adds variants, never renumbers them. A proof
/// travels once per request and never sits in a collection, so the owned
/// variant's size is the artefact's size.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Proof {
    /// An owned capability window.
    Owned(OwnedWindow),
    /// A frozen receipt.
    Frozen(FrozenReceipt),
}

/// What a request tells the funnel about itself.
pub trait CarriesProof {
    /// The operation the request asks for.
    type Op: Copy + Send + 'static;

    /// The proof this request carries.
    fn proof(&self) -> &Proof;

    /// The operation this request asks for.
    fn operation(&self) -> Self::Op;
}

/// A request that passed the funnel, with the window that admitted it.
#[derive(Debug)]
pub struct Admitted<S>
where
    S: Service + CarriesProof,
{
    request: S,
    operation: S::Op,
    window: VerifiedWindow,
}

impl<S> Admitted<S>
where
    S: Service + CarriesProof,
{
    fn new(request: S, operation: S::Op, window: VerifiedWindow) -> Self {
        Self {
            request,
            operation,
            window,
        }
    }

    /// The request itself.
    pub fn request(&self) -> &S {
        &self.request
    }

    /// The operation the request asked for.
    pub fn operation(&self) -> S::Op {
        self.operation
    }

    /// The window that admitted the request.
    pub fn window(&self) -> &VerifiedWindow {
        &self.window
    }

    /// Consumes the admission and returns the request.
    pub fn into_request(self) -> S {
        self.request
    }
}

/// The application side of one Space control connection.
pub trait Dispatch<S>: Send + Sync + 'static
where
    S: Service + CarriesProof,
{
    /// The right an operation requires, or `None` when no implemented
    /// operation consumes it. `None` is a refusal, never "no right needed".
    fn required_right(&self, operation: S::Op) -> Option<Right>;

    /// The deny inputs this node holds.
    fn deny_view(&self) -> &dyn DenyView;

    /// The current time, in seconds since the Unix epoch.
    fn now(&self) -> u64;

    /// Runs an admitted request. Called after the frame permit is released, so
    /// a long-lived handler never holds one.
    fn spawn(&self, admitted: Admitted<S>, rx: RecvStream, tx: SendStream);
}

/// The loop's operating values.
///
/// There is no default: the permit count, the deadline, the skew allowance and
/// both budgets are chosen by the deployment.
#[derive(Debug, Clone)]
pub struct AcceptConfig {
    /// The shared frame permits every connection draws from.
    pub permits: Arc<Semaphore>,
    /// How long one request read may take before the permit is released and a
    /// strike is recorded.
    pub read_deadline: Duration,
    /// The clock-skew allowance applied to a window's interval.
    pub skew: Duration,
    /// The strike count at which the connection closes.
    pub strike_limit: u32,
    /// The decode-failure count at which the connection closes.
    pub decode_limit: u32,
}

impl AcceptConfig {
    /// Builds a configuration.
    pub fn new(
        permits: Arc<Semaphore>,
        read_deadline: Duration,
        skew: Duration,
        strike_limit: u32,
        decode_limit: u32,
    ) -> Self {
        Self {
            permits,
            read_deadline,
            skew,
            strike_limit,
            decode_limit,
        }
    }
}

/// What one turn of the loop produced.
enum Turn<S> {
    Request(S, RecvStream, SendStream),
    Ended,
    DeadlineElapsed,
    Failed(irpc::rpc::ReadRequestError),
}

/// The `/kinhive/space/0` accept loop.
pub struct SpaceAcceptLoop<S, D> {
    config: AcceptConfig,
    dispatch: Arc<D>,
    service: PhantomData<fn() -> S>,
}

impl<S, D> SpaceAcceptLoop<S, D> {
    /// Builds a loop over `dispatch` with `config`.
    pub fn new(config: AcceptConfig, dispatch: D) -> Self {
        Self {
            config,
            dispatch: Arc::new(dispatch),
            service: PhantomData,
        }
    }

    /// The configured limits.
    pub fn config(&self) -> &AcceptConfig {
        &self.config
    }

    fn authorize(&self, request: &S, peer: &EndpointId) -> Result<VerifiedWindow, SpaceErrorCode>
    where
        S: Service + CarriesProof,
        D: Dispatch<S>,
    {
        let operation = request.operation();
        let Some(required) = self.dispatch.required_right(operation) else {
            return Err(SpaceErrorCode::OperationNotImplemented);
        };
        match request.proof() {
            Proof::Owned(window) => {
                let verified = verify_window(
                    window,
                    peer,
                    self.dispatch.now(),
                    self.config.skew.as_secs(),
                    self.dispatch.deny_view(),
                )
                .map_err(|_| SpaceErrorCode::ProofRefused)?;
                if !verified.rights().contains(required) {
                    return Err(SpaceErrorCode::ProofRefused);
                }
                Ok(verified)
            }
            Proof::Frozen(_) => Err(SpaceErrorCode::ProofRefused),
        }
    }
}

impl<S, D> fmt::Debug for SpaceAcceptLoop<S, D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpaceAcceptLoop")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl<S, D> ProtocolHandler for SpaceAcceptLoop<S, D>
where
    S: Service + CarriesProof + 'static,
    D: Dispatch<S>,
{
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        let peer = connection.remote_id();
        let mut budget = StrikeBudget::new(self.config.strike_limit, self.config.decode_limit);

        loop {
            let Ok(permit) = self.config.permits.clone().acquire_owned().await else {
                return Ok(());
            };

            // `read_request_raw` creates no request span and drops the client's
            // span context, unlike `irpc::rpc::Handler`. The funnel needs the
            // read inside a permit and a deadline, which `Handler` owns, so this
            // loop keeps the plain read and logs its own strikes.
            let read = read_request_raw::<S>(&connection);
            let turn = match tokio::time::timeout(self.config.read_deadline, read).await {
                Ok(Ok(Some((request, rx, tx)))) => Turn::Request(request, rx, tx),
                Ok(Ok(None)) => Turn::Ended,
                Ok(Err(error)) => Turn::Failed(error),
                Err(_elapsed) => Turn::DeadlineElapsed,
            };

            match turn {
                Turn::Ended => return Ok(()),
                Turn::Failed(error) => {
                    drop(permit);
                    let outcome = Outcome::from_read_error(&error);
                    if outcome == Outcome::ConnectionEnded {
                        return Ok(());
                    }
                    tracing::debug!(?outcome, "space connection misuse");
                    if let Verdict::Close(code) = budget.record(outcome) {
                        connection.close(code.varint(), code.reason().as_bytes());
                        return Ok(());
                    }
                }
                Turn::DeadlineElapsed => {
                    drop(permit);
                    tracing::debug!("space read deadline elapsed");
                    if let Verdict::Close(code) = budget.record(Outcome::DeadlineElapsed) {
                        connection.close(code.varint(), code.reason().as_bytes());
                        return Ok(());
                    }
                }
                Turn::Request(request, rx, mut tx) => {
                    let operation = request.operation();
                    match self.authorize(&request, &peer) {
                        Ok(window) => {
                            let admitted = Admitted::new(request, operation, window);
                            drop(permit);
                            self.dispatch.spawn(admitted, rx, tx);
                        }
                        Err(code) => {
                            tx.reset(code.varint()).ok();
                            drop(permit);
                            tracing::debug!(%code, "space request refused");
                            if let Verdict::Close(close) = budget.record(Outcome::Refused) {
                                connection.close(close.varint(), close.reason().as_bytes());
                                return Ok(());
                            }
                        }
                    }
                }
            }
        }
    }
}
