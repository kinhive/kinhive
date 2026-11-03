//! Integration tests for the persisted Iroh node identity (`secret.key`).
//!
//! Spec: specs/endpoint-runtime.md § "Node Identity Persistence"

use kinhive_backend::{auth::AuthHook, create_app_with_state};

/// Two starts over the same data dir must present the same node identity —
/// tickets, entitlements and trust grants are keyed to it.
/// Spec: specs/endpoint-runtime.md § "Node Identity Persistence" [IROH-003]
#[tokio::test]
async fn node_identity_survives_restart() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;

    let first_id = {
        let (_app, handles, _state) =
            create_app_with_state(dir.path().to_path_buf(), AuthHook::new()).await?;
        let id = handles.endpoint.secret_key().public();
        handles.close().await;
        id
    };

    let second_id = {
        let (_app, handles, _state) =
            create_app_with_state(dir.path().to_path_buf(), AuthHook::new()).await?;
        let id = handles.endpoint.secret_key().public();
        handles.close().await;
        id
    };

    assert_eq!(first_id, second_id, "node identity changed across restarts");
    Ok(())
}

/// Fresh data dirs get fresh identities.
/// Spec: specs/endpoint-runtime.md § "Node Identity Persistence" [IROH-003]
#[tokio::test]
async fn distinct_data_dirs_get_distinct_identities() -> anyhow::Result<()> {
    let a = tempfile::tempdir()?;
    let b = tempfile::tempdir()?;

    let (_app, first, _state) =
        create_app_with_state(a.path().to_path_buf(), AuthHook::new()).await?;
    let (_app, second, _state) =
        create_app_with_state(b.path().to_path_buf(), AuthHook::new()).await?;

    assert_ne!(
        first.endpoint.secret_key().public(),
        second.endpoint.secret_key().public()
    );
    first.close().await;
    second.close().await;
    Ok(())
}
