//! The consent page names every bundled tool in German.

use stube::server;
use stube_sdk::mcp::ToolSpec;

#[test]
fn every_bundled_tool_has_german_words_for_the_consent_page() {
    let contributions = server::contributions_for(vec![
        Box::new(stube_calendar::Calendar::default()),
        Box::new(stube_contacts::Contacts::default()),
        Box::new(stube_files::Files::default()),
        Box::new(stube_music::Music::default()),
        Box::new(stube_photos::Photos::with_intelligence(
            stube_photos::reading::Reading::build,
        )),
        Box::new(stube_tables::Tables::default()),
        Box::new(stube_tasks::Tasks::default()),
        Box::new(stube_workflows::Workflows::default()),
    ])
    .unwrap();

    let missing: Vec<String> = contributions
        .get::<ToolSpec>()
        .filter(|(_, tool)| {
            tool.title_in.get("de").is_none_or(String::is_empty)
                || tool.may_always_confirm.is_some()
                    && !tool.may_always_confirm_in.contains_key("de")
        })
        .map(|(owner, tool)| format!("{owner}_{} | {}", tool.action, tool.title))
        .collect();

    assert_eq!(missing, Vec::<String>::new(), "{}", missing.len());
}
