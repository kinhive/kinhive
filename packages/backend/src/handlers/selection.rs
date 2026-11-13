//! Read-mirror selection handlers: read and rewrite `.kinhive-select`.
//!
//! The selection file is local policy at the mirror root, so these handlers
//! resolve the root the same way the sync cycle does and write through
//! [`SafeRoot`] so containment, the symlink refusal and the atomic replace all
//! hold. The file stays the source of truth: the response is derived from the
//! text that was written, never from state kept here.

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::{Json, extract::State};

use crate::AppState;
use crate::api_types::{
    ErrorResponse, SelectionRuleRecord, ShareSelectionResponse, ShareSelectionUpdateInput,
    ShareSelectionUpdateResponse,
};
use crate::error::AppError;
use crate::fs::selection::{SELECT_FILE_NAME, SelectionRules};
use crate::sync::safe_root::{LocalRelPath, SafeRoot, WriteMode};

/// Resolve the mirror root of a joined share, if it has one.
async fn mirror_root(state: &AppState, share_id: &str) -> Result<std::path::PathBuf, AppError> {
    match state.mirror_state.get_read_mirror_root(share_id).await {
        Ok(Some(root)) => Ok(std::path::PathBuf::from(root)),
        Ok(None) => Err(AppError::not_found(
            "this Space has no local mirror root; only a joined Space carries a selection",
        )),
        Err(err) => Err(AppError::internal(format!(
            "failed to resolve the mirror root: {err}"
        ))),
    }
}

