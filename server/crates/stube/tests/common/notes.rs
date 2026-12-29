//! What the tests of notebooks and notes share.

use serde_json::{Value, json};

use crate::parity::Fixture;

pub(crate) const SCOPES: &str = "core:read core:write files:read files:write";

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

    pub(crate) fn note(&self, parent: &str, name: &str, text: &str) -> String {
        let args = json!({"parent": parent, "name": name, "content": text});
        let made = self.f.mcp_call(&self.agent, "files_write", &args);
        made.structured()["id"].as_str().unwrap().to_owned()
    }

    pub(crate) fn trash(&self, id: &str) {
        let path = format!("/api/files/v1/nodes/{}", local(&json!(id)));
        assert_eq!(self.f.rest(&self.user, "DELETE", &path, None).status, 204);
    }
}
