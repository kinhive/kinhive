//! Read-mirror selection handlers: read and rewrite `.kinhive-select`.
//!
//! The selection file is local policy at the mirror root, so these handlers
//! resolve the root the same way the sync cycle does and write through
//! [`SafeRoot`] so containment, the symlink refusal and the atomic replace all
//! hold. The file stays the source of truth: the response is derived from the
//! text that was written, never from state kept here.

use std::collections::{BTreeMap, HashMap};
use std::str::FromStr;
use std::sync::Arc;

use axum::{Json, extract::State};

use crate::AppState;
use crate::api_types::{
    ErrorResponse, ManifestPathRecord, SelectionRuleRecord, ShareSelectionResponse,
    ShareSelectionUpdateInput, ShareSelectionUpdateResponse,
};
use crate::error::AppError;
use crate::fs::selection::{SELECT_FILE_NAME, SelectionRules};
use crate::mirror_state::PathKind;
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

/// Read the selection file without following symlinks at `.kinhive-select`.
/// Absence is distinct from an empty file: a missing file selects every path,
/// while a present-but-empty one is an empty inclusion list and selects nothing.
async fn read_selection_text(root: &std::path::Path) -> Result<Option<String>, AppError> {
    let root = root.to_path_buf();
    tokio::task::spawn_blocking(move || read_selection_text_sync(&root))
        .await
        .map_err(|err| AppError::internal(format!("selection read task failed: {err}")))?
}

fn read_selection_text_sync(root: &std::path::Path) -> Result<Option<String>, AppError> {
    use std::io::Read as _;

    let path = root.join(SELECT_FILE_NAME);
    let mut file = match open_selection_file_nofollow(&path)? {
        Some(file) => file,
        None => return Ok(None),
    };

    let metadata = file
        .metadata()
        .map_err(|err| AppError::internal(format!("failed to stat the selection file: {err}")))?;
    if !metadata.is_file() {
        return Err(AppError::internal(
            "failed to read the selection file: not a regular file",
        ));
    }

    let mut text = String::new();
    file.read_to_string(&mut text)
        .map_err(|err| AppError::internal(format!("failed to read the selection file: {err}")))?;
    Ok(Some(text))
}

#[cfg(unix)]
fn open_selection_file_nofollow(path: &std::path::Path) -> Result<Option<std::fs::File>, AppError> {
    use std::os::unix::fs::OpenOptionsExt as _;

    match std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(file) => Ok(Some(file)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) if err.raw_os_error() == Some(libc::ELOOP) => Err(AppError::internal(
            "failed to read the selection file: symlink refused",
        )),
        Err(err) => Err(AppError::internal(format!(
            "failed to read the selection file: {err}"
        ))),
    }
}

#[cfg(not(unix))]
fn open_selection_file_nofollow(path: &std::path::Path) -> Result<Option<std::fs::File>, AppError> {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => {
            return Err(AppError::internal(format!(
                "failed to read the selection file: {err}"
            )));
        }
    };
    if meta.file_type().is_symlink() {
        return Err(AppError::internal(
            "failed to read the selection file: symlink refused",
        ));
    }
    if !meta.is_file() {
        return Err(AppError::internal(
            "failed to read the selection file: not a regular file",
        ));
    }
    match std::fs::File::open(path) {
        Ok(file) => Ok(Some(file)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(AppError::internal(format!(
            "failed to read the selection file: {err}"
        ))),
    }
}

/// Manifest paths of the share, with the projection kind this node holds for
/// each.
///
/// A freed path is part of the manifest: it is still selected, it just has no
/// local file, so the selection tree can tell it apart from a path the
/// selection never included.
async fn manifest_rows(
    state: &AppState,
    share_id: &str,
) -> Result<Vec<(String, PathKind)>, AppError> {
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

    let mut rows: BTreeMap<String, PathKind> = entries
        .into_iter()
        .map(|entry| (entry.relative_path, PathKind::Mirrored))
        .collect();
    rows.extend(
        available
            .into_iter()
            .map(|entry| (entry.relative_path, PathKind::Available)),
    );
    rows.extend(
        freed
            .into_iter()
            .map(|entry| (entry.relative_path, PathKind::Freed)),
    );
    Ok(rows.into_iter().collect())
}

