//! HTTP control-plane authentication via a per-node admin bearer token.
//!
//! Every `/api/*` route carries owner authority (create shares over any mounted
//! path, mint tickets, grant trust, revoke peers), so the whole control plane is
//! gated on one opaque token: `Authorization: Bearer <token>`.
//! Spec: specs/operator-auth.md § "Trust Boundary"

use std::path::Path;
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::Router;

/// File name of the admin token inside the Iroh data dir.
pub const ADMIN_TOKEN_FILE: &str = "admin.token";

/// Environment variable that overrides the persisted token (never written to disk).
pub const ADMIN_TOKEN_ENV: &str = "BACKEND_ADMIN_TOKEN";

/// Load the admin token, generating and persisting it on first run.
///
/// Resolution order: non-empty [`ADMIN_TOKEN_ENV`] value (used as-is, not
/// persisted), then `<data_dir>/admin.token`, then a fresh random token written
/// atomically with mode `0600`.
pub fn load_or_create_admin_token(data_dir: &Path) -> anyhow::Result<String> {
    let from_env = std::env::var(ADMIN_TOKEN_ENV).ok();
    resolve_admin_token(data_dir, from_env.as_deref())
}

fn resolve_admin_token(data_dir: &Path, env_value: Option<&str>) -> anyhow::Result<String> {
    if let Some(from_env) = env_value
        && !from_env.trim().is_empty()
    {
        return Ok(from_env.trim().to_string());
    }

    let path = data_dir.join(ADMIN_TOKEN_FILE);
    match std::fs::read_to_string(&path) {
        Ok(contents) if !contents.trim().is_empty() => Ok(contents.trim().to_string()),
        Ok(_) | Err(_) => {
            let token = generate_token();
            std::fs::create_dir_all(data_dir)?;
            write_token_atomic(&path, &token)?;
            tracing::info!(path = %path.display(), "generated new admin token");
            Ok(token)
        }
    }
}

fn generate_token() -> String {
    let bytes = iroh::SecretKey::generate().to_bytes();
    let mut token = String::with_capacity(bytes.len() * 2);
    for byte in &bytes {
        use std::fmt::Write as _;
        let _ = write!(token, "{byte:02x}");
    }
    token
}

/// Write the token to `path` atomically (temp file + rename) with `0600`
/// permissions.
fn write_token_atomic(path: &Path, token: &str) -> anyhow::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;

    let tmp = path.with_extension("token.tmp");
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)?;
    file.write_all(token.as_bytes())?;
    file.sync_all()?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Extract the bearer credential from an `Authorization` header value.
fn bearer_credential(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, credential) = value.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let credential = credential.trim();
    if credential.is_empty() {
        None
    } else {
        Some(credential)
    }
}