/// Read the selection file. Absence is distinct from an empty file: a missing
/// file selects every path, while a present-but-empty one is an empty inclusion
/// list and selects nothing.
async fn read_selection_text(root: &std::path::Path) -> Result<Option<String>, AppError> {
    match tokio::fs::read_to_string(root.join(SELECT_FILE_NAME)).await {
        Ok(text) => Ok(Some(text)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(AppError::internal(format!(
            "failed to read the selection file: {err}"
        ))),
    }
}

/// Manifest paths of the share, used to report what each rule matches.
///
/// A freed path is part of the manifest: it is still selected, it just has no
/// local file, so the selection tree can tell it apart from a path the
/// selection never included.
async fn manifest_paths(state: &AppState, share_id: &str) -> Result<Vec<String>, AppError> {
    let entries = state
        .mirror_state
        .list_mirrored_entries_sorted(share_id)
        .await
        .map_err(|e| AppError::internal(format!("failed to list mirrored entries: {e}")))?;
    let available = state
        .mirror_state
        .list_available_entries(share_id)
        .await
        .map_err(|e| AppError::internal(format!("failed to list available entries: {e}")))?;
    let freed = state
        .mirror_state
        .list_freed_entries(share_id)
        .await
        .map_err(|e| AppError::internal(format!("failed to list freed entries: {e}")))?;

    let mut paths: BTreeSet<String> = entries
        .into_iter()
        .map(|entry| entry.relative_path)
        .collect();
    paths.extend(available.into_iter().map(|entry| entry.relative_path));
    paths.extend(freed.into_iter().map(|entry| entry.relative_path));
    Ok(paths.into_iter().collect())
}

/// Build the API view of a stored selection against the current manifest.
///
/// A missing file selects every path, so the counts have to say so: reporting
/// zero selected paths for it would contradict what the sync cycle does.
fn describe(share_id: &str, text: Option<&str>, paths: &[String]) -> ShareSelectionResponse {
    let Some(text) = text else {
        return ShareSelectionResponse {
            share_id: share_id.to_string(),
            text: String::new(),
            rules: Vec::new(),
            excluded_paths: 0,
            selected_paths: paths.len(),
            error: None,
        };
    };

    let parsed = SelectionRules::parse(text);
    let (rules, error) = match &parsed {
        Ok(rules) => {
            let records = rules
                .rule_spans(paths)
                .into_iter()
                .map(
                    |(effect, pattern, matched_paths, overridden)| SelectionRuleRecord {
                        effect: effect.to_string(),
                        pattern,
                        matched_paths,
                        overridden,
                    },
                )
                .collect();
            (records, None)
        }
        Err(err) => (Vec::new(), Some(err.to_string())),
    };

    let selected_paths = paths
        .iter()
        .filter(|path| {
            parsed
                .as_ref()
                .is_ok_and(|rules| rules.selects(path, false))
        })
        .count();

    ShareSelectionResponse {
        share_id: share_id.to_string(),
        text: text.to_string(),
        rules,
        excluded_paths: paths.len().saturating_sub(selected_paths),
        selected_paths,
        error,
    }
}

#[utoipa::path(
    get,
    path = "/api/shares/{id}/selection",
    params(("id" = String, Path, description = "Share id to read the download selection for")),
    responses(
        (status = 200, description = "The effective download selection", body = ShareSelectionResponse),
        (status = 404, description = "No mirror root for this share", body = ErrorResponse),
        (status = 500, description = "Failed to read the selection", body = ErrorResponse)
    )
)]
pub async fn share_selection(
    State(state): State<Arc<AppState>>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Result<Json<ShareSelectionResponse>, AppError> {
    let root = mirror_root(&state, &id).await?;
    let text = read_selection_text(&root).await?;
    let paths = manifest_paths(&state, &id).await?;
    Ok(Json(describe(&id, text.as_deref(), &paths)))
}

#[utoipa::path(
    put,
    path = "/api/shares/{id}/selection",
    params(("id" = String, Path, description = "Share id to write the download selection for")),
    request_body = ShareSelectionUpdateInput,
    responses(
        (status = 200, description = "The written selection and its plan effect", body = ShareSelectionUpdateResponse),
        (status = 400, description = "The submitted text does not parse", body = ErrorResponse),
        (status = 404, description = "No mirror root for this share", body = ErrorResponse),
        (status = 500, description = "Failed to write the selection", body = ErrorResponse)
    )
)]
pub async fn share_selection_update(
    State(state): State<Arc<AppState>>,
    axum::extract::Path(id): axum::extract::Path<String>,
    Json(input): Json<ShareSelectionUpdateInput>,
) -> Result<Json<ShareSelectionUpdateResponse>, AppError> {
    let root = mirror_root(&state, &id).await?;
    let paths = manifest_paths(&state, &id).await?;

    let before_text = read_selection_text(&root).await?;
    let before = before_text
        .as_deref()
        .and_then(|text| SelectionRules::parse(text).ok());

    // Validate before writing: a rejected text must leave the file untouched.
    let after = SelectionRules::parse(&input.text)
        .map_err(|err| AppError::bad_request(format!("invalid selection: {err}")))?;

    let safe_root = SafeRoot::new(&root)
        .map_err(|e| AppError::internal(format!("failed to open the mirror root: {e}")))?;
    let rel = LocalRelPath::parse(vec![SELECT_FILE_NAME.as_bytes().to_vec()])
        .map_err(|e| AppError::internal(format!("invalid selection path: {e}")))?;
    safe_root
        .write_atomic(&rel, input.text.as_bytes(), WriteMode::Replace)
        .map_err(|e| AppError::internal(format!("failed to write the selection file: {e}")))?;

    let mut newly_selected = Vec::new();
    let mut newly_deselected = Vec::new();
    for path in &paths {
        let was = before
            .as_ref()
            .is_none_or(|rules| rules.selects(path, false));
        let now = after.selects(path, false);
        match (was, now) {
            (false, true) => newly_selected.push(path.clone()),
            (true, false) => newly_deselected.push(path.clone()),
            _ => {}
        }
    }

    Ok(Json(ShareSelectionUpdateResponse {
        selection: describe(&id, Some(&input.text), &paths),
        newly_selected,
        newly_deselected,
    }))
}
