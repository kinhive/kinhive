//! Ticket constraints, ticket status and the Cedar policy engine.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

mod cedar;

pub use cedar::{JoinContext, PolicyDecision, TicketPolicyEngine};

const CEDAR_SCHEMA_JSON: &str = include_str!("../../../cedar/schema.cedarschema.json");

// ── Ticket constraints model ─────────────────────────────────────────────────
//
// All ticket behaviour is expressed through composable constraints.  The
// engine generates Cedar `when` clauses from the active constraint set.
// Unknown constraint variants are silently ignored by the policy generator so
// that newer constraint types introduced in a future version do not break
// older app instances that receive them from the database.

/// A single constraint that governs ticket usage.
#[non_exhaustive]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TicketConstraint {
    /// Ticket may be used at most `max` times.  `max: 1` yields single-use.
    MaxUses { max: u64 },
    /// Ticket is valid for `duration_secs` seconds after creation.
    ExpiresAfter {
        #[serde(rename = "durationSecs")]
        duration_secs: u64,
    },
    // Future variants (IP allowlist, geo restriction, pull-only, …) are added
    // here.  Because the enum is `#[non_exhaustive]`, downstream code must
    // handle the wildcard arm already.
}

/// Convenience helpers for the most common constraint sets.
impl TicketConstraint {
    /// Single-use constraint.
    pub fn single_use() -> Self {
        Self::MaxUses { max: 1 }
    }

    /// Unlimited-use (effectively "reusable").
    pub fn unlimited() -> Self {
        Self::MaxUses { max: u64::MAX }
    }
}

/// A list of constraints attached to a ticket.  Serialised as a JSON array.
pub type TicketConstraints = Vec<TicketConstraint>;

/// The default constraint set: single-use, no time limit.
pub fn default_constraints() -> TicketConstraints {
    vec![TicketConstraint::single_use()]
}

/// Parse constraints from a JSON string, falling back to defaults.
pub fn parse_constraints(s: &str) -> TicketConstraints {
    serde_json::from_str(s).unwrap_or_else(|_| default_constraints())
}

/// The `max_uses` cap a constraint set carries, when it sets one.
pub fn max_uses_of(constraints: &[TicketConstraint]) -> Option<u64> {
    constraints.iter().find_map(|constraint| match constraint {
        TicketConstraint::MaxUses { max } => Some(*max),
        #[allow(unreachable_patterns)]
        _ => None,
    })
}

/// Replace the `max_uses` cap in a constraint set, adding it when absent.
pub fn set_max_uses(constraints: &mut TicketConstraints, max: u64) {
    if let Some(existing) = constraints
        .iter_mut()
        .find_map(|constraint| match constraint {
            TicketConstraint::MaxUses { max } => Some(max),
            #[allow(unreachable_patterns)]
            _ => None,
        })
    {
        *existing = max;
        return;
    }

    constraints.push(TicketConstraint::MaxUses { max });
}

/// Serialize constraints to a JSON string.
pub fn constraints_to_json(c: &TicketConstraints) -> String {
    serde_json::to_string(c).unwrap_or_else(|_| "[]".to_string())
}

/// Human-readable summary of the constraint set for display.
pub fn constraints_display_label(constraints: &TicketConstraints) -> String {
    if constraints.is_empty() {
        return "reusable".to_string();
    }

    let mut parts: Vec<String> = Vec::new();
    for c in constraints {
        match c {
            TicketConstraint::MaxUses { max } if *max == 1 => {
                parts.push("single-use".to_string());
            }
            TicketConstraint::MaxUses { max } if *max == u64::MAX => {
                parts.push("unlimited".to_string());
            }
            TicketConstraint::MaxUses { max } => {
                parts.push(format!("max {max} uses"));
            }
            TicketConstraint::ExpiresAfter { duration_secs } => {
                parts.push(format!("expires after {duration_secs}s"));
            }
            #[allow(unreachable_patterns)]
            _ => {
                // Unknown constraint — skip for display safety.
            }
        }
    }
    if parts.is_empty() {
        "reusable".to_string()
    } else {
        parts.join(", ")
    }
}

// ── Ticket status ────────────────────────────────────────────────────────────

/// Lifecycle status of an issued ticket.
#[non_exhaustive]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum TicketStatus {
    Pending,
    Claimed,
    Expired,
    Revoked,
}

/// Convert a [`TicketStatus`] to the string stored in SQLite.
pub fn status_to_str(status: &TicketStatus) -> &'static str {
    match status {
        TicketStatus::Pending => "pending",
        TicketStatus::Claimed => "claimed",
        TicketStatus::Expired => "expired",
        TicketStatus::Revoked => "revoked",
        #[allow(unreachable_patterns)]
        _ => "pending",
    }
}

/// Parse a SQLite status string back into a [`TicketStatus`].
pub fn str_to_status(s: &str) -> TicketStatus {
    match s {
        "pending" => TicketStatus::Pending,
        "claimed" => TicketStatus::Claimed,
        "expired" => TicketStatus::Expired,
        "revoked" => TicketStatus::Revoked,
        _ => TicketStatus::Pending,
    }
}

// ── Policy engine ────────────────────────────────────────────────────────────
