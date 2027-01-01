//! Unit tests for the run view mapping.

use super::*;

fn row(status: &str, uncertain: bool) -> RunRow {
    RunRow {
        id: Uuid::now_v7(),
        rule_id: Uuid::now_v7(),
        status: status.to_owned(),
        uncertain,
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
            let source = row(status, stored);
            let view = RunView::from_row(&source, true).unwrap();
            let RunView::Visible(view) = view else {
                panic!("{status}/{stored} must be visible");
            };
            assert_eq!(view.status, status);
            let uncertain = status == "running" || (status != "succeeded" && stored);
            assert_eq!(view.uncertain, uncertain, "uncertain for {status}/{stored}");
            let reason = match (status, uncertain) {
                ("cancelled", _) => Some("rule_changed"),
                ("stopped", _) => Some("access_ended"),
                ("failed", true) => Some("temporary_failure"),
                ("failed", false) => Some("not_accepted"),
                _ => None,
            };
            assert_eq!(view.reason, reason, "reason for {status}/{stored}");
            assert_eq!(view.created_at, format_time(at).unwrap());
            assert_eq!(view.updated_at, format_time(later).unwrap());
            assert_eq!(view.id.uuid(), source.id);
            assert_eq!(view.rule_id.uuid(), source.rule_id);
            assert!(view.available);
        }
    }

    let source = row("succeeded", false);
    let view = RunView::from_row(&source, false).unwrap();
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
