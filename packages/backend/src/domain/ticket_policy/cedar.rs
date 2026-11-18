//! Cedar policy engine: permit/forbid generation and request evaluation.

use super::CEDAR_SCHEMA_JSON;
use super::TicketConstraint;
use super::TicketConstraints;
use cedar_policy::{
    Authorizer, Context, Decision, Entities, EntityId, EntityTypeName, EntityUid, PolicySet,
    Request, Schema,
};

pub struct TicketPolicyEngine {
    schema: Schema,
    authorizer: Authorizer,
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
        generate_permit_policy_for(
            "Kinhive::Ticket",
            ticket_id,
            share_id,
            constraints,
            created_at_timestamp,
        )
    }

    /// Generate a forbid policy (used on revocation to override permits).
    pub fn generate_forbid_policy(ticket_id: &str, share_id: &str) -> String {
        generate_forbid_policy_for("Kinhive::Ticket", ticket_id, share_id)
    }

    // ── Entitlement policy helpers ───────────────────────────────────────

    /// Generate Cedar permit policy for an entitlement.
    pub fn generate_entitlement_permit_policy(
        entitlement_id: &str,
        share_id: &str,
        constraints: &TicketConstraints,
        created_at_timestamp: i64,
    ) -> String {
        generate_permit_policy_for(
            "Kinhive::Entitlement",
            entitlement_id,
            share_id,
            constraints,
            created_at_timestamp,
        )
    }

    /// Generate a forbid policy for entitlement revocation.
    pub fn generate_entitlement_forbid_policy(entitlement_id: &str, share_id: &str) -> String {
        generate_forbid_policy_for("Kinhive::Entitlement", entitlement_id, share_id)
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
        self.evaluate_join_for(
            "Kinhive::Entitlement",
            entitlement_id,
            share_id,
            cedar_policy_text,
            ctx,
        )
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
        self.evaluate_join_for(
            "Kinhive::Ticket",
            ticket_id,
            share_id,
            cedar_policy_text,
            ctx,
        )
    }

    fn evaluate_join_for(
        &self,
        principal_type: &str,
        principal_id: &str,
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
        let principal = match build_entity_uid(principal_type, principal_id) {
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

fn escape_entity_id(id: &str) -> String {
    EntityId::new(id).escaped().to_string()
}

fn expiry_timestamp(created_at_timestamp: i64, duration_secs: u64) -> i64 {
    (i128::from(created_at_timestamp) + i128::from(duration_secs))
        .clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
}

fn build_when_condition(constraints: &TicketConstraints, created_at_timestamp: i64) -> String {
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
                let expiry_ts = expiry_timestamp(created_at_timestamp, *duration_secs);
                when_clauses.push(format!("context.currentTimestamp < {expiry_ts}"));
            }
            #[allow(unreachable_patterns)]
            _ => {
                // Unknown constraint type — skip for forward compat.
            }
        }
    }

    if when_clauses.is_empty() {
        String::new()
    } else {
        format!("\nwhen {{ {} }}", when_clauses.join(" && "))
    }
}

fn generate_permit_policy_for(
    principal_type: &str,
    principal_id: &str,
    share_id: &str,
    constraints: &TicketConstraints,
    created_at_timestamp: i64,
) -> String {
    let escaped_principal = escape_entity_id(principal_id);
    let escaped_share = escape_entity_id(share_id);
    let condition = build_when_condition(constraints, created_at_timestamp);

    format!(
        r#"permit(
  principal == {principal_type}::"{escaped_principal}",
  action == Kinhive::Action::"Join",
  resource == Kinhive::Share::"{escaped_share}"
){condition};"#
    )
}

