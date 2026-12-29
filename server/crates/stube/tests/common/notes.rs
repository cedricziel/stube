//! What the tests of notebooks and notes share.

use serde_json::{Value, json};
use stube_sdk::AccountId;

use crate::parity::{Fixture, Reply};

const SCOPES: &str = "core:read core:write files:read files:write";
pub(crate) const BOOKS: &str = "/api/files/v1/notebooks";

pub(crate) struct Notes {
    pub(crate) f: Fixture,
    pub(crate) user: String,
    pub(crate) agent: String,
    pub(crate) home: String,
}

pub(crate) fn local(id: &Value) -> &str {
    id.as_str().unwrap().rsplit(':').next().unwrap()
}

impl Notes {
    pub(crate) async fn new() -> Self {
        let f = Fixture::with_modules_and_env(
            vec![Box::new(stube_files::Files::default())],
            &[("STUBE_MODULES__FILES__ENABLED", "true")],
        )
        .await;
        let user = f.token("user", SCOPES, "/api", f.home);
        let agent = f.token("agent", SCOPES, "/mcp", f.home);
        let spaces = f.rest(&user, "GET", "/api/files/v1/spaces", None);
        let home = spaces.body["items"][0]["root"].as_str().unwrap().to_owned();
        Self {
            f,
            user,
            agent,
            home,
        }
    }

    pub(crate) fn folder(&self, parent: &str, name: &str) -> String {
        let made = self.f.rest(
            &self.user,
            "POST",
            "/api/files/v1/folders",
            Some(json!({"parent": parent, "name": name})),
        );
        assert_eq!(made.status, 201, "{}", made.text);
        made.body["id"].as_str().unwrap().to_owned()
    }

    pub(crate) fn note(&self, parent: &str, name: &str, text: &str) -> String {
        let args = json!({"parent": parent, "name": name, "content": text});
        let made = self.f.mcp_call(&self.agent, "files_write", &args);
        made.structured()["id"].as_str().unwrap().to_owned()
    }

    /// A note of any length, sent like the app does.
    pub(crate) fn upload(&self, parent: &str, name: &str, text: &str) -> String {
        let headers = [
            ("Upload-Complete", "?1".to_owned()),
            ("Upload-Length", text.len().to_string()),
            ("Content-Type", "text/markdown".to_owned()),
        ];
        let sent =
            self.f
                .rest_with_headers(&self.user, "POST", "/api/v1/uploads", &headers, Some(text));
        assert_eq!(sent.status, 201, "{}", sent.text);
        let body = json!({"parent": parent, "name": name, "blob": sent.body["blake3"]});
        let path = "/api/files/v1/files";
        let made = self
            .f
            .rest_with_idempotency(&self.user, "POST", path, Some(body), name);
        assert_eq!(made.status, 201, "{}", made.text);
        made.body["id"].as_str().unwrap().to_owned()
    }

    pub(crate) fn mark(&self, token: &str, folder: &str) -> Reply {
        self.f
            .rest(token, "POST", BOOKS, Some(json!({"folder": folder})))
    }

    pub(crate) fn share(&self, object: &str, with: AccountId, role: &str) -> String {
        let subject = format!("stube:core:account:{}", with.uuid());
        let made = self.f.rest(
            &self.user,
            "POST",
            "/api/v1/shares",
            Some(json!({"object": object, "subject": subject, "role": role})),
        );
        assert_eq!(made.status, 201, "{}", made.text);
        made.body["id"].as_str().unwrap().to_owned()
    }

    pub(crate) fn trash(&self, id: &str) {
        let path = format!("/api/files/v1/nodes/{}", local(&json!(id)));
        assert_eq!(self.f.rest(&self.user, "DELETE", &path, None).status, 204);
    }

    pub(crate) async fn other(&self) -> (AccountId, String, String) {
        let account = self.f.new_member().await;
        self.f.approve_account(account).await;
        (
            account,
            self.f.token_for(account, "user", SCOPES, "/api"),
            self.f.token_for(account, "agent", SCOPES, "/mcp"),
        )
    }
}
