//! Ticket issuance: constraint resolution, entitlement batches and pending-ticket extension.

use std::str::FromStr;

use crate::AppState;
use crate::activity::ActivityEventKind;
use crate::error::AppError;
use crate::store::event_emitter::emit_strict;
use crate::store::event_emitter::ticket_event;
use crate::ticket_policy::TicketStatus;
use crate::ticket_store::StoredIssuedTicket;

/// Result of issuing a ticket for a share.
pub struct IssuedTicket {
    pub ticket_id: String,
    pub ticket_string: String,
    pub created_at: String,
    pub expires_at: Option<String>,
    /// Deadline for redeeming the invite issued with this call.
    pub link_expires_at: Option<String>,
    pub constraints: Vec<crate::ticket_policy::TicketConstraint>,
    pub constraints_label: String,
    pub entitlements: Vec<crate::entitlement_store::StoredEntitlement>,
}

/// Create a batch of entitlement records for a ticket.
fn create_entitlement_batch(
    ticket_id: &str,
    share_id: &str,
    count: u32,
    constraints: &[crate::ticket_policy::TicketConstraint],
    expires_at: &Option<String>,
    link_expires_at: Option<&str>,
    created_at: &str,
) -> Vec<crate::entitlement_store::StoredEntitlement> {
    use crate::ticket_policy::{TicketConstraint, TicketPolicyEngine};

    let created_ts = chrono::DateTime::parse_from_rfc3339(created_at)
        .map(|dt| dt.timestamp())
        .unwrap_or(0);

    let count = count.max(1) as usize;
    let max_uses = constraints
        .iter()
        .find_map(|c| match c {
            TicketConstraint::MaxUses { max } => Some(*max),
            #[allow(unreachable_patterns)]
            _ => None,
        })
        .unwrap_or(1);
    let constraints_vec: Vec<_> = constraints.to_vec();

    (0..count)
        .map(|_| {
            let ent_id = uuid::Uuid::new_v4().to_string();
            let cedar = TicketPolicyEngine::generate_entitlement_permit_policy(
                &ent_id,
                share_id,
                &constraints_vec,
                created_ts,
            );
            crate::entitlement_store::StoredEntitlement {
                entitlement_id: ent_id,
                issued_ticket_id: ticket_id.to_string(),
                grantee_node_id: None,
                status: TicketStatus::Pending,
                max_uses,
                use_count: 0,
                expires_at: expires_at.clone(),
                link_expires_at: link_expires_at.map(str::to_string),
                created_at: created_at.to_string(),
                cedar_policy: Some(cedar),
                expiry_cascade_done: false,
            }
        })
        .collect()
}

