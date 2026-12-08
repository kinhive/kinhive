//! The `/kinhive/space/0` identifier, error codes and misuse budgets.
//!
//! A connection counts four classes of misuse against one strike budget and
//! decode failures against a separate, larger budget, so that a peer sending an
//! unknown request discriminant is tolerated while a peer sending frames the
//! encoder could not have produced is not.

use std::fmt;

use iroh::endpoint::VarInt;
use irpc::rpc::{MAX_MESSAGE_SIZE, ReadRequestError};

/// The pre-release Space control-plane ALPN.
pub const SPACE_ALPN: &[u8] = b"/kinhive/space/0";

/// The largest frame the framing layer accepts.
pub const MAX_FRAME_SIZE: u64 = MAX_MESSAGE_SIZE;

/// An application error code on `/kinhive/space/0`.
///
/// Codes are append-only from [`SpaceErrorCode::FIRST`] and a value is never
/// reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SpaceErrorCode {
    /// The presented proof did not verify, or did not carry the right the
    /// operation requires.
    ProofRefused = 16,
    /// The operation is not implemented, so no right admits it.
    OperationNotImplemented = 17,
    /// The connection reached its strike limit.
    StrikeBudgetExhausted = 18,
    /// The connection reached its decode-failure limit.
    DecodeBudgetExhausted = 19,
    /// The read deadline elapsed.
    ReadDeadlineElapsed = 20,
}

impl SpaceErrorCode {
    /// The first code the application owns.
    pub const FIRST: u8 = 16;

    /// The code as the wire number.
    pub const fn code(self) -> u8 {
        self as u8
    }

    /// The code as a QUIC application error code.
    pub const fn varint(self) -> VarInt {
        VarInt::from_u32(self.code() as u32)
    }

    /// A short reason string for the connection close frame.
    pub const fn reason(self) -> &'static str {
        match self {
            Self::ProofRefused => "proof refused",
            Self::OperationNotImplemented => "operation not implemented",
            Self::StrikeBudgetExhausted => "strike budget exhausted",
            Self::DecodeBudgetExhausted => "decode budget exhausted",
            Self::ReadDeadlineElapsed => "read deadline elapsed",
        }
    }
}

impl From<SpaceErrorCode> for VarInt {
    fn from(code: SpaceErrorCode) -> Self {
        code.varint()
    }
}

impl fmt::Display for SpaceErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.code(), self.reason())
    }
}

impl std::error::Error for SpaceErrorCode {}

/// What one turn of the accept loop observed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Outcome {
    /// The frame declared more than [`MAX_FRAME_SIZE`] bytes.
    MaxSizeExceeded,
    /// The frame was not framed correctly.
    Malformed,
    /// The frame decoded to nothing this service knows.
    DecodeFailed,
    /// The read deadline elapsed before a request arrived.
    DeadlineElapsed,
    /// The authorization funnel refused the request.
    Refused,
    /// The connection ended; this is not misuse.
    ConnectionEnded,
}

impl Outcome {
    /// Classifies an `irpc` read error.
    pub fn from_read_error(error: &ReadRequestError) -> Self {
        match error {
            ReadRequestError::MaxSizeExceeded { .. } => Self::MaxSizeExceeded,
            ReadRequestError::Malformed { .. } => Self::Malformed,
            ReadRequestError::DecodeFailed { .. } => Self::DecodeFailed,
            ReadRequestError::ConnectionClosed { .. }
            | ReadRequestError::ConnectionFailed { .. } => Self::ConnectionEnded,
            _ => Self::ConnectionEnded,
        }
    }
}

/// What the accept loop does after recording an [`Outcome`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Keep the connection open and read the next request.
    Continue,
    /// Close the connection with this code.
    Close(SpaceErrorCode),
}

/// The per-connection misuse counters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrikeBudget {
    strike_limit: u32,
    decode_limit: u32,
    strikes: u32,
    decode_failures: u32,
}

impl StrikeBudget {
    /// Builds a budget with separate limits for strikes and decode failures.
    pub const fn new(strike_limit: u32, decode_limit: u32) -> Self {
        Self {
            strike_limit,
            decode_limit,
            strikes: 0,
            decode_failures: 0,
        }
    }

    /// Records one outcome and reports whether the connection survives it.
    pub fn record(&mut self, outcome: Outcome) -> Verdict {
        match outcome {
            Outcome::ConnectionEnded => Verdict::Continue,
            Outcome::DecodeFailed => {
                self.decode_failures = self.decode_failures.saturating_add(1);
                if self.decode_failures >= self.decode_limit {
                    Verdict::Close(SpaceErrorCode::DecodeBudgetExhausted)
                } else {
                    Verdict::Continue
                }
            }
            _ => {
                self.strikes = self.strikes.saturating_add(1);
                if self.strikes >= self.strike_limit {
                    Verdict::Close(SpaceErrorCode::StrikeBudgetExhausted)
                } else {
                    Verdict::Continue
                }
            }
        }
    }

    /// The strikes recorded so far.
    pub const fn strikes(&self) -> u32 {
        self.strikes
    }

    /// The decode failures recorded so far.
    pub const fn decode_failures(&self) -> u32 {
        self.decode_failures
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_FRAME_SIZE, Outcome, SpaceErrorCode, StrikeBudget, Verdict};

    #[test]
    fn strike_budget_closes_at_its_limit() {
        let mut budget = StrikeBudget::new(4, 8);
        for outcome in [
            Outcome::MaxSizeExceeded,
            Outcome::Malformed,
            Outcome::DeadlineElapsed,
        ] {
            assert_eq!(budget.record(outcome), Verdict::Continue);
        }
        assert_eq!(
            budget.record(Outcome::Refused),
            Verdict::Close(SpaceErrorCode::StrikeBudgetExhausted)
        );
    }

    #[test]
    fn decode_failures_count_only_against_their_own_budget() {
        let mut budget = StrikeBudget::new(1, 2);
        assert_eq!(budget.record(Outcome::DecodeFailed), Verdict::Continue);
        assert_eq!(budget.strikes(), 0);
        assert_eq!(budget.decode_failures(), 1);
        assert_eq!(
            budget.record(Outcome::DecodeFailed),
            Verdict::Close(SpaceErrorCode::DecodeBudgetExhausted)
        );
        assert_eq!(budget.strikes(), 0);
    }

    #[test]
    fn connection_end_is_not_a_strike() {
        let mut budget = StrikeBudget::new(1, 1);
        assert_eq!(budget.record(Outcome::ConnectionEnded), Verdict::Continue);
        assert_eq!(budget.strikes(), 0);
        assert_eq!(budget.decode_failures(), 0);
        assert_eq!(SpaceErrorCode::ProofRefused.code(), SpaceErrorCode::FIRST);
        assert_eq!(MAX_FRAME_SIZE, 16 * 1024 * 1024);
    }
}
