//! Invite service: business logic for creating and redeeming Space Invites.
//!
//! A Space Invite wraps a ticket + entitlement into a compact shareable string,
//! decoupling the user-facing sharing model from iroh DocTicket internals.
//!
//! Spec: specs/authorization.md § "Directional Trust Model"

use std::str::FromStr;
use std::sync::Arc;

use chrono::{DateTime, Utc};

use crate::AppState;
use crate::api_types::Share;
use crate::domain::space_invite::{InviteSource, SpaceInvite};
use crate::error::AppError;
use crate::services::share_service;
use crate::ticket_policy::TicketConstraint;

/// Reason returned when a create request carries no usable link lifetime.
pub const LINK_TTL_REQUIRED: &str =
    "linkTtlSecs is required and must be a positive number of seconds";
/// Reason returned when the link would outlive the access it grants.
pub const LINK_OUTLIVES_ACCESS: &str = "invite link cannot outlive the access it grants";
/// Reason returned when an `expires_after` duration overflows valid timestamp bounds.
pub const EXPIRES_AFTER_OVERFLOW: &str =
    "expires_after durationSecs is too large to represent a valid timestamp";

/// Result of creating an invite.
pub struct CreatedInvite {
    /// The compact invite string to share.
    pub invite_string: String,
    /// Edge capability the invite offers its joiner.
    pub edge_capability: crate::domain::edge_reducer::EdgeCapability,
    /// The entitlement ID embedded in this invite.
    pub entitlement_id: String,
    /// RFC 3339 creation timestamp.
    pub created_at: String,
    /// Optional RFC 3339 expiry timestamp of the access the invite grants.
    pub expires_at: Option<String>,
    /// RFC 3339 deadline for redeeming this invite.
    pub link_expires_at: String,
}

/// Deadline for redeeming an invite created at `created_ts`.
pub fn link_deadline(
    created_ts: i64,
    link_ttl_secs: Option<i64>,
) -> Result<(String, DateTime<Utc>), AppError> {
    let Some(ttl) = link_ttl_secs.filter(|ttl| *ttl > 0) else {
        return Err(AppError::bad_request(LINK_TTL_REQUIRED));
    };
    let deadline = created_ts
        .checked_add(ttl)
        .and_then(|ts| DateTime::<Utc>::from_timestamp(ts, 0))
        .ok_or_else(|| AppError::bad_request(LINK_TTL_REQUIRED))?;
    Ok((deadline.to_rfc3339(), deadline))
}

/// Computes the deadline for an `expires_after` constraint anchored at `anchor_ts`.
///
/// Rejects values that exceed `i64::MAX`, overflow `anchor_ts + duration`, or
/// fall outside `chrono::DateTime::<Utc>` bounds (`MIN_UTC..=MAX_UTC`).
pub fn expires_after_deadline(
    anchor_ts: i64,
    duration_secs: u64,
) -> Result<DateTime<Utc>, AppError> {
    i64::try_from(duration_secs)
        .ok()
        .and_then(|secs| anchor_ts.checked_add(secs))
        .and_then(|ts| DateTime::<Utc>::from_timestamp(ts, 0))
        .ok_or_else(|| AppError::bad_request(EXPIRES_AFTER_OVERFLOW))
}

/// Validates every constraint in `constraints` against `anchor_ts`.
pub fn validate_constraints(
    constraints: &[TicketConstraint],
    anchor_ts: i64,
) -> Result<(), AppError> {
    for constraint in constraints {
        if let TicketConstraint::ExpiresAfter { duration_secs } = constraint {
            expires_after_deadline(anchor_ts, *duration_secs)?;
        }
    }
    Ok(())
}

/// Effective access deadline: the earlier of an explicit `expiresAt` and an
/// `expires_after` constraint anchored at `anchor_ts`.
pub fn access_deadline(
    expires_at: Option<&str>,
    constraints: &[TicketConstraint],
    anchor_ts: i64,
) -> Option<DateTime<Utc>> {
    let explicit = expires_at
        .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
        .map(|deadline| deadline.with_timezone(&Utc));
    let from_constraint = constraints
        .iter()
        .filter_map(|constraint| match constraint {
            TicketConstraint::ExpiresAfter { duration_secs } => {
                expires_after_deadline(anchor_ts, *duration_secs).ok()
            }
            _ => None,
        })
        .min();
    match (explicit, from_constraint) {
        (Some(explicit), Some(constraint)) => Some(explicit.min(constraint)),
        (explicit, constraint) => explicit.or(constraint),
    }
}