/// True sizes of the manifest paths, from the `meta:file:` entries the owner
/// publishes beside each file.
///
/// `mirror_entries` carries no size column, and the meta document is the only
/// place the published size exists — including for a path this node never
/// downloaded. A Space with no readable document yields no sizes, and the tree
/// renders without them.
async fn manifest_sizes(state: &AppState, share_id: &str) -> HashMap<String, u64> {
    let Ok(space_id) = crate::domain::space::SpaceId::from_str(share_id) else {
        return HashMap::new();
    };
    let Ok(Some(doc)) = state
        .docs
        .open(crate::doc_keys::namespace_from_space_id(space_id))
        .await
    else {
        return HashMap::new();
    };
    crate::services::share_service::fetch_meta_sizes(&doc, &state.blobs).await
}

/// One manifest row per path with the state the effective selection puts it in.
///
/// The four states are the ones the selection grammar can produce for a path:
/// `whole` (a directory rule covers it, so files published there later land
/// too), `file` (a rule names the path itself), `excluded` (a `-` rule carves
/// it out) and `none` (no rule matches). `unfiltered` is the fifth: no
/// selection file at all, which downloads everything and is what a whole-folder
/// tick means.
fn manifest_records(
    rows: Vec<(String, PathKind)>,
    sizes: &HashMap<String, u64>,
    text: Option<&str>,
) -> Vec<ManifestPathRecord> {
    let parsed = text.map(SelectionRules::parse);
    let rules = match &parsed {
        Some(Ok(rules)) => Some(rules),
        _ => None,
    };
    let absent = text.is_none();

    rows.into_iter()
        .map(|(relative_path, kind)| {
            let decision = rules.and_then(|rules| rules.decide(&relative_path, false));
            let (state, rule) = match (&decision, absent) {
                (Some(decision), _) if decision.include && decision.via_ancestor => {
                    ("whole", Some(format!("+{}", decision.pattern)))
                }
                (Some(decision), _) if decision.include => {
                    ("file", Some(format!("+{}", decision.pattern)))
                }
                (Some(decision), _) => ("excluded", Some(format!("-{}", decision.pattern))),
                (None, true) => ("unfiltered", None),
                (None, false) => ("none", None),
            };
            let selected = decision.as_ref().is_some_and(|d| d.include) || absent;
            let inherited = decision.as_ref().is_some_and(|d| d.via_ancestor);
            ManifestPathRecord {
                relative_path: relative_path.clone(),
                kind: kind.as_str().to_string(),
                selected,
                state: state.to_string(),
                rule,
                inherited,
                size_bytes: sizes.get(&relative_path).copied(),
            }
        })
        .collect()
}

