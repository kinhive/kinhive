//! Blob reclamation bookkeeping: the stalled-plan surface.
//!
//! A staged plan the collector never executes has to be visible, and visible
//! once per plan rather than once per tick. The clock is the check's argument,
//! so both edges are pinned without sleeping.
//!
//! Spec: specs/space-identity.md § "Space Purge" [SPACE-012]

mod common;

use std::time::{Duration, SystemTime};

use common::support::with_app_state;
use kinhive_backend::services::blob_reclaim::SWEEP_INTERVAL;

#[tokio::test]
async fn blob_reclaim_reports_a_stalled_plan_once_past_the_threshold() -> anyhow::Result<()> {
    with_app_state(|_app, state, _dir| async move {
        let threshold = SWEEP_INTERVAL * state.config.blob_reclaim_stall_intervals;
        state
            .mirror_state
            .stage_blob_reclaim("share-doomed", &["hash-a".to_string()])
            .await?;

        // Below the threshold nothing is reported.
        let now = SystemTime::now();
        assert!(
            state.blob_reclaim.check_stall(&state, now).await.is_empty(),
            "a fresh plan is not stalled"
        );
        assert!(
            state.activity_events().await.is_empty(),
            "no activity event below the threshold"
        );

        // At or above it: exactly one event for the plan.
        let at = now + threshold + Duration::from_secs(1);
        assert_eq!(
            state.blob_reclaim.check_stall(&state, at).await,
            vec!["share-doomed".to_string()],
            "the plan is reported once"
        );
        let events = state.activity_events().await;
        assert_eq!(events.len(), 1, "one event per plan, not one per tick");
        let event = serde_json::to_value(&events[0])?;
        assert_eq!(event["kind"], "blob_reclaim_stalled");
        assert_eq!(event["shareId"], "share-doomed");
        let message = event["message"].as_str().expect("event message");
        assert!(
            message.contains(&threshold.as_secs().to_string()),
            "the message names the threshold it passed: {message}"
        );

        // A second pass at the same age reports nothing new.
        assert!(state.blob_reclaim.check_stall(&state, at).await.is_empty());
        assert_eq!(state.activity_events().await.len(), 1);

        // A cleared plan is forgotten, so a new plan reports again.
        state
            .mirror_state
            .clear_pending_reclaims("share-doomed")
            .await?;
        state.blob_reclaim.check_stall(&state, at).await;
        state
            .mirror_state
            .stage_blob_reclaim("share-doomed", &["hash-b".to_string()])
            .await?;
        assert_eq!(
            state.blob_reclaim.check_stall(&state, at + threshold).await,
            vec!["share-doomed".to_string()],
            "a new plan reports again"
        );
        assert_eq!(state.activity_events().await.len(), 2);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn blob_reclaim_reports_each_stalled_plan_on_its_own() -> anyhow::Result<()> {
    with_app_state(|_app, state, _dir| async move {
        let threshold = SWEEP_INTERVAL * state.config.blob_reclaim_stall_intervals;
        for share_id in ["share-b", "share-a"] {
            state
                .mirror_state
                .stage_blob_reclaim(share_id, &[format!("hash-{share_id}")])
                .await?;
        }

        let at = SystemTime::now() + threshold + Duration::from_secs(1);
        assert_eq!(
            state.blob_reclaim.check_stall(&state, at).await,
            vec!["share-a".to_string(), "share-b".to_string()],
            "one report per plan, in share-id order"
        );
        assert_eq!(state.activity_events().await.len(), 2);
        Ok(())
    })
    .await
}