/// Rejects a link deadline that would outlive the access it grants.
pub fn ensure_link_within_access(
    link: DateTime<Utc>,
    access: Option<DateTime<Utc>>,
) -> Result<(), AppError> {
    if access.is_some_and(|access| link > access) {
        return Err(AppError::bad_request(LINK_OUTLIVES_ACCESS));
    }
    Ok(())
}

/// Create a Space Invite for a given space.
///
/// Internally issues a read-only ticket with a single entitlement, then wraps
/// the space ID, entitlement ID, and our node info into a compact invite string.
pub async fn create_invite(
    state: &Arc<AppState>,
    space_id: &str,
    expires_at: Option<String>,
    constraints: Option<Vec<TicketConstraint>>,
    edge_capability: Option<crate::domain::edge_reducer::EdgeCapability>,
    link_ttl_secs: Option<i64>,
) -> Result<CreatedInvite, AppError> {
    if let Some(ref constraints) = constraints {
        validate_constraints(constraints, chrono::Utc::now().timestamp())?;
    }

    // The transport ticket is always read-mode: a write capability is an
    // app-level edge, never a namespace secret handed to the joiner.
    let edge_capability = edge_capability.unwrap_or_default();
    let v2 = state.space_v2.is_v2(space_id).await;
    if v2 && edge_capability.allows_write() {
        return Err(AppError::bad_request(
            "a v2 owned space refuses write invites",
        ));
    }
    let issued = share_service::issue_ticket(
        state,
        space_id,
        "Read",
        expires_at,
        constraints,
        1,
        link_ttl_secs,
    )
    .await?;

    // Pick the first (and only) entitlement.
    let entitlement = issued
        .entitlements
        .first()
        .ok_or_else(|| AppError::internal("ticket issued with no entitlements"))?;

    // Build source node info from our endpoint.
    let addr = state.endpoint.addr();
    let relay_url = addr.relay_urls().next().map(|u| u.to_string());
    let direct_addresses: Vec<String> = addr.ip_addrs().map(|a| a.to_string()).collect();

    if edge_capability.allows_write() {
        crate::services::reshare_service::offer_reshare_edge(
            state,
            space_id,
            edge_capability,
            Some(entitlement.entitlement_id.clone()),
        )
        .await?;
    }

    let link_expires_at = issued
        .link_expires_at
        .clone()
        .ok_or_else(|| AppError::internal("invite issued without a link deadline"))?;

    let invite = SpaceInvite {
        space_id: space_id.to_string(),
        entitlement_id: entitlement.entitlement_id.clone(),
        edge_capability,
        link_expires_at: Some(link_expires_at.clone()),
        source_nodes: vec![InviteSource {
            node_id: state.our_node_id.clone(),
            relay_url,
            direct_addresses,
        }],
        engine: v2.then(|| "v2".to_owned()),
    };

    Ok(CreatedInvite {
        invite_string: invite.to_string_repr(),
        entitlement_id: entitlement.entitlement_id.clone(),
        created_at: issued.created_at,
        expires_at: issued.expires_at,
        link_expires_at,
        edge_capability,
    })
}

