use cedar_policy::{
    Authorizer, Context, Decision, Entities, EntityId, EntityTypeName, EntityUid, PolicySet,
    Request, Schema,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

// ── Cedar schema (loaded from external file at compile time) ─────────────────

const CEDAR_SCHEMA_JSON: &str = include_str!("../../cedar/schema.cedarschema.json");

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

pub struct TicketPolicyEngine {
    schema: Schema,
    authorizer: Authorizer,
}

/// Context for evaluating a join request against a ticket's Cedar policy.
pub struct JoinContext {
    pub current_timestamp: i64,
    pub use_count: u64,
}

/// Result of a policy evaluation.
pub struct PolicyDecision {
    pub allowed: bool,
    pub reason: String,
}

impl TicketPolicyEngine {
    pub fn new() -> Result<Self, String> {
        let schema = Schema::from_json_str(CEDAR_SCHEMA_JSON)
            .map_err(|e| format!("Cedar schema error: {e}"))?;
        Ok(Self {
            schema,
            authorizer: Authorizer::new(),
        })
    }

    /// Generate Cedar permit policy text for a ticket from its constraints.
    ///
    /// Each known constraint type maps to a `when` clause.  Multiple
    /// constraints are AND-ed (Cedar evaluates all `when` clauses together).
    /// Unknown constraint variants are silently skipped for forward compat.
    pub fn generate_permit_policy(
        ticket_id: &str,
        share_id: &str,
        constraints: &TicketConstraints,
        created_at_timestamp: i64,
    ) -> String {
        let mut when_clauses: Vec<String> = Vec::new();

        for c in constraints {
            match c {
                TicketConstraint::MaxUses { max } if *max < u64::MAX => {
                    when_clauses.push(format!("context.useCount < {max}"));
                }
                TicketConstraint::MaxUses { .. } => {
                    // Unlimited — no constraint needed.
                }
                TicketConstraint::ExpiresAfter { duration_secs } => {
                    let expiry_ts = created_at_timestamp + (*duration_secs as i64);
                    when_clauses.push(format!("context.currentTimestamp < {expiry_ts}"));
                }
                #[allow(unreachable_patterns)]
                _ => {
                    // Unknown constraint type — skip for forward compat.
                }
            }
        }

        let condition = if when_clauses.is_empty() {
            String::new()
        } else {
            format!("\nwhen {{ {} }}", when_clauses.join(" && "))
        };

        format!(
            r#"permit(
  principal == Kinhive::Ticket::"{ticket_id}",
  action == Kinhive::Action::"Join",
  resource == Kinhive::Share::"{share_id}"
){condition};"#
        )
    }

    /// Generate a forbid policy (used on revocation to override permits).
    pub fn generate_forbid_policy(ticket_id: &str, share_id: &str) -> String {
        format!(
            r#"forbid(
  principal == Kinhive::Ticket::"{ticket_id}",
  action == Kinhive::Action::"Join",
  resource == Kinhive::Share::"{share_id}"
);"#
        )
    }

    // ── Entitlement policy helpers ───────────────────────────────────────

    /// Generate Cedar permit policy for an entitlement.
    pub fn generate_entitlement_permit_policy(
        entitlement_id: &str,
        share_id: &str,
        constraints: &TicketConstraints,
        created_at_timestamp: i64,
    ) -> String {
        let mut when_clauses: Vec<String> = Vec::new();

        for c in constraints {
            match c {
                TicketConstraint::MaxUses { max } if *max < u64::MAX => {
                    when_clauses.push(format!("context.useCount < {max}"));
                }
                TicketConstraint::MaxUses { .. } => {
                    // Unlimited — no constraint needed.
                }
                TicketConstraint::ExpiresAfter { duration_secs } => {
                    let expiry_ts = created_at_timestamp + (*duration_secs as i64);
                    when_clauses.push(format!("context.currentTimestamp < {expiry_ts}"));
                }
                #[allow(unreachable_patterns)]
                _ => {}
            }
        }

        let condition = if when_clauses.is_empty() {
            String::new()
        } else {
            format!("\nwhen {{ {} }}", when_clauses.join(" && "))
        };

        format!(
            r#"permit(
  principal == Kinhive::Entitlement::"{entitlement_id}",
  action == Kinhive::Action::"Join",
  resource == Kinhive::Share::"{share_id}"
){condition};"#
        )
    }

    /// Generate a forbid policy for entitlement revocation.
    pub fn generate_entitlement_forbid_policy(entitlement_id: &str, share_id: &str) -> String {
        format!(
            r#"forbid(
  principal == Kinhive::Entitlement::"{entitlement_id}",
  action == Kinhive::Action::"Join",
  resource == Kinhive::Share::"{share_id}"
);"#
        )
    }

    /// Evaluate whether an entitlement is still valid for an active grant.
    ///
    /// Unlike [`Self::evaluate_entitlement_join`] this ignores `useCount`:
    /// use-count exhaustion gates NEW joins at claim time, it must not be read
    /// as expiry here. Only temporal clauses and forbids can deny.
    pub fn evaluate_entitlement_validity(
        &self,
        entitlement_id: &str,
        share_id: &str,
        cedar_policy_text: &str,
        current_timestamp: i64,
    ) -> PolicyDecision {
        self.evaluate_entitlement_join(
            entitlement_id,
            share_id,
            cedar_policy_text,
            &JoinContext {
                current_timestamp,
                use_count: 0,
            },
        )
    }

    /// Evaluate whether a join is allowed for a given entitlement.
    pub fn evaluate_entitlement_join(
        &self,
        entitlement_id: &str,
        share_id: &str,
        cedar_policy_text: &str,
        ctx: &JoinContext,
    ) -> PolicyDecision {
        let policy_set: PolicySet = match cedar_policy_text.parse() {
            Ok(ps) => ps,
            Err(e) => {
                return PolicyDecision {
                    allowed: false,
                    reason: format!("policy parse error: {e}"),
                };
            }
        };

        let principal = match build_entity_uid("Kinhive::Entitlement", entitlement_id) {
            Ok(uid) => uid,
            Err(e) => {
                return PolicyDecision {
                    allowed: false,
                    reason: format!("invalid principal: {e}"),
                };
            }
        };

        let action = match build_entity_uid("Kinhive::Action", "Join") {
            Ok(uid) => uid,
            Err(e) => {
                return PolicyDecision {
                    allowed: false,
                    reason: format!("invalid action: {e}"),
                };
            }
        };

        let resource = match build_entity_uid("Kinhive::Share", share_id) {
            Ok(uid) => uid,
            Err(e) => {
                return PolicyDecision {
                    allowed: false,
                    reason: format!("invalid resource: {e}"),
                };
            }
        };

        let context_json = serde_json::json!({
            "currentTimestamp": ctx.current_timestamp,
            "useCount": ctx.use_count as i64,
        });

        let context = match Context::from_json_str(&context_json.to_string(), None) {
            Ok(c) => c,
            Err(e) => {
                return PolicyDecision {
                    allowed: false,
                    reason: format!("context error: {e}"),
                };
            }
        };

        let request = match Request::new(principal, action, resource, context, Some(&self.schema)) {
            Ok(r) => r,
            Err(e) => {
                return PolicyDecision {
                    allowed: false,
                    reason: format!("request error: {e}"),
                };
            }
        };

        let entities = Entities::empty();
        let response = self
            .authorizer
            .is_authorized(&request, &policy_set, &entities);

        match response.decision() {
            Decision::Allow => PolicyDecision {
                allowed: true,
                reason: "allowed".to_string(),
            },
            Decision::Deny => {
                let errors: Vec<String> = response
                    .diagnostics()
                    .errors()
                    .map(|e| e.to_string())
                    .collect();
                let reason = if errors.is_empty() {
                    "denied by policy".to_string()
                } else {
                    format!("denied: {}", errors.join("; "))
                };
                PolicyDecision {
                    allowed: false,
                    reason,
                }
            }
        }
    }

    /// Evaluate an issued ticket's own policy for a claim by one consumer.
    ///
    /// Shared by the local join path and the remote entitlement-claim ALPN so
    /// the two entry points cannot disagree about what a ticket allows.
    /// `projected_consumer_count` is the ticket's projected consumer count;
    /// a consumer already bound to the ticket is judged with `useCount = 0`,
    /// because a re-claim is idempotent and must not consume use-count.
    /// A ticket with no stored policy denies: absence is never a licence.
    pub fn evaluate_ticket_claim(
        &self,
        ticket_id: &str,
        share_id: &str,
        cedar_policy_text: Option<&str>,
        projected_consumer_count: u64,
        consumer_already_bound: bool,
        current_timestamp: i64,
    ) -> PolicyDecision {
        let Some(cedar_policy_text) = cedar_policy_text else {
            return PolicyDecision {
                allowed: false,
                reason: "ticket has no policy".to_string(),
            };
        };
        self.evaluate_join(
            ticket_id,
            share_id,
            cedar_policy_text,
            &JoinContext {
                current_timestamp,
                use_count: if consumer_already_bound {
                    0
                } else {
                    projected_consumer_count
                },
            },
        )
    }

    /// Evaluate whether a join is allowed for a given ticket.
    pub fn evaluate_join(
        &self,
        ticket_id: &str,
        share_id: &str,
        cedar_policy_text: &str,
        ctx: &JoinContext,
    ) -> PolicyDecision {
        // Parse the policy set
        let policy_set: PolicySet = match cedar_policy_text.parse() {
            Ok(ps) => ps,
            Err(e) => {
                return PolicyDecision {
                    allowed: false,
                    reason: format!("policy parse error: {e}"),
                };
            }
        };

        // Build Cedar entity UIDs
        let principal = match build_entity_uid("Kinhive::Ticket", ticket_id) {
            Ok(uid) => uid,
            Err(e) => {
                return PolicyDecision {
                    allowed: false,
                    reason: format!("invalid principal: {e}"),
                };
            }
        };

        let action = match build_entity_uid("Kinhive::Action", "Join") {
            Ok(uid) => uid,
            Err(e) => {
                return PolicyDecision {
                    allowed: false,
                    reason: format!("invalid action: {e}"),
                };
            }
        };

        let resource = match build_entity_uid("Kinhive::Share", share_id) {
            Ok(uid) => uid,
            Err(e) => {
                return PolicyDecision {
                    allowed: false,
                    reason: format!("invalid resource: {e}"),
                };
            }
        };

        // Build context
        let context_json = serde_json::json!({
            "currentTimestamp": ctx.current_timestamp,
            "useCount": ctx.use_count as i64,
        });

        let context = match Context::from_json_str(&context_json.to_string(), None) {
            Ok(c) => c,
            Err(e) => {
                return PolicyDecision {
                    allowed: false,
                    reason: format!("context error: {e}"),
                };
            }
        };

        // Build request
        let request = match Request::new(principal, action, resource, context, Some(&self.schema)) {
            Ok(r) => r,
            Err(e) => {
                return PolicyDecision {
                    allowed: false,
                    reason: format!("request error: {e}"),
                };
            }
        };

        let entities = Entities::empty();
        let response = self
            .authorizer
            .is_authorized(&request, &policy_set, &entities);

        match response.decision() {
            Decision::Allow => PolicyDecision {
                allowed: true,
                reason: "allowed".to_string(),
            },
            Decision::Deny => {
                let errors: Vec<String> = response
                    .diagnostics()
                    .errors()
                    .map(|e| e.to_string())
                    .collect();
                let reason = if errors.is_empty() {
                    "denied by policy".to_string()
                } else {
                    format!("denied: {}", errors.join("; "))
                };
                PolicyDecision {
                    allowed: false,
                    reason,
                }
            }
        }
    }
}