/// Build the API view of a stored selection against the current manifest.
///
/// A missing file selects every path, so the counts have to say so: reporting
/// zero selected paths for it would contradict what the sync cycle does.
fn describe(
    share_id: &str,
    text: Option<&str>,
    rows: Vec<(String, PathKind)>,
    sizes: &HashMap<String, u64>,
) -> ShareSelectionResponse {
    let paths: Vec<String> = rows.iter().map(|(path, _)| path.clone()).collect();
    let manifest = manifest_records(rows, sizes, text);

    let Some(text) = text else {
        return ShareSelectionResponse {
            share_id: share_id.to_string(),
            text: String::new(),
            rules: Vec::new(),
            excluded_paths: 0,
            selected_paths: paths.len(),
            manifest,
            error: None,
        };
    };

    let parsed = SelectionRules::parse(text);
    let (rules, error) = match &parsed {
        Ok(rules) => {
            let records = rules
                .rule_spans(&paths)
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
        manifest,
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
    let rows = manifest_rows(&state, &id).await?;
    let sizes = manifest_sizes(&state, &id).await;
    Ok(Json(describe(&id, text.as_deref(), rows, &sizes)))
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
    let rows = manifest_rows(&state, &id).await?;
    let sizes = manifest_sizes(&state, &id).await;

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
    for (path, _kind) in &rows {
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
        selection: describe(&id, Some(&input.text), rows, &sizes),
        newly_selected,
        newly_deselected,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::response::IntoResponse as _;
    use http::{Request, StatusCode, header};
    use tower::ServiceExt as _;

    async fn assert_internal_error_without_leak(err: AppError, forbidden_substring: Option<&str>) {
        let resp = err.into_response();
        assert_eq!(resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .expect("error body bytes");
        let body: serde_json::Value = serde_json::from_slice(&bytes).expect("error JSON");
        let msg = body["error"].as_str().expect("error string");
        if let Some(secret) = forbidden_substring {
            assert!(
                !msg.contains(secret),
                "error message must not leak target content: {msg}"
            );
        }
    }

    /// Missing file and missing root directory yield `Ok(None)` without
    /// creating the root directory on disk.
    ///
    /// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-016)
    #[tokio::test]
    async fn missing_file_and_missing_root_return_none_without_creating_root() {
        let parent = tempfile::tempdir().expect("tempdir");
        let missing_root = parent.path().join("nonexistent-mirror");
        assert_eq!(
            read_selection_text(&missing_root)
                .await
                .expect("missing root"),
            None
        );
        assert!(
            !missing_root.exists(),
            "reading selection must not create the mirror root"
        );

        std::fs::create_dir_all(&missing_root).expect("create root");
        assert_eq!(
            read_selection_text(&missing_root)
                .await
                .expect("missing file"),
            None
        );
    }

    /// Regular empty and non-empty selection files are read verbatim.
    ///
    /// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-016)
    #[tokio::test]
    async fn regular_empty_and_valid_files_are_read() {
        let root = tempfile::tempdir().expect("tempdir");
        let path = root.path().join(SELECT_FILE_NAME);

        std::fs::write(&path, "").expect("write empty");
        assert_eq!(
            read_selection_text(root.path()).await.expect("read empty"),
            Some(String::new())
        );

        let rules = "+ photos/\n- photos/raw/\n";
        std::fs::write(&path, rules).expect("write rules");
        assert_eq!(
            read_selection_text(root.path()).await.expect("read rules"),
            Some(rules.to_string())
        );
    }

    /// Outside-root, inside-root, and dangling symlinks at `.kinhive-select`
    /// fail with HTTP 500 without leaking target contents.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-006)
    #[cfg(unix)]
    #[tokio::test]
    async fn symlinks_at_selection_file_are_refused_without_leaking_target() {
        let outside = tempfile::tempdir().expect("outside tempdir");
        let secret = outside.path().join("secret.txt");
        let sentinel = "TOP_SECRET_LINE_SHOULD_NOT_LEAK";
        std::fs::write(&secret, sentinel).expect("write secret");

        let root = tempfile::tempdir().expect("root tempdir");
        let link = root.path().join(SELECT_FILE_NAME);

        // Outside-root symlink
        std::os::unix::fs::symlink(&secret, &link).expect("outside symlink");
        let err = read_selection_text(root.path())
            .await
            .expect_err("outside symlink must fail");
        assert_internal_error_without_leak(err, Some(sentinel)).await;

        // Inside-root symlink
        std::fs::remove_file(&link).expect("remove outside symlink");
        let inside_target = root.path().join("inside.txt");
        std::fs::write(&inside_target, sentinel).expect("write inside");
        std::os::unix::fs::symlink(&inside_target, &link).expect("inside symlink");
        let err = read_selection_text(root.path())
            .await
            .expect_err("inside symlink must fail");
        assert_internal_error_without_leak(err, Some(sentinel)).await;

        // Dangling symlink must fail with 500, NOT `Ok(None)`
        std::fs::remove_file(&inside_target).expect("remove target to make dangling");
        let err = read_selection_text(root.path())
            .await
            .expect_err("dangling symlink must fail");
        assert_internal_error_without_leak(err, None).await;
    }

    /// A directory or non-UTF-8 file at `.kinhive-select` returns HTTP 500.
    ///
    /// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-016)
    #[tokio::test]
    async fn directory_and_non_utf8_selection_file_return_500() {
        let root = tempfile::tempdir().expect("tempdir");
        let path = root.path().join(SELECT_FILE_NAME);

        std::fs::create_dir_all(&path).expect("create dir at selection path");
        let err = read_selection_text(root.path())
            .await
            .expect_err("directory must fail");
        assert_internal_error_without_leak(err, None).await;

        std::fs::remove_dir(&path).expect("remove dir");
        std::fs::write(&path, [0xff_u8, 0xfe, 0x00]).expect("write invalid utf8");
        let err = read_selection_text(root.path())
            .await
            .expect_err("non-utf8 must fail");
        assert_internal_error_without_leak(err, None).await;
    }

    /// Full GET/PUT `share_selection` and `share_selection_update` handlers
    /// return HTTP 500 on a symlinked `.kinhive-select` and neither leak nor
    /// overwrite the symlink target.
    ///
    /// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-016)
    #[cfg(unix)]
    #[tokio::test]
    async fn selection_handlers_refuse_symlink_with_500_and_preserve_target() {
        let data_dir = tempfile::tempdir().expect("data tempdir");
        let (app, handles, state) = crate::create_app_with_state(
            data_dir.path().to_path_buf(),
            crate::auth::AuthHook::new(),
        )
        .await
        .expect("create_app_with_state");
        let token =
            crate::admin_token::load_or_create_admin_token(data_dir.path()).expect("admin token");

        let mirror_dir = tempfile::tempdir().expect("mirror tempdir");
        let outside_dir = tempfile::tempdir().expect("outside tempdir");
        let secret_target = outside_dir.path().join("target.txt");
        let secret_body = "ORIGINAL_OUTSIDE_TARGET_CONTENT";
        std::fs::write(&secret_target, secret_body).expect("write target");
        std::os::unix::fs::symlink(&secret_target, mirror_dir.path().join(SELECT_FILE_NAME))
            .expect("create symlink");

        let share_id = "share-symlink-test";
        state
            .mirror_state
            .upsert_read_mirror_root(share_id, &mirror_dir.path().to_string_lossy())
            .await
            .expect("upsert mirror root");

        let get_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!("/api/shares/{share_id}/selection"))
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .body(Body::empty())
                    .expect("get request"),
            )
            .await
            .expect("get response");
        assert_eq!(get_resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let get_bytes = axum::body::to_bytes(get_resp.into_body(), usize::MAX)
            .await
            .expect("get body");
        let get_text = String::from_utf8_lossy(&get_bytes);
        assert!(
            !get_text.contains(secret_body),
            "GET response must not leak symlink target: {get_text}"
        );

        let put_resp = app
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/shares/{share_id}/selection"))
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"text":"+ photos/\n"}"#))
                    .expect("put request"),
            )
            .await
            .expect("put response");
        assert_eq!(put_resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let put_bytes = axum::body::to_bytes(put_resp.into_body(), usize::MAX)
            .await
            .expect("put body");
        let put_text = String::from_utf8_lossy(&put_bytes);
        assert!(
            !put_text.contains(secret_body),
            "PUT response must not leak symlink target: {put_text}"
        );
        assert_eq!(
            std::fs::read_to_string(&secret_target).expect("read target after PUT"),
            secret_body,
            "symlink target must not be overwritten"
        );

        handles.close().await;
    }
}
