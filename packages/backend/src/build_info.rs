//! Build identity: the version and the commit a binary was compiled from.
//!
//! The commit arrives as the `KINHIVE_BUILD_SHA` environment variable at compile
//! time (`option_env!`), because the crate has no build script. The container
//! image declares it as a build argument, so a report can name the commit that
//! produced it; a local `cargo build` reports [`DEV_COMMIT`].

/// Reported by a build compiled without `KINHIVE_BUILD_SHA`.
pub const DEV_COMMIT: &str = "dev";

/// Resolve the commit a build reports from the compile-time value.
///
/// A missing or blank value means the binary was built outside the release
/// pipeline, which is what [`DEV_COMMIT`] says.
pub fn resolve_commit(sha: Option<&str>) -> &str {
    match sha.map(str::trim) {
        Some(value) if !value.is_empty() => value,
        _ => DEV_COMMIT,
    }
}

/// Commit this binary was compiled from: the full SHA, or [`DEV_COMMIT`].
pub fn commit() -> &'static str {
    resolve_commit(option_env!("KINHIVE_BUILD_SHA"))
}

/// Crate version this binary was compiled from.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// The build stamp a response carries.
pub fn stamp() -> crate::api_types::BuildStampResponse {
    crate::api_types::BuildStampResponse {
        version: version().to_string(),
        commit: commit().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_set_sha_is_reported_verbatim() {
        let sha = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(resolve_commit(Some(sha)), sha);
    }

    #[test]
    fn a_missing_or_blank_sha_reports_dev() {
        assert_eq!(resolve_commit(None), DEV_COMMIT);
        assert_eq!(resolve_commit(Some("")), DEV_COMMIT);
        assert_eq!(resolve_commit(Some("   ")), DEV_COMMIT);
    }
}
