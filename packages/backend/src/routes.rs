//! HTTP route table and the OpenAPI document.

use std::sync::Arc;

use axum::Router;
use axum::routing::{delete, get, post};
use utoipa::OpenApi;

use crate::AppState;
use crate::activity;
use crate::activity::{ActivityEvent, ActivityEventKind, activity_list};
use crate::api_types::*;
use crate::domain;
use crate::handlers;
use crate::handlers::entitlements::{entitlement_revoke, entitlements_list};
use crate::handlers::invites::{invite_create, invite_list, invite_redeem};
use crate::handlers::meta::{content_providers_list, mounts_list, node_info, openapi_json};
use crate::handlers::mirror_paths::{share_free_path, share_freed, share_restore_path};
use crate::handlers::shares::{
    conflict_resolve, conflict_resolve_all, share_available, share_compat, share_conflicts,
    share_create, share_remove, share_sync_progress, shares_list, validate_path,
};
use crate::handlers::tickets::{
    issued_tickets_list, joined_tickets_list, ticket_revoke, ticket_update_constraints,
};
use crate::handlers::trust::{
    trust_discoverable, trust_grant, trust_grants_list, trust_new_space_default, trust_peers,
    trust_revoke,
};
use crate::mirror_state;
use crate::peer_api;
use crate::peer_api::{
    PeerGrantResponse, PeerGrantUpdateInput, PeerLabelInput, PeerLabelResponse, PeerRevokeInput,
    PeerRevokeResponse, PeerSessionResponse, PeerShareRevokeInput, ShareCapability,
    SharePeerResponse, peer_grant_update, peer_label, peer_revoke, peer_share_revoke, peers_list,
    share_peers,
};
use crate::services;
use crate::store;
use crate::ticket_policy::{TicketConstraint, TicketStatus};

#[derive(OpenApi)]
#[openapi(
    modifiers(&SecurityAddon),
    security(("adminToken" = [])),
    paths(
        handlers::meta::openapi_json,
        handlers::meta::node_info,
        handlers::meta::mounts_list,
        handlers::meta::content_providers_list,
        activity::activity_list,
        peer_api::peers_list,
        peer_api::peer_revoke,
        peer_api::peer_label,
        peer_api::share_peers,
        peer_api::peer_grant_update,
        peer_api::peer_share_revoke,
        handlers::shares::shares_list,
        handlers::tickets::issued_tickets_list,
        handlers::tickets::joined_tickets_list,
        handlers::tickets::ticket_revoke,
        handlers::tickets::ticket_update_constraints,
        handlers::entitlements::entitlements_list,
        handlers::entitlements::entitlement_revoke,
        handlers::shares::share_create,
        handlers::shares::validate_path,
        handlers::shares::share_remove,
        handlers::shares::share_sync_progress,
        handlers::shares::share_conflicts,
        handlers::shares::share_available,
        handlers::shares::share_compat,
        handlers::selection::share_selection,
        handlers::selection::share_selection_update,
        handlers::mirror_paths::share_free_path,
        handlers::mirror_paths::share_restore_path,
        handlers::mirror_paths::share_freed,
        handlers::shares::conflict_resolve,
        handlers::shares::conflict_resolve_all,
        handlers::invites::invite_create,
        handlers::invites::invite_list,
        handlers::invites::invite_redeem,
        handlers::trust::trust_grant,
        handlers::trust::trust_revoke,
        handlers::trust::trust_grants_list,
        handlers::trust::trust_peers,
        handlers::trust::trust_discoverable,
        handlers::trust::trust_new_space_default,
        handlers::admin::compact_now,
        handlers::admin::prune_invites_now,
        handlers::diagnostics::diagnostics_bundle,
        handlers::diagnostics::client_event
    ),
    components(schemas(
        NodeAddrResponse,
        NodeInfoResponse,
        BuildStampResponse,
        store::diagnostics::ClientEventInput,
        store::diagnostics::ClientEventRecord,
        MountInfoResponse,
        ActivityEvent,
        ActivityEventKind,
        PeerSessionResponse,
        PeerRevokeInput,
        PeerRevokeResponse,
        PeerLabelInput,
        PeerLabelResponse,
        PeerGrantUpdateInput,
        PeerGrantResponse,
        PeerShareRevokeInput,
        ShareCapability,
        SharePeerResponse,
        IssuedTicketRecord,
        JoinedTicketRecord,
        TicketRevokeInput,
        TicketConstraintUpdateInput,
        EntitlementRecord,
        EntitlementRevokeInput,
        EntitlementListQuery,
        Share,
        ShareCreateInput,
        ValidatePathInput,
        ValidatePathResponse,
        ShareRemoveInput,
        ShareSyncProgressResponse,
        SyncConflictRecord,
        CompatEntryRecord,
        AvailableEntryRecord,
        SelectionRuleRecord,
        ShareSelectionResponse,
        ManifestPathRecord,
        ShareSelectionUpdateInput,
        ShareSelectionUpdateResponse,
        FreedEntryRecord,
        ShareFreePathInput,
        ShareFreePathResponse,
        ShareRestorePathResponse,
        crate::sync::NameMappingReason,
        ConflictResolveInput,
        ConflictResolveResponse,
        ConflictResolveStrategy,
        BulkConflictResolveInput,
        BulkConflictResolveResponse,
        SyncPhase,
        PathPurpose,
        mirror_state::ConflictKind,
        InviteCreateInput,
        InviteCreateResponse,
        InviteListItem,
        InviteRedeemInput,
        TicketConstraint,
        TicketStatus,
        ErrorResponse,
        store::content_provider_registry::ProviderStats,
        handlers::trust::TrustGrantInput,
        handlers::trust::TrustRevokeInput,
        handlers::trust::TrustNewSpaceDefaultInput,
        handlers::trust::TrustGrantResponse,
        handlers::trust::TrustRevokeResponse,
        handlers::trust::TrustNewSpaceDefaultResponse,
        services::trust_service::OutgoingTrustGrant,
        services::trust_service::PeerTrustEdge,
        services::trust_service::PeerTrustSummary,
        services::trust_service::DiscoverableEntry,
        domain::trust_reducer::TrustCaps,
        store::event_store::CompactionStats,
        store::event_store::InvitePruneStats
    )),
    tags(
        (name = "api", description = "Kinhive backend HTTP API")
    )
)]
pub(crate) struct ApiDoc;