/// Redeem a Space Invite: parse the invite, claim the entitlement remotely,
/// import the document, and join the space.
pub async fn redeem_invite(
    state: &Arc<AppState>,
    invite_string: &str,
    root_path: Option<String>,
) -> Result<Share, AppError> {
    use crate::handlers::join_pipeline::*;

    // 1. Parse the invite string
    let invite = SpaceInvite::from_string_repr(invite_string)?;

    // Check if this is a self-issued invite (source node = us).
    let is_self_join = invite
        .source_nodes
        .iter()
        .any(|src| src.node_id == state.our_node_id);

    // 2. Build EndpointAddr list from invite source nodes
    let nodes: Vec<iroh::EndpointAddr> = invite
        .source_nodes
        .iter()
        .map(|src| {
            let id = iroh::EndpointId::from_str(&src.node_id)
                .map_err(|_| AppError::bad_request("invalid node_id in invite"))?;
            let mut addr = iroh::EndpointAddr::new(id);
            if let Some(ref url) = src.relay_url {
                let relay = url
                    .parse::<iroh::RelayUrl>()
                    .map_err(|_| AppError::bad_request("invalid relay_url in invite"))?;
                addr = addr.with_relay_url(relay);
            }
            let direct: Vec<std::net::SocketAddr> = src
                .direct_addresses
                .iter()
                .filter_map(|a| a.parse().ok())
                .collect();
            for da in direct {
                addr = addr.with_ip_addr(da);
            }
            Ok(addr)
        })
        .collect::<Result<Vec<_>, AppError>>()?;

    if nodes.is_empty() {
        return Err(AppError::bad_request("invite contains no source nodes"));
    }

    if invite.engine.as_deref() == Some("v2") {
        return crate::services::space_v2::holder::join_v2_space(state, &invite, &nodes, root_path)
            .await;
    }

    // 3. Build a DocTicket with Read capability
    let space_id = crate::domain::space::SpaceId::from_str(&invite.space_id)
        .map_err(|_| AppError::bad_request("invalid space_id in invite"))?;
    let capability =
        iroh_docs::Capability::Read(crate::doc_keys::namespace_from_space_id(space_id));
    let ticket = iroh_docs::DocTicket::new(capability, nodes);
    let ticket_str = ticket.to_string();

    // 4. Check if this is a local invite (issued by this node).
    //    If so, validate locally rather than attempting remote ALPN claim.
    let local_ticket =
        validate_local_ticket(state, &invite.space_id, &ticket_str, &invite.entitlement_id).await?;
    let local_entitlement = if let Some(ref lt) = local_ticket {
        // Validate entitlement first (catches cross-ticket mismatches with 403).
        let ent = validate_entitlement(state, &invite.entitlement_id, lt).await?;
        // Then block self-joins for fresh tickets. Rejoins (already_bound) are
        // allowed because they represent a consumer re-joining via the same invite.
        if is_self_join && !lt.already_bound {
            return Err(AppError::bad_request(
                "cannot join your own share (self-join)",
            ));
        }
        Some(ent)
    } else {
        None
    };

    let mut claimed_window: Option<kinhive_protocol::OwnedWindow> = None;
    if local_ticket.is_none() {
        // Reject self-joins on the remote path: if this node is the source,
        // attempting remote ALPN back to ourselves is nonsensical.
        if is_self_join {
            return Err(AppError::bad_request(
                "cannot join your own share (self-join)",
            ));
        }
        // Remote invite: claim entitlement via ALPN protocol
        claimed_window =
            claim_remote_entitlement(state, &ticket, &ticket_str, &invite.entitlement_id).await?;
    }

    // 5. Import ticket + start sync
    let imported = import_and_start_sync(state, ticket).await?;

    // 6. Record peer grants
    record_peer_grants(state, &imported, local_entitlement.as_ref()).await?;

    // The owner mints the grant's cycle-0 window and hands it over on the
    // claim; the holder keeps the same artefact in its own event store.
    if let Some(window) = claimed_window
        && let Err(error) =
            crate::services::window_service::store_holder_window(&state.ticket_store, &window).await
    {
        tracing::warn!(%error, "failed to store the claimed window");
    }

    let imported_space_id = crate::doc_keys::space_id_from_namespace(imported.doc.id());

    // 7. Setup root path + watcher/read-sync
    let root_path = setup_root_path(
        state.clone(),
        imported_space_id,
        imported.capability,
        root_path,
    )
    .await?;

    // 8. Consume local ticket (if applicable)
    let consumed_ticket_id = if let Some(ref lt) = local_ticket {
        consume_local_ticket(state, lt).await?
    } else {
        None
    };

    // 9. Finalize — record joined ticket, activity
    let share = finalize_join(
        state,
        imported_space_id,
        ticket_str,
        root_path,
        imported.capability,
        consumed_ticket_id,
        local_entitlement.as_ref(),
    )
    .await?;

    Ok(share)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CREATED_TS: i64 = 1_700_000_000;

    /// Spec: specs/ticket-lifecycle.md § "Invite Link Lifetime"
    #[test]
    fn link_ttl_is_required_and_positive() {
        for ttl in [None, Some(0)] {
            match link_deadline(CREATED_TS, ttl) {
                Err(AppError::BadRequest(reason)) => assert_eq!(reason, LINK_TTL_REQUIRED),
                other => panic!("expected a bad request for {ttl:?}, got {other:?}"),
            }
        }
    }

    /// Spec: specs/ticket-lifecycle.md § "Invite Link Lifetime"
    #[test]
    fn link_deadline_counts_from_creation() {
        let (deadline, parsed) = link_deadline(CREATED_TS, Some(3600)).expect("valid ttl");
        assert_eq!(
            parsed,
            DateTime::<Utc>::from_timestamp(CREATED_TS + 3600, 0).unwrap()
        );
        assert_eq!(
            DateTime::parse_from_rfc3339(&deadline).unwrap(),
            DateTime::parse_from_rfc3339("2023-11-14T23:13:20+00:00").unwrap()
        );
    }

    /// Spec: specs/ticket-lifecycle.md § "Invite Link Lifetime"
    #[test]
    fn link_may_not_outlive_the_access_it_grants() {
        let access = DateTime::<Utc>::from_timestamp(CREATED_TS + 60, 0).unwrap();
        let later = DateTime::<Utc>::from_timestamp(CREATED_TS + 120, 0).unwrap();

        match ensure_link_within_access(later, Some(access)) {
            Err(AppError::BadRequest(reason)) => assert_eq!(reason, LINK_OUTLIVES_ACCESS),
            other => panic!("expected a bad request, got {other:?}"),
        }
        assert!(ensure_link_within_access(access, Some(access)).is_ok());
        assert!(ensure_link_within_access(later, None).is_ok());
    }

    /// Spec: specs/ticket-lifecycle.md § "Invite Link Lifetime"
    #[test]
    fn access_deadline_takes_the_earlier_clock() {
        let expires_after = [TicketConstraint::ExpiresAfter { duration_secs: 60 }];
        let explicit = DateTime::<Utc>::from_timestamp(CREATED_TS + 3600, 0)
            .unwrap()
            .to_rfc3339();

        assert_eq!(access_deadline(None, &[], CREATED_TS), None);
        assert_eq!(
            access_deadline(Some(&explicit), &expires_after, CREATED_TS),
            DateTime::<Utc>::from_timestamp(CREATED_TS + 60, 0)
        );
        assert_eq!(
            access_deadline(Some(&explicit), &[], CREATED_TS),
            DateTime::<Utc>::from_timestamp(CREATED_TS + 3600, 0)
        );
    }

    #[test]
    fn expires_after_deadline_accepts_valid_durations() {
        assert_eq!(
            expires_after_deadline(CREATED_TS, 0).expect("zero duration"),
            DateTime::<Utc>::from_timestamp(CREATED_TS, 0).unwrap()
        );
        assert_eq!(
            expires_after_deadline(CREATED_TS, 3600).expect("one hour"),
            DateTime::<Utc>::from_timestamp(CREATED_TS + 3600, 0).unwrap()
        );
        let century = 86_400 * 365 * 100;
        assert_eq!(
            expires_after_deadline(CREATED_TS, century).expect("100 years"),
            DateTime::<Utc>::from_timestamp(CREATED_TS + century as i64, 0).unwrap()
        );
    }

    #[test]
    fn expires_after_deadline_rejects_u64_and_i64_overflow() {
        for bad in [u64::MAX, (i64::MAX as u64) + 1, i64::MAX as u64] {
            match expires_after_deadline(CREATED_TS, bad) {
                Err(AppError::BadRequest(reason)) => assert_eq!(reason, EXPIRES_AFTER_OVERFLOW),
                other => panic!("expected bad request for duration {bad}, got {other:?}"),
            }
        }

        let add_boundary = (i64::MAX - CREATED_TS) as u64;
        assert!(matches!(
            expires_after_deadline(CREATED_TS, add_boundary + 1),
            Err(AppError::BadRequest(reason)) if reason == EXPIRES_AFTER_OVERFLOW
        ));
    }

    #[test]
    fn expires_after_deadline_enforces_chrono_datetime_bounds() {
        let max_ts = DateTime::<Utc>::MAX_UTC.timestamp();
        let max_valid_duration = u64::try_from(max_ts - CREATED_TS).unwrap();

        assert_eq!(
            expires_after_deadline(CREATED_TS, max_valid_duration).expect("max valid utc"),
            DateTime::<Utc>::from_timestamp(max_ts, 0).unwrap()
        );

        for over_utc in [max_valid_duration + 1, 10_000_000_000_000] {
            match expires_after_deadline(CREATED_TS, over_utc) {
                Err(AppError::BadRequest(reason)) => assert_eq!(reason, EXPIRES_AFTER_OVERFLOW),
                other => panic!("expected bad request for {over_utc}, got {other:?}"),
            }
        }

        let below_min = DateTime::<Utc>::MIN_UTC.timestamp() - 1;
        assert!(matches!(
            expires_after_deadline(below_min, 0),
            Err(AppError::BadRequest(reason)) if reason == EXPIRES_AFTER_OVERFLOW
        ));
    }

    #[test]
    fn validate_constraints_checks_all_expires_after_entries() {
        let mixed = [
            TicketConstraint::MaxUses { max: u64::MAX },
            TicketConstraint::ExpiresAfter { duration_secs: 60 },
            TicketConstraint::ExpiresAfter {
                duration_secs: u64::MAX,
            },
        ];
        assert!(matches!(
            validate_constraints(&mixed, CREATED_TS),
            Err(AppError::BadRequest(reason)) if reason == EXPIRES_AFTER_OVERFLOW
        ));

        let valid = [
            TicketConstraint::MaxUses { max: u64::MAX },
            TicketConstraint::ExpiresAfter {
                duration_secs: 3600,
            },
        ];
        assert!(validate_constraints(&valid, CREATED_TS).is_ok());
    }

    #[test]
    fn access_deadline_does_not_wrap_or_panic_on_overflow() {
        let explicit = DateTime::<Utc>::from_timestamp(CREATED_TS + 3600, 0)
            .unwrap()
            .to_rfc3339();
        let max_valid = u64::try_from(DateTime::<Utc>::MAX_UTC.timestamp() - CREATED_TS).unwrap();

        assert_eq!(
            access_deadline(
                None,
                &[TicketConstraint::ExpiresAfter {
                    duration_secs: u64::MAX
                }],
                CREATED_TS
            ),
            None
        );
        assert_eq!(
            access_deadline(
                None,
                &[TicketConstraint::ExpiresAfter {
                    duration_secs: i64::MAX as u64
                }],
                CREATED_TS
            ),
            None
        );
        assert_eq!(
            access_deadline(
                Some(&explicit),
                &[TicketConstraint::ExpiresAfter {
                    duration_secs: u64::MAX
                }],
                CREATED_TS
            ),
            DateTime::<Utc>::from_timestamp(CREATED_TS + 3600, 0)
        );
        assert_eq!(
            access_deadline(
                None,
                &[TicketConstraint::ExpiresAfter {
                    duration_secs: max_valid + 1
                }],
                CREATED_TS
            ),
            None
        );
        assert_eq!(
            access_deadline(
                None,
                &[TicketConstraint::ExpiresAfter {
                    duration_secs: max_valid
                }],
                CREATED_TS
            ),
            DateTime::<Utc>::from_timestamp(DateTime::<Utc>::MAX_UTC.timestamp(), 0)
        );
        // Multiple ExpiresAfter constraints: valid earlier wins, overflowing entries ignored.
        assert_eq!(
            access_deadline(
                None,
                &[
                    TicketConstraint::ExpiresAfter {
                        duration_secs: 3600
                    },
                    TicketConstraint::ExpiresAfter { duration_secs: 60 },
                    TicketConstraint::ExpiresAfter {
                        duration_secs: u64::MAX
                    },
                ],
                CREATED_TS
            ),
            DateTime::<Utc>::from_timestamp(CREATED_TS + 60, 0)
        );
    }
}
