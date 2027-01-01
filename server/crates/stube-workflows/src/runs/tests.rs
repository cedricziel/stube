//! Unit tests for the run view mapping.

use super::*;

fn row(status: &str, uncertain: bool, refused: bool) -> RunRow {
    RunRow {
        id: Uuid::now_v7(),
        rule_id: Uuid::now_v7(),
        generation: 1,
        status: status.to_owned(),
        uncertain,
        retries: 0,
        refused,
        job_id: Some(Uuid::now_v7()),
        created_at: OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap(),
        updated_at: OffsetDateTime::from_unix_timestamp(1_700_000_100).unwrap(),
        collection_id: Some("stube:tables:collection:test".to_owned()),
        list_id: Some("stube:tasks:list:test".to_owned()),
    }
}

#[test]
fn run_view_from_row_covers_every_status_and_hidden() {
    let at = OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
    let later = OffsetDateTime::from_unix_timestamp(1_700_000_100).unwrap();
    for status in [
        "pending",
        "running",
        "succeeded",
        "failed",
        "cancelled",
        "stopped",
    ] {
        for stored in [false, true] {
            for refused in [false, true] {
                let source = row(status, stored, refused);
                let can_retry = status == "failed" && stored && !refused;
                let view =
                    RunView::from_row(&source, true, Shown::normal(&source), can_retry).unwrap();
                let RunView::Visible(view) = view else {
                    panic!("{status}/{stored}/{refused} must be visible");
                };
                assert_eq!(view.status, status);
                let uncertain = status == "running" || (status != "succeeded" && stored);
                assert_eq!(
                    view.uncertain, uncertain,
                    "uncertain for {status}/{stored}/{refused}"
                );
                let reason = match (status, uncertain, refused) {
                    ("cancelled", _, _) => Some("rule_changed"),
                    ("stopped", _, _) => Some("access_ended"),
                    ("failed", true, false) => Some("temporary_failure"),
                    ("failed", _, true) | ("failed", false, _) => Some("not_accepted"),
                    _ => None,
                };
                assert_eq!(
                    view.reason, reason,
                    "reason for {status}/{stored}/{refused}"
                );
                let retryable = match status {
                    "failed" => stored && !refused,
                    "pending" | "running" => !refused,
                    _ => false,
                };
                assert_eq!(view.can_retry, can_retry);
                assert_eq!(
                    retryable_run(&source, true),
                    retryable,
                    "retryable {status}/{stored}/{refused}"
                );
                assert_eq!(view.created_at, format_time(at).unwrap());
                assert_eq!(view.updated_at, format_time(later).unwrap());
                assert_eq!(view.id.uuid(), source.id);
                assert_eq!(view.rule_id.uuid(), source.rule_id);
                assert!(view.available);
            }
        }
    }

    let source = row("succeeded", false, false);
    let view = RunView::from_row(&source, false, Shown::normal(&source), true).unwrap();
    let RunView::Hidden(view) = view else {
        panic!("unavailable run must be hidden");
    };
    assert_eq!(view.id.uuid(), source.id);
    assert_eq!(view.rule_id.uuid(), source.rule_id);
    assert!(!view.available);
    assert_eq!(view.status, "stopped");
    let json = serde_json::to_value(RunView::Hidden(view)).unwrap();
    assert_eq!(json.as_object().unwrap().len(), 4);
    assert!(json.get("reason").is_none());
    assert!(json.get("uncertain").is_none());
    assert!(json.get("created_at").is_none());
    assert!(json.get("updated_at").is_none());
}

#[test]
fn interrupted_runs_show_the_new_reason_and_uncertainty() {
    let running = row("running", false, false);
    let shown = Shown::interrupted(&running);
    assert_eq!(shown.status, "failed");
    assert_eq!(shown.reason, Some("interrupted"));
    assert!(shown.uncertain);

    let pending = row("pending", false, false);
    let shown = Shown::interrupted(&pending);
    assert_eq!(shown.status, "failed");
    assert_eq!(shown.reason, Some("interrupted"));
    assert!(!shown.uncertain);

    let marked = row("pending", true, false);
    let shown = Shown::interrupted(&marked);
    assert!(shown.uncertain);
}

#[test]
fn refused_failed_runs_cannot_be_retried_even_when_marked_uncertain() {
    let refused = row("failed", true, true);
    assert!(!retryable_run(&refused, true));
    let shown = Shown::normal(&refused);
    assert_eq!(shown.status, "failed");
    assert_eq!(shown.reason, Some("not_accepted"));
    assert!(shown.uncertain);

    let temporary = row("failed", true, false);
    assert!(retryable_run(&temporary, true));
}