/// Declares the bearer-token scheme that gates every documented route.
pub(crate) struct SecurityAddon;

impl utoipa::Modify for SecurityAddon {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        if let Some(components) = openapi.components.as_mut() {
            components.add_security_scheme(
                "adminToken",
                utoipa::openapi::security::SecurityScheme::Http(
                    utoipa::openapi::security::HttpBuilder::new()
                        .scheme(utoipa::openapi::security::HttpAuthScheme::Bearer)
                        .bearer_format("opaque")
                        .build(),
                ),
            );
        }
    }
}

/// Build the Axum router for the HTTP API over an existing state.
///
/// The app factory wraps the result in the admin-token layer; a caller that
/// already holds an [`AppState`] gets the same route table this way.
pub fn build_router(state: Arc<AppState>) -> Router {
    let middleware_state = state.clone();
    Router::new()
        .route("/api/openapi.json", get(openapi_json))
        .route("/api/nodeInfo", get(node_info))
        .route("/api/mounts", get(mounts_list))
        .route("/api/contentProviders", get(content_providers_list))
        .route("/api/activity", get(activity_list))
        .route("/api/peers", get(peers_list))
        .route("/api/peers/revoke", post(peer_revoke))
        .route("/api/peers/label", post(peer_label))
        .route("/api/peers/grant", post(peer_grant_update))
        .route("/api/peers/revokeShare", post(peer_share_revoke))
        .route("/api/sharePeers", get(share_peers))
        .route("/api/sharesList", get(shares_list))
        .route("/api/tickets/issued", get(issued_tickets_list))
        .route("/api/tickets/joined", get(joined_tickets_list))
        .route("/api/tickets/revoke", post(ticket_revoke))
        .route("/api/tickets/constraints", post(ticket_update_constraints))
        .route("/api/entitlements", get(entitlements_list))
        .route("/api/entitlements/revoke", post(entitlement_revoke))
        .route("/api/shareCreate", post(share_create))
        .route("/api/validatePath", post(validate_path))
        .route("/api/shareRemove", post(share_remove))
        .route("/api/shareSyncProgress", get(share_sync_progress))
        .route("/api/shareConflicts", get(share_conflicts))
        .route("/api/shares/{id}/available", get(share_available))
        .route("/api/shares/{id}/freed", get(share_freed))
        .route("/api/shareFreePath", post(share_free_path))
        .route("/api/shareRestorePath", post(share_restore_path))
        .route("/api/shares/{id}/compat", get(share_compat))
        .route(
            "/api/shares/{id}/selection",
            get(handlers::selection::share_selection)
                .put(handlers::selection::share_selection_update),
        )
        .route("/api/conflicts/resolve", post(conflict_resolve))
        .route("/api/conflicts/resolve-all", post(conflict_resolve_all))
        .route("/api/invites/create", post(invite_create))
        .route("/api/invites/list", get(invite_list))
        .route("/api/invites/redeem", post(invite_redeem))
        .route("/api/trust/grant", post(trust_grant))
        .route("/api/trust/grant", delete(trust_revoke))
        .route("/api/trust/grants", get(trust_grants_list))
        .route("/api/trust/peers", get(trust_peers))
        .route("/api/trust/discoverable", get(trust_discoverable))
        .route(
            "/api/trust/new-space-default",
            post(trust_new_space_default),
        )
        .route("/api/admin/compact", post(handlers::admin::compact_now))
        .route(
            "/api/admin/prune-invites",
            post(handlers::admin::prune_invites_now),
        )
        .route(
            "/api/diagnostics/bundle",
            get(handlers::diagnostics::diagnostics_bundle),
        )
        .route(
            "/api/diagnostics/client-event",
            post(handlers::diagnostics::client_event).layer(axum::extract::DefaultBodyLimit::max(
                handlers::diagnostics::CLIENT_EVENT_MAX_BYTES,
            )),
        )
        .layer(axum::middleware::from_fn(
            move |request: axum::extract::Request, next: axum::middleware::Next| {
                let state = middleware_state.clone();
                async move {
                    state.compaction_tracker.touch_api();
                    next.run(request).await
                }
            },
        ))
        .with_state(state)
}