/// Constant-time string comparison: no early exit on the first mismatching byte.
fn token_matches(presented: &str, expected: &str) -> bool {
    let presented = presented.as_bytes();
    let expected = expected.as_bytes();
    if presented.len() != expected.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in presented.iter().zip(expected.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

/// Gate every route of `app` behind [`ADMIN_TOKEN_FILE`]-style bearer auth.
pub fn admin_auth_layer(app: Router, token: Arc<str>) -> Router {
    app.layer(axum::middleware::from_fn_with_state(
        token,
        require_admin_token,
    ))
}

async fn require_admin_token(
    State(token): State<Arc<str>>,
    request: Request,
    next: Next,
) -> Response {
    let authorized = bearer_credential(request.headers())
        .is_some_and(|presented| token_matches(presented, &token));
    if authorized {
        return next.run(request).await;
    }
    (
        StatusCode::UNAUTHORIZED,
        [(header::WWW_AUTHENTICATE, "Bearer realm=\"kinhive\"")],
        axum::Json(serde_json::json!({ "error": "unauthorized" })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::{
        bearer_credential, generate_token, load_or_create_admin_token, resolve_admin_token,
        token_matches,
    };
    use axum::http::{HeaderMap, header};

    /// A fresh data dir gets a persisted token that survives a reload.
    /// Spec: specs/operator-auth.md § "Admin Token" [OPAUTH-002]
    #[test]
    fn load_or_create_admin_token_persists_token() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let first = load_or_create_admin_token(dir.path())?;
        let second = load_or_create_admin_token(dir.path())?;
        assert_eq!(first, second);
        assert_eq!(first.len(), 64);
        Ok(())
    }

    /// The token file is only readable by its owner.
    /// Spec: specs/operator-auth.md § "Admin Token" [OPAUTH-002]
    #[test]
    #[cfg(unix)]
    fn load_or_create_admin_token_file_is_0600() -> anyhow::Result<()> {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir()?;
        load_or_create_admin_token(dir.path())?;
        let mode = std::fs::metadata(dir.path().join(super::ADMIN_TOKEN_FILE))?
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        Ok(())
    }

    /// An explicit env override wins over the persisted file.
    /// Spec: specs/operator-auth.md § "Admin Token" [OPAUTH-003]
    #[test]
    fn env_override_wins_over_file() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let persisted = load_or_create_admin_token(dir.path())?;
        let resolved = resolve_admin_token(dir.path(), Some("explicit-token"))?;
        assert_eq!(resolved, "explicit-token");
        assert_ne!(persisted, "explicit-token");
        Ok(())
    }

    /// A blank token file is replaced instead of becoming a blank credential.
    /// Spec: specs/operator-auth.md § "Admin Token" [OPAUTH-002]
    #[test]
    fn empty_token_file_is_regenerated() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        std::fs::write(dir.path().join(super::ADMIN_TOKEN_FILE), "\n")?;
        let token = load_or_create_admin_token(dir.path())?;
        assert!(!token.is_empty());
        Ok(())
    }

    /// Generated tokens carry 256 bits of entropy as lowercase hex.
    /// Spec: specs/operator-auth.md § "Admin Token" [OPAUTH-002]
    #[test]
    fn generated_tokens_are_unique_hex() {
        let first = generate_token();
        let second = generate_token();
        assert_eq!(first.len(), 64);
        assert!(first.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(first, second);
    }

    /// Token comparison accepts exact matches only, in constant time.
    /// Spec: specs/operator-auth.md § "Token Verification" [OPAUTH-005]
    #[test]
    fn token_matches_exact_values_only() {
        assert!(token_matches("abc", "abc"));
        assert!(!token_matches("abc", "abd"));
        assert!(!token_matches("abc", "abcd"));
        assert!(!token_matches("", "abc"));
        assert!(token_matches("", ""));
    }

    /// Only `Authorization: Bearer <token>` parses as a credential.
    /// Spec: specs/operator-auth.md § "Token Verification" [OPAUTH-004]
    #[test]
    fn bearer_credential_requires_bearer_scheme() {
        let mut headers = HeaderMap::new();

        assert_eq!(bearer_credential(&headers), None);

        headers.insert(header::AUTHORIZATION, "Bearer secret".parse().unwrap());
        assert_eq!(bearer_credential(&headers), Some("secret"));

        headers.insert(header::AUTHORIZATION, "bearer secret".parse().unwrap());
        assert_eq!(bearer_credential(&headers), Some("secret"));

        headers.insert(header::AUTHORIZATION, "Basic secret".parse().unwrap());
        assert_eq!(bearer_credential(&headers), None);

        headers.insert(header::AUTHORIZATION, "Bearer".parse().unwrap());
        assert_eq!(bearer_credential(&headers), None);

        headers.insert(header::AUTHORIZATION, "Bearer  ".parse().unwrap());
        assert_eq!(bearer_credential(&headers), None);
    }

    /// The data dir argument is honoured for the persisted file location.
    /// Spec: specs/operator-auth.md § "Admin Token" [OPAUTH-002]
    #[test]
    fn token_is_scoped_to_its_data_dir() -> anyhow::Result<()> {
        let dir_a = tempfile::tempdir()?;
        let dir_b = tempfile::tempdir()?;
        let token_a = load_or_create_admin_token(dir_a.path())?;
        let token_b = load_or_create_admin_token(dir_b.path())?;
        assert_ne!(token_a, token_b);
        assert!(dir_a.path().join(super::ADMIN_TOKEN_FILE).exists());
        Ok(())
    }
}
