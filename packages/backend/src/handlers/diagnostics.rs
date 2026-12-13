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
    let blob_reclaim = state
        .blob_reclaim
        .status(state, std::time::SystemTime::now())
        .await;
    let space_shadow = state.space_shadow.snapshot().await;

    Ok(vec![
        json_member("node-info.json", &node_info)?,
        json_member("config.json", &config)?,
        json_member("activity.json", &activity)?,
        json_member("download-stats.json", &download_stats)?,
        json_member("provider-stats.json", &provider_stats)?,
        json_member("client-events.json", &client_events)?,
        json_member("blob-reclaim.json", &blob_reclaim)?,
        json_member("space_shadow.json", &space_shadow)?,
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

/// Reject an archive larger than `cap`, naming the observed size and the cap.
///
/// The two rings bound a real bundle well under [`BUNDLE_MAX_BYTES`], so the
/// guard is exercised here at the boundary instead of through a request that
/// fabricates an oversized archive.
fn enforce_bundle_cap(archive: &[u8], cap: usize) -> Result<(), AppError> {
    if archive.len() > cap {
        return Err(AppError::payload_too_large(format!(
            "diagnostics bundle is {} bytes, over the {} byte cap",
            archive.len(),
            cap
        )));
    }
    Ok(())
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
    enforce_bundle_cap(&archive, BUNDLE_MAX_BYTES)?;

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

#[cfg(test)]
mod tests {
    use super::*;

    /// The rings bound a real bundle at ~4.6 MiB, so the guard is exercised at
    /// its boundary with a small cap rather than through a fabricated archive.
    ///
    /// Spec: specs/api-surface.md § "Diagnostics Bundle" [DIAG-001]
    #[tokio::test]
    async fn bundle_cap_boundary_answers_413_naming_the_cap() {
        let cap = 1024_usize;

        for len in [cap - 1, cap] {
            let archive = vec![0_u8; len];
            assert!(
                enforce_bundle_cap(&archive, cap).is_ok(),
                "{len} bytes must fit a {cap} byte cap"
            );
        }

        let over = vec![0_u8; cap + 1];
        let error = enforce_bundle_cap(&over, cap).expect_err("one byte over the cap is rejected");
        let response = error.into_response();
        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);

        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("error body");
        let body: serde_json::Value = serde_json::from_slice(&body).expect("error body is JSON");
        let message = body["error"].as_str().expect("error message");
        assert!(
            message.contains(&format!("{} bytes", cap + 1)),
            "the body must name the observed size, got {message}"
        );
        assert!(
            message.contains(&format!("{cap} byte cap")),
            "the body must name the cap, got {message}"
        );
    }

    /// The spec states the cap as 8 MiB, so the constant is bound to it.
    ///
    /// Spec: specs/api-surface.md § "Diagnostics Bundle" [DIAG-001]
    #[test]
    fn bundle_cap_is_eight_mebibytes() {
        assert_eq!(BUNDLE_MAX_BYTES, 8 * 1024 * 1024);
    }
}