/// Issue a share ticket: generate iroh ticket, Cedar policy, and entitlement records.
pub async fn issue_ticket(
    state: &AppState,
    share_id: &str,
    mode: &str,
    expires_at: Option<String>,
    constraints: Option<Vec<crate::ticket_policy::TicketConstraint>>,
    entitlement_count: u32,
    link_ttl_secs: Option<i64>,
) -> Result<IssuedTicket, AppError> {
    use crate::ticket_policy::{
        TicketPolicyEngine, constraints_display_label, default_constraints,
    };

    let created_at = chrono::Utc::now().to_rfc3339();
    let created_ts = chrono::DateTime::parse_from_rfc3339(&created_at)
        .map(|dt| dt.timestamp())
        .unwrap_or(0);
    let constraints = constraints.unwrap_or_else(default_constraints);
    // The link deadline is decided before anything is written: a missing TTL
    // or a link that would outlive its access rejects the whole request.
    let (link_expires_at, link_deadline) =
        crate::services::invite_service::link_deadline(created_ts, link_ttl_secs)?;
    crate::services::invite_service::ensure_link_within_access(
        link_deadline,
        crate::services::invite_service::access_deadline(
            expires_at.as_deref(),
            &constraints,
            created_ts,
        ),
    )?;

    let space_id = crate::domain::space::SpaceId::from_str(share_id)
        .map_err(|_| AppError::bad_request("invalid share id"))?;

    let ticket_str = if state.space_v2.is_v2(share_id).await {
        // An owned v2 Space has no `iroh-docs` namespace: its invite carries
        // `K`, the owner's address and the claim token, and no `DocTicket`.
        if mode == "Write" {
            return Err(AppError::bad_request(
                "a v2 owned space refuses write invites",
            ));
        }
        crate::services::space_v2::v2_ticket_string(share_id)
    } else {
        let doc = state
            .docs
            .open(crate::doc_keys::namespace_from_space_id(space_id))
            .await
            .map_err(|e| {
                tracing::error!(error = %e, "failed to open doc for ticket generation");
                AppError::bad_request("share not found")
            })?
            .ok_or_else(|| AppError::bad_request("share not found"))?;

        let share_mode = match mode {
            "Write" => iroh_docs::api::protocol::ShareMode::Write,
            _ => iroh_docs::api::protocol::ShareMode::Read,
        };

        let ticket = doc
            .share(
                share_mode,
                iroh_docs::api::protocol::AddrInfoOptions::RelayAndAddresses,
            )
            .await
            .map_err(|e| {
                tracing::error!(error = %e, "failed to generate ticket");
                AppError::internal("failed to generate ticket")
            })?;
        ticket.to_string()
    };

    let ticket_id = crate::ticket_store::next_ticket_id(state);
    let cedar_policy =
        TicketPolicyEngine::generate_permit_policy(&ticket_id, share_id, &constraints, created_ts);
    let constraints_label = constraints_display_label(&constraints);

    let existing_ticket = state
        .ticket_store
        .list_projected_issued_tickets()
        .await
        .ok()
        .and_then(|tickets| {
            tickets.into_iter().find(|existing| {
                existing.ticket == ticket_str
                    || (existing.share_id == share_id && existing.mode == mode)
            })
        });
    if let Some(existing) = existing_ticket {
        if matches!(existing.status, TicketStatus::Revoked) {
            return Err(AppError::conflict(
                "cannot issue new link: the underlying ticket is revoked — \
                 create a new share to generate a fresh ticket"
                    .to_string(),
            ));
        }

        if matches!(existing.status, TicketStatus::Pending) {
            let ticket_created_ts = chrono::DateTime::parse_from_rfc3339(&existing.created_at)
                .map(|dt| dt.timestamp())
                .unwrap_or(0);
            let access = crate::services::invite_service::access_deadline(
                existing.expires_at.as_deref(),
                &existing.constraints,
                ticket_created_ts,
            );
            // An elapsed window is re-issued, not extended: extend anchors new
            // links at the dead window and would reject every request.
            if !access.is_some_and(|deadline| deadline <= chrono::Utc::now()) {
                return extend_pending_ticket(
                    state,
                    &existing,
                    entitlement_count,
                    &constraints,
                    &created_at,
                    access,
                    link_expires_at.as_str(),
                )
                .await;
            }
        }

        let count = entitlement_count.max(1);
        let new_entitlements = create_entitlement_batch(
            &existing.id,
            share_id,
            count,
            &constraints,
            &expires_at,
            Some(link_expires_at.as_str()),
            &created_at,
        );

        let mut events = vec![ticket_event(
            &existing.id,
            crate::domain::ticket_reducer::TicketEvent::ReIssued {
                additional_entitlements: count as u64,
                window: Some(crate::domain::ticket_reducer::TicketWindow {
                    created_at: created_at.clone(),
                    expires_at: expires_at.clone(),
                    constraints: constraints.clone(),
                }),
            },
        )];
        for ent in &new_entitlements {
            events.push(ticket_event(
                &existing.id,
                crate::domain::ticket_reducer::TicketEvent::EntitlementCreated {
                    entitlement_id: ent.entitlement_id.clone(),
                    max_uses: ent.max_uses,
                    link_expires_at: ent.link_expires_at.clone(),
                },
            ));
        }
        emit_strict(&state.ticket_store, &events)
            .await
            .map_err(|e| AppError::internal(format!("failed to store re-issue events: {e}")))?;

        // Wake the enforcement task if this ticket has a deadline.
        if expires_at.is_some() {
            state.expiry_notify.notify_one();
        }

        state
            .record_activity(
                ActivityEventKind::TicketIssued,
                format!("Re-issued {mode} ticket for share {share_id} ({count} new entitlements)"),
                Some(share_id.to_owned()),
                None,
                Some(existing.id.clone()),
            )
            .await;

        return Ok(IssuedTicket {
            ticket_id: existing.id,
            ticket_string: existing.ticket,
            created_at,
            expires_at,
            link_expires_at: Some(link_expires_at),
            constraints,
            constraints_label,
            entitlements: new_entitlements,
        });
    }

    let stored = StoredIssuedTicket {
        id: ticket_id.clone(),
        share_id: share_id.to_owned(),
        mode: mode.to_owned(),
        ticket: ticket_str.clone(),
        status: TicketStatus::Pending,
        created_at: created_at.clone(),
        expires_at: expires_at.clone(),
        link_expires_at: Some(link_expires_at.clone()),
        use_count: 0,
        constraints: constraints.clone(),
        cedar_policy: Some(cedar_policy),
    };

    let count = entitlement_count.max(1);
    let entitlements = create_entitlement_batch(
        &stored.id,
        share_id,
        count,
        &constraints,
        &expires_at,
        Some(link_expires_at.as_str()),
        &stored.created_at,
    );

    let max_uses_per = constraints
        .iter()
        .find_map(|constraint| match constraint {
            crate::ticket_policy::TicketConstraint::MaxUses { max } => Some(*max),
            #[allow(unreachable_patterns)]
            _ => None,
        })
        .unwrap_or(1);

    let mut events = vec![ticket_event(
        &stored.id,
        crate::domain::ticket_reducer::TicketEvent::Issued {
            ticket_id: stored.id.clone(),
            share_id: share_id.to_owned(),
            mode: mode.to_owned(),
            ticket: ticket_str.clone(),
            created_at: stored.created_at.clone(),
            expires_at: expires_at.clone(),
            link_expires_at: stored.link_expires_at.clone(),
            constraints: constraints.clone(),
            cedar_policy: stored.cedar_policy.clone(),
            entitlement_count: count as u64,
            max_uses_per_entitlement: max_uses_per,
        },
    )];
    for ent in &entitlements {
        events.push(ticket_event(
            &stored.id,
            crate::domain::ticket_reducer::TicketEvent::EntitlementCreated {
                entitlement_id: ent.entitlement_id.clone(),
                max_uses: ent.max_uses,
                link_expires_at: ent.link_expires_at.clone(),
            },
        ));
    }
    emit_strict(&state.ticket_store, &events)
        .await
        .map_err(|e| AppError::internal(format!("failed to store issued ticket events: {e}")))?;

    // Wake the enforcement task if this ticket has a deadline.
    if expires_at.is_some() {
        state.expiry_notify.notify_one();
    }

    state
        .record_activity(
            ActivityEventKind::TicketIssued,
            format!("Issued {mode} ticket for share {share_id}"),
            Some(share_id.to_owned()),
            None,
            Some(stored.id.clone()),
        )
        .await;

    Ok(IssuedTicket {
        ticket_id: stored.id,
        ticket_string: ticket_str,
        created_at: stored.created_at,
        expires_at,
        link_expires_at: stored.link_expires_at,
        constraints,
        constraints_label,
        entitlements,
    })
}

