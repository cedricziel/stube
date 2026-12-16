//! The discovery document's `search.source_types` member (photos-online-search task 1.3):
//! the same for every caller, and limited to the instance-enabled modules.

#![expect(
    clippy::unwrap_used,
    reason = "integration assertions unwrap only after asserting endpoint status"
)]

#[path = "parity/mod.rs"]
mod fixture;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;

mod discovery {
    mod tests {
        use super::super::fixture::{Fixture, SearchNotes};
        use serde_json::json;
        use stube_testkit::demo::Demo;

        #[tokio::test(flavor = "multi_thread")]
        async fn source_types_are_identical_for_every_caller() {
            let f = Fixture::with_modules(vec![Box::new(SearchNotes)]).await;
            let member = f.token("user", "core:read notes:read", "/api", f.home);

            let anonymous = f.rest("invalid", "GET", "/.well-known/stube", None);
            let authenticated = f.rest(&member, "GET", "/.well-known/stube", None);

            assert_eq!(anonymous.status, 200, "{}", anonymous.text);
            assert_eq!(authenticated.status, 200, "{}", authenticated.text);
            assert_eq!(anonymous.body, authenticated.body);
            assert_eq!(
                anonymous.body["search"]["source_types"],
                json!(["notes/note"])
            );
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn source_types_lists_only_instance_enabled_modules() {
            let f = Fixture::with_modules_and_env(
                vec![Box::new(Demo::new()), Box::new(SearchNotes)],
                &[("STUBE_MODULES__NOTES__ENABLED", "false")],
            )
            .await;

            let response = f.rest("invalid", "GET", "/.well-known/stube", None);

            assert_eq!(response.status, 200, "{}", response.text);
            assert!(response.body["search"].get("source_types").is_none());
            assert_eq!(response.body["search"]["full_text"], true);
            f.stop().await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn absent_source_types_member_is_backwards_compatible() {
            let f = Fixture::new().await;

            let response = f.rest("invalid", "GET", "/.well-known/stube", None);

            assert_eq!(response.status, 200, "{}", response.text);
            assert!(response.body["search"].get("source_types").is_none());
            assert_eq!(response.body["search"]["semantic_spaces"], json!([]));
            f.stop().await;
        }
    }
}
