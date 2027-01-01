//! Unit tests for the rules service.

use super::*;

#[test]
fn label_is_trimmed_and_validated_without_echoing_it() {
    assert_eq!(clean_label("  Oat milk  ").unwrap(), "Oat milk");
    let accepted = "a".repeat(200);
    assert_eq!(clean_label(&accepted).unwrap(), accepted);
    let long = "a".repeat(201);
    for bad in ["", "   ", "\n", "one\ntwo", long.as_str()] {
        let error = clean_label(bad).unwrap_err();
        assert_eq!(error.status(), 400);
        let text = serde_json::to_string(&error).unwrap();
        if !bad.trim().is_empty() {
            assert!(!text.contains(bad.trim()), "{text}");
        }
    }
    assert!(
        !serde_json::to_string(&clean_label(&long).unwrap_err())
            .unwrap()
            .contains(&long)
    );
}

#[test]
fn action_input_names_only_the_list_and_label() {
    let list = GlobalId::from_parts("tasks", "list", Uuid::now_v7()).unwrap();
    let input = action_input(&list, "Oat milk");
    assert_eq!(
        input,
        json!({"list_id": list.to_string(), "label": "Oat milk"})
    );
}

#[test]
fn debug_hides_rule_values() {
    let rule = NewRule {
        collection_id: GlobalId::from_parts("tables", "collection", Uuid::now_v7()).unwrap(),
        row_id: GlobalId::from_parts("tables", "record", Uuid::now_v7()).unwrap(),
        stock_field_id: GlobalId::from_parts("tables", "field", Uuid::now_v7()).unwrap(),
        minimum_field_id: GlobalId::from_parts("tables", "field", Uuid::now_v7()).unwrap(),
        list_id: GlobalId::from_parts("tasks", "list", Uuid::now_v7()).unwrap(),
        label: "Secret label".into(),
    };
    let text = format!("{rule:?}");
    assert_eq!(text, "NewRule(..)");
}