fn build_entity_uid(type_str: &str, id: &str) -> Result<EntityUid, String> {
    let type_name: EntityTypeName = type_str
        .parse()
        .map_err(|e: cedar_policy::ParseErrors| format!("invalid entity type '{type_str}': {e}"))?;
    let entity_id = EntityId::new(id);
    Ok(EntityUid::from_type_name_and_id(type_name, entity_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_single_use_allow_first_join() {
        let engine = TicketPolicyEngine::new().unwrap();
        let constraints = vec![TicketConstraint::single_use()];
        let policy = TicketPolicyEngine::generate_permit_policy("t-1", "share-a", &constraints, 0);
        let ctx = JoinContext {
            current_timestamp: 100,
            use_count: 0,
        };
        let decision = engine.evaluate_join("t-1", "share-a", &policy, &ctx);
        assert!(
            decision.allowed,
            "first join should be allowed: {}",
            decision.reason
        );
    }

    #[test]
    fn test_single_use_deny_second_join() {
        let engine = TicketPolicyEngine::new().unwrap();
        let constraints = vec![TicketConstraint::single_use()];
        let policy = TicketPolicyEngine::generate_permit_policy("t-1", "share-a", &constraints, 0);
        let ctx = JoinContext {
            current_timestamp: 100,
            use_count: 1,
        };
        let decision = engine.evaluate_join("t-1", "share-a", &policy, &ctx);
        assert!(!decision.allowed, "second join should be denied");
    }

    #[test]
    fn test_reusable_allows_multiple() {
        let engine = TicketPolicyEngine::new().unwrap();
        // No constraints → reusable (no when clause → always permit)
        let constraints: TicketConstraints = vec![];
        let policy = TicketPolicyEngine::generate_permit_policy("t-2", "share-b", &constraints, 0);
        for use_count in 0..5 {
            let ctx = JoinContext {
                current_timestamp: 100,
                use_count,
            };
            let decision = engine.evaluate_join("t-2", "share-b", &policy, &ctx);
            assert!(
                decision.allowed,
                "reusable join #{use_count} should be allowed"
            );
        }
    }

    #[test]
    fn test_max_uses_3() {
        let engine = TicketPolicyEngine::new().unwrap();
        let constraints = vec![TicketConstraint::MaxUses { max: 3 }];
        let policy = TicketPolicyEngine::generate_permit_policy("t-m", "share-m", &constraints, 0);

        for use_count in 0..3 {
            let ctx = JoinContext {
                current_timestamp: 100,
                use_count,
            };
            let decision = engine.evaluate_join("t-m", "share-m", &policy, &ctx);
            assert!(decision.allowed, "join #{use_count} should be allowed");
        }

        let ctx = JoinContext {
            current_timestamp: 100,
            use_count: 3,
        };
        let decision = engine.evaluate_join("t-m", "share-m", &policy, &ctx);
        assert!(!decision.allowed, "4th join should be denied");
    }

    #[test]
    fn test_time_window_within() {
        let engine = TicketPolicyEngine::new().unwrap();
        let constraints = vec![TicketConstraint::ExpiresAfter {
            duration_secs: 3600,
        }];
        let policy =
            TicketPolicyEngine::generate_permit_policy("t-3", "share-c", &constraints, 1000);
        let ctx = JoinContext {
            current_timestamp: 2000,
            use_count: 0,
        };
        let decision = engine.evaluate_join("t-3", "share-c", &policy, &ctx);
        assert!(
            decision.allowed,
            "within window should be allowed: {}",
            decision.reason
        );
    }

    #[test]
    fn test_time_window_expired() {
        let engine = TicketPolicyEngine::new().unwrap();
        let constraints = vec![TicketConstraint::ExpiresAfter {
            duration_secs: 3600,
        }];
        let policy =
            TicketPolicyEngine::generate_permit_policy("t-3", "share-c", &constraints, 1000);
        let ctx = JoinContext {
            current_timestamp: 5000,
            use_count: 0,
        };
        let decision = engine.evaluate_join("t-3", "share-c", &policy, &ctx);
        assert!(!decision.allowed, "expired window should be denied");
    }

    #[test]
    fn test_combined_max_uses_and_expiry() {
        let engine = TicketPolicyEngine::new().unwrap();
        let constraints = vec![
            TicketConstraint::MaxUses { max: 5 },
            TicketConstraint::ExpiresAfter {
                duration_secs: 3600,
            },
        ];
        let policy =
            TicketPolicyEngine::generate_permit_policy("t-c", "share-c", &constraints, 1000);

        // Within both limits
        let ctx = JoinContext {
            current_timestamp: 2000,
            use_count: 2,
        };
        let decision = engine.evaluate_join("t-c", "share-c", &policy, &ctx);
        assert!(decision.allowed, "within both limits should be allowed");

        // Use count exceeded
        let ctx = JoinContext {
            current_timestamp: 2000,
            use_count: 5,
        };
        let decision = engine.evaluate_join("t-c", "share-c", &policy, &ctx);
        assert!(!decision.allowed, "exceeded uses should be denied");

        // Expired
        let ctx = JoinContext {
            current_timestamp: 5000,
            use_count: 0,
        };
        let decision = engine.evaluate_join("t-c", "share-c", &policy, &ctx);
        assert!(!decision.allowed, "expired should be denied");
    }

    #[test]
    fn test_forbid_overrides_permit() {
        let engine = TicketPolicyEngine::new().unwrap();
        let constraints: TicketConstraints = vec![];
        let permit = TicketPolicyEngine::generate_permit_policy("t-4", "share-d", &constraints, 0);
        let forbid = TicketPolicyEngine::generate_forbid_policy("t-4", "share-d");
        let combined = format!("{permit}\n{forbid}");
        let ctx = JoinContext {
            current_timestamp: 100,
            use_count: 0,
        };
        let decision = engine.evaluate_join("t-4", "share-d", &combined, &ctx);
        assert!(!decision.allowed, "forbid should override permit");
    }

    /// Spec: specs/ticket-lifecycle.md § "Ticket Constraint System" [TLC-003]
    #[test]
    fn unknown_constraint_type_is_rejected_at_deserialization() {
        let parsed = serde_json::from_str::<TicketConstraint>(r#"{"type":"bogus"}"#);
        assert!(
            parsed.is_err(),
            "an unknown constraint type must fail to deserialize: {parsed:?}"
        );
    }

    #[test]
    fn test_constraint_serialization_roundtrip() {
        let constraints = vec![
            TicketConstraint::single_use(),
            TicketConstraint::ExpiresAfter {
                duration_secs: 3600,
            },
        ];
        let json = constraints_to_json(&constraints);
        let parsed = parse_constraints(&json);
        assert_eq!(constraints, parsed);
    }

    #[test]
    fn test_default_constraints() {
        let c = default_constraints();
        assert_eq!(c.len(), 1);
        assert_eq!(c[0], TicketConstraint::MaxUses { max: 1 });
    }

    #[test]
    fn test_validity_ignores_use_count_exhaustion() {
        let engine = TicketPolicyEngine::new().unwrap();
        let constraints = vec![TicketConstraint::single_use()];
        let policy = TicketPolicyEngine::generate_entitlement_permit_policy(
            "e-1",
            "share-v",
            &constraints,
            0,
        );

        let used = JoinContext {
            current_timestamp: 100,
            use_count: 1,
        };
        assert!(
            !engine
                .evaluate_entitlement_join("e-1", "share-v", &policy, &used)
                .allowed,
            "an exhausted single-use entitlement must deny new joins"
        );
        assert!(
            engine
                .evaluate_entitlement_validity("e-1", "share-v", &policy, 100)
                .allowed,
            "use-count exhaustion must not invalidate an active grant"
        );
    }

    #[test]
    fn test_validity_denies_after_expiry() {
        let engine = TicketPolicyEngine::new().unwrap();
        let constraints = vec![TicketConstraint::ExpiresAfter {
            duration_secs: 3600,
        }];
        let policy = TicketPolicyEngine::generate_entitlement_permit_policy(
            "e-2",
            "share-v",
            &constraints,
            1000,
        );
        assert!(
            engine
                .evaluate_entitlement_validity("e-2", "share-v", &policy, 2000)
                .allowed,
            "within the window the grant must stay valid"
        );
        assert!(
            !engine
                .evaluate_entitlement_validity("e-2", "share-v", &policy, 5000)
                .allowed,
            "after the deadline the grant must be expired"
        );
    }

    #[test]
    fn test_display_label() {
        assert_eq!(
            constraints_display_label(&vec![TicketConstraint::single_use()]),
            "single-use"
        );
        assert_eq!(constraints_display_label(&vec![]), "reusable");
        assert_eq!(
            constraints_display_label(&vec![
                TicketConstraint::MaxUses { max: 5 },
                TicketConstraint::ExpiresAfter {
                    duration_secs: 3600
                },
            ]),
            "max 5 uses, expires after 3600s"
        );
    }
}
