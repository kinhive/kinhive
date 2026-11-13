//! Diagnostics for a beta trial: one archive that names the build and carries the
//! state the process already holds, plus the ingest the web client posts its own
//! errors to.
//!
//! The bundle carries no log: the subscriber writes to stdout, so the process
//! cannot read its own history. The operator pairs the archive with
//! `docker compose logs --since <collectedAt>`; the collection timestamp is in
//! the archive and on the response so that pairing is mechanical.
//!
//! Spec: specs/api-surface.md § "Diagnostics Bundle" [DIAG-001]

use std::io::{Cursor, Write};
use std::sync::Arc;

use crate::AppState;
use crate::api_types::BuildStampResponse;
use crate::error::AppError;
use crate::store::diagnostics::{ClientEventInput, ClientEventRecord};
use axum::Json;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};

/// Upper bound on one diagnostics archive. A larger archive answers `413` naming
/// the cap instead of streaming an unbounded body.
pub const BUNDLE_MAX_BYTES: usize = 8 * 1024 * 1024;

/// Upper bound on one client error report.
pub const CLIENT_EVENT_MAX_BYTES: usize = 16 * 1024;

/// Response header carrying the archive's collection timestamp, so a caller can
/// name the file it saves without unzipping it first.
pub const COLLECTED_AT_HEADER: &str = "x-kinhive-collected-at";

/// One archive member: its name inside the zip and its exact bytes.
struct Member {
    name: &'static str,
    body: Vec<u8>,
}

fn json_member<T: serde::Serialize>(name: &'static str, value: &T) -> Result<Member, AppError> {
    let body = serde_json::to_vec(value)
        .map_err(|e| AppError::internal(format!("failed to serialise {name}: {e}")))?;
    Ok(Member { name, body })
}

/// Shorten a commit for a filename: the first 12 characters, or `dev`.
fn short_commit(commit: &str) -> &str {
    if commit.len() > 12 {
        &commit[..12]
    } else {
        commit
    }
}

/// Assemble the archive's members.
///
/// Every member that has an endpoint is serialised from the same value that
/// endpoint returns, so the archive never re-shapes a payload the API serves.
async fn bundle_members(state: &AppState, collected_at: &str) -> Result<Vec<Member>, AppError> {
    let node_info = crate::handlers::meta::node_info_payload(state).await;
    let activity = state.activity_events().await;
    let provider_stats = crate::handlers::meta::content_provider_stats(state, None).await;
    let download_stats = state.download_stats.all_stats().await;
    let client_events = state.diagnostics_client_events.list().await;
    let config = state.config.effective_values();

    Ok(vec![
        json_member("node-info.json", &node_info)?,
        json_member("config.json", &config)?,
        json_member("activity.json", &activity)?,
        json_member("download-stats.json", &download_stats)?,
        json_member("provider-stats.json", &provider_stats)?,
        json_member("client-events.json", &client_events)?,
        json_member(
            "collectedAt.json",
            &serde_json::json!({ "collectedAt": collected_at }),
        )?,
    ])
}

fn zip_members(members: &[Member]) -> Result<Vec<u8>, AppError> {
    let mut buffer = Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for member in members {
            writer
                .start_file(member.name, options)
                .map_err(|e| AppError::internal(format!("failed to add {}: {e}", member.name)))?;
            writer
                .write_all(&member.body)
                .map_err(|e| AppError::internal(format!("failed to write {}: {e}", member.name)))?;
        }
        writer
            .finish()
            .map_err(|e| AppError::internal(format!("failed to finish the archive: {e}")))?;
    }
    Ok(buffer.into_inner())
}

/// `GET /api/diagnostics/bundle` — the whole archive in one response.
#[utoipa::path(
    get,
    path = "/api/diagnostics/bundle",
    responses(
        (status = 200, description = "ZIP archive of the node's diagnostics (opaque binary payload)", body = String, content_type = "application/zip"),
        (status = 413, description = "The archive exceeds the 8 MiB cap", body = crate::api_types::ErrorResponse)
    )
)]
pub async fn diagnostics_bundle(State(state): State<Arc<AppState>>) -> Result<Response, AppError> {
    let collected_at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let members = bundle_members(&state, &collected_at).await;
    let members = members?;
    let archive = zip_members(&members)?;

    if archive.len() > BUNDLE_MAX_BYTES {
        return Err(AppError::payload_too_large(format!(
            "diagnostics bundle is {} bytes, over the {} byte cap",
            archive.len(),
            BUNDLE_MAX_BYTES
        )));
    }

    let build = crate::build_info::stamp();
    let filename = format!(
        "kinhive-diagnostics-{}-{}.zip",
        short_commit(&build.commit),
        collected_at
    );

    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/zip".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{filename}\""),
            ),
            (
                header::HeaderName::from_static(COLLECTED_AT_HEADER),
                collected_at,
            ),
        ],
        archive,
    )
        .into_response())
}

/// `POST /api/diagnostics/client-event` — record one client error.
///
/// The report lands in the diagnostics ring only; it never reaches the activity
/// feed the tester reads in the UI.
#[utoipa::path(
    post,
    path = "/api/diagnostics/client-event",
    request_body = ClientEventInput,
    responses(
        (status = 204, description = "Report recorded"),
        (status = 413, description = "The report exceeds the 16 KiB cap", body = crate::api_types::ErrorResponse)
    )
)]
pub async fn client_event(
    State(state): State<Arc<AppState>>,
    Json(input): Json<ClientEventInput>,
) -> Result<StatusCode, AppError> {
    let build: BuildStampResponse = crate::build_info::stamp();
    state
        .diagnostics_client_events
        .push(ClientEventRecord::new(input, build))
        .await;
    Ok(StatusCode::NO_CONTENT)
}