/// Allocate a fresh entitlement on an existing `Pending` ticket.
///
/// The ticket string is deterministic per doc+mode+node, so a Space keeps one
/// `Pending` ticket across calls while every call owns its own link: an
/// entitlement is bound to its claimant for good, never recycled. The ticket's
/// claim ceiling follows its entitlements — the claim gate judges it against the
/// number of consumer bindings — so it is raised to cover every claimable link.
async fn extend_pending_ticket(
    state: &AppState,
    existing: &StoredIssuedTicket,
    entitlement_count: u32,
    constraints: &[crate::ticket_policy::TicketConstraint],
    created_at: &str,
    access: Option<chrono::DateTime<chrono::Utc>>,
    link_expires_at: &str,
) -> Result<IssuedTicket, AppError> {
    use crate::domain::ticket_reducer::TicketEvent;

    // The new entitlement inherits the ticket's access deadline, so that is the
    // access the link has to fit inside — not the window the request asked for.
    let link_deadline = chrono::DateTime::parse_from_rfc3339(link_expires_at)
        .map(|deadline| deadline.with_timezone(&chrono::Utc))
        .map_err(|_| AppError::internal("invalid link deadline"))?;
    crate::services::invite_service::ensure_link_within_access(link_deadline, access)?;

    let outstanding = state
        .ticket_store
        .projected_entitlements_for_ticket(&existing.id)
        .await
        .map_err(|e| AppError::internal(format!("failed to load ticket entitlements: {e}")))?
        .into_iter()
        .filter(|entitlement| matches!(entitlement.status, TicketStatus::Pending))
        .count();
    let bound_consumers = state
        .ticket_store
        .projected_consumer_bindings(&existing.id)
        .await
        .map_err(|e| AppError::internal(format!("failed to load ticket consumer bindings: {e}")))?
        .len();

    let count = entitlement_count.max(1);
    // A link never outlives its ticket: the ticket's window is the only expiry
    // the projection can rebuild for a new entitlement.
    let entitlements = create_entitlement_batch(
        &existing.id,
        &existing.share_id,
        count,
        constraints,
        &existing.expires_at,
        Some(link_expires_at),
        created_at,
    );

    let mut effective_constraints = existing.constraints.clone();
    let mut events = Vec::new();
    let claimable = (bound_consumers as u64)
        .saturating_add(outstanding as u64)
        .saturating_add(count as u64);
    if crate::ticket_policy::max_uses_of(&effective_constraints).is_none_or(|max| claimable > max) {
        crate::ticket_policy::set_max_uses(&mut effective_constraints, claimable);
        events.push(ticket_event(
            &existing.id,
            TicketEvent::ConstraintsUpdated {
                new_max_uses: Some(claimable),
                constraints: None,
            },
        ));
    }
    for entitlement in &entitlements {
        events.push(ticket_event(
            &existing.id,
            TicketEvent::EntitlementCreated {
                entitlement_id: entitlement.entitlement_id.clone(),
                max_uses: entitlement.max_uses,
                link_expires_at: entitlement.link_expires_at.clone(),
            },
        ));
    }
    emit_strict(&state.ticket_store, &events)
        .await
        .map_err(|e| AppError::internal(format!("failed to store issued ticket events: {e}")))?;

    state
        .record_activity(
            ActivityEventKind::TicketIssued,
            format!(
                "Issued {} ticket for share {} ({count} new entitlements)",
                existing.mode, existing.share_id
            ),
            Some(existing.share_id.clone()),
            None,
            Some(existing.id.clone()),
        )
        .await;

    Ok(IssuedTicket {
        ticket_id: existing.id.clone(),
        ticket_string: existing.ticket.clone(),
        created_at: created_at.to_string(),
        expires_at: existing.expires_at.clone(),
        link_expires_at: Some(link_expires_at.to_string()),
        constraints_label: crate::ticket_policy::constraints_display_label(&effective_constraints),
        constraints: effective_constraints,
        entitlements,
    })
}