fn generate_forbid_policy_for(principal_type: &str, principal_id: &str, share_id: &str) -> String {
    let escaped_principal = escape_entity_id(principal_id);
    let escaped_share = escape_entity_id(share_id);

    format!(
        r#"forbid(
  principal == {principal_type}::"{escaped_principal}",
  action == Kinhive::Action::"Join",
  resource == Kinhive::Share::"{escaped_share}"
);"#
    )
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
    use crate::ticket_policy::{
        constraints_display_label, constraints_to_json, default_constraints, parse_constraints,
    };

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

    #[test]
    fn test_special_character_entity_ids_roundtrip_and_forbid() {
        use std::str::FromStr;

        let engine = TicketPolicyEngine::new().unwrap();
        let special_ids = [
            "foo\"bar",
            "foo\\bar",
            "trailing\\",
            "line\nbreak\rcarriage\ttab",
            "it's",
            "nul\0byte",
            "share-é-🚀",
            "\"\\\n\r\t'\0é",
        ];
        let ctx = JoinContext {
            current_timestamp: 100,
            use_count: 0,
        };

        for id in special_ids {
            let share = format!("share-{id}");

            // Ticket permit + forbid
            let permit = TicketPolicyEngine::generate_permit_policy(id, &share, &vec![], 0);
            let parsed = PolicySet::from_str(&permit)
                .unwrap_or_else(|e| panic!("failed to parse ticket permit for {id:?}: {e}"));
            assert_eq!(parsed.policies().count(), 1);
            assert!(
                engine.evaluate_join(id, &share, &permit, &ctx).allowed,
                "exact ticket & share IDs must match for {id:?}"
            );
            assert!(
                !engine
                    .evaluate_join(&format!("{id}-other"), &share, &permit, &ctx)
                    .allowed,
                "mismatched ticket ID must deny for {id:?}"
            );

            let forbid = TicketPolicyEngine::generate_forbid_policy(id, &share);
            let combined = format!("{permit}\n{forbid}");
            assert_eq!(
                PolicySet::from_str(&combined).unwrap().policies().count(),
                2
            );
            assert!(
                !engine.evaluate_join(id, &share, &combined, &ctx).allowed,
                "escaped ticket forbid must override permit for {id:?}"
            );

            // Entitlement permit + forbid
            let ent_permit =
                TicketPolicyEngine::generate_entitlement_permit_policy(id, &share, &vec![], 0);
            let ent_parsed = PolicySet::from_str(&ent_permit)
                .unwrap_or_else(|e| panic!("failed to parse entitlement permit for {id:?}: {e}"));
            assert_eq!(ent_parsed.policies().count(), 1);
            assert!(
                engine
                    .evaluate_entitlement_join(id, &share, &ent_permit, &ctx)
                    .allowed,
                "exact entitlement & share IDs must match for {id:?}"
            );
            assert!(
                !engine
                    .evaluate_entitlement_join(id, &format!("{share}-other"), &ent_permit, &ctx)
                    .allowed,
                "mismatched share ID must deny for {id:?}"
            );

            let ent_forbid = TicketPolicyEngine::generate_entitlement_forbid_policy(id, &share);
            let ent_combined = format!("{ent_permit}\n{ent_forbid}");
            assert_eq!(
                PolicySet::from_str(&ent_combined)
                    .unwrap()
                    .policies()
                    .count(),
                2
            );
            assert!(
                !engine
                    .evaluate_entitlement_join(id, &share, &ent_combined, &ctx)
                    .allowed,
                "escaped entitlement forbid must override permit for {id:?}"
            );
        }
    }

    #[test]
    fn test_entity_id_policy_injection_is_neutralized() {
        use std::str::FromStr;

        let engine = TicketPolicyEngine::new().unwrap();
        let payloads = [
            r#"" || true) when { true }; permit(principal, action, resource); //"#,
            r#""); permit(principal, action, resource); //"#,
            r#"t-1", action == Kinhive::Action::"Join", resource == Kinhive::Share::"s-1"); permit(principal, action, resource); //"#,
            r#"t\"); permit(principal, action, resource); //"#,
        ];
        let constraints = vec![TicketConstraint::single_use()];
        let fresh_ctx = JoinContext {
            current_timestamp: 100,
            use_count: 0,
        };
        let exhausted_ctx = JoinContext {
            current_timestamp: 100,
            use_count: 1,
        };

        for payload in payloads {
            // 1. Malicious ticket_id
            let ticket_policy =
                TicketPolicyEngine::generate_permit_policy(payload, "legit-share", &constraints, 0);
            let parsed = PolicySet::from_str(&ticket_policy)
                .unwrap_or_else(|e| panic!("policy must parse cleanly: {e}\n{ticket_policy}"));
            assert_eq!(
                parsed.policies().count(),
                1,
                "injection payload must not add extra policies"
            );
            assert!(
                !engine
                    .evaluate_join("legit-ticket", "legit-share", &ticket_policy, &fresh_ctx)
                    .allowed,
                "unrelated ticket must be denied"
            );
            assert!(
                engine
                    .evaluate_join(payload, "legit-share", &ticket_policy, &fresh_ctx)
                    .allowed,
                "exact malicious ID still matches its own policy when within constraints"
            );
            assert!(
                !engine
                    .evaluate_join(payload, "legit-share", &ticket_policy, &exhausted_ctx)
                    .allowed,
                "when clause (MaxUses) must still be enforced for malicious ticket ID"
            );

            // 2. Malicious share_id on ticket permit & forbid
            let share_policy = TicketPolicyEngine::generate_permit_policy(
                "legit-ticket",
                payload,
                &constraints,
                0,
            );
            assert_eq!(
                PolicySet::from_str(&share_policy)
                    .unwrap()
                    .policies()
                    .count(),
                1
            );
            assert!(
                !engine
                    .evaluate_join("legit-ticket", "legit-share", &share_policy, &fresh_ctx)
                    .allowed
            );
            assert!(
                !engine
                    .evaluate_join("legit-ticket", payload, &share_policy, &exhausted_ctx)
                    .allowed
            );

            // 3. Malicious entitlement_id and share_id on entitlement policies
            let ent_policy = TicketPolicyEngine::generate_entitlement_permit_policy(
                payload,
                payload,
                &constraints,
                0,
            );
            assert_eq!(
                PolicySet::from_str(&ent_policy).unwrap().policies().count(),
                1
            );
            assert!(
                !engine
                    .evaluate_entitlement_join("legit-ent", "legit-share", &ent_policy, &fresh_ctx)
                    .allowed
            );
            assert!(
                !engine
                    .evaluate_entitlement_join(payload, payload, &ent_policy, &exhausted_ctx)
                    .allowed
            );

            let ent_forbid =
                TicketPolicyEngine::generate_entitlement_forbid_policy(payload, payload);
            let combined = format!("{ent_policy}\n{ent_forbid}");
            assert_eq!(
                PolicySet::from_str(&combined).unwrap().policies().count(),
                2
            );
            assert!(
                !engine
                    .evaluate_entitlement_join(payload, payload, &combined, &fresh_ctx)
                    .allowed
            );
        }
    }

    #[test]
    fn test_expires_after_overflow_clamps_without_panic_or_wrap() {
        use std::str::FromStr;

        let engine = TicketPolicyEngine::new().unwrap();
        let created_at = 1_700_000_000_i64;
        let overflow_durations = [
            u64::MAX,
            (i64::MAX as u64) + 1,
            i64::MAX as u64,
            (i64::MAX - created_at) as u64 + 1,
        ];

        for duration_secs in overflow_durations {
            let constraints = vec![TicketConstraint::ExpiresAfter { duration_secs }];

            let ticket_policy = TicketPolicyEngine::generate_permit_policy(
                "t-overflow",
                "share-o",
                &constraints,
                created_at,
            );
            assert!(
                ticket_policy.contains("context.currentTimestamp < 9223372036854775807"),
                "expected clamped i64::MAX ceiling for duration {duration_secs}, got:\n{ticket_policy}"
            );
            assert_eq!(
                PolicySet::from_str(&ticket_policy)
                    .unwrap()
                    .policies()
                    .count(),
                1
            );

            let ctx = JoinContext {
                current_timestamp: created_at + 1000,
                use_count: 0,
            };
            assert!(
                engine
                    .evaluate_join("t-overflow", "share-o", &ticket_policy, &ctx)
                    .allowed,
                "overflowing duration {duration_secs} must not wrap negative and deny valid joins"
            );

            let ent_policy = TicketPolicyEngine::generate_entitlement_permit_policy(
                "e-overflow",
                "share-o",
                &constraints,
                created_at,
            );
            assert!(
                ent_policy.contains("context.currentTimestamp < 9223372036854775807"),
                "expected clamped i64::MAX ceiling for entitlement duration {duration_secs}"
            );
            assert!(
                engine
                    .evaluate_entitlement_validity(
                        "e-overflow",
                        "share-o",
                        &ent_policy,
                        created_at + 1000
                    )
                    .allowed
            );
        }
    }
}
