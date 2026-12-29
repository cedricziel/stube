//! Notes that several people and an assistant change (notes-daily-use D5). The page of a note
//! ticks a checkbox through the upload and content routes; these are its requests.
#![cfg(feature = "files")]
#![expect(clippy::unwrap_used, reason = "failed fixture setup fails the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[expect(dead_code, reason = "helpers the other test binaries use")]
#[path = "common/notes.rs"]
mod notes;
#[path = "parity/mod.rs"]
mod parity;

use notes::{Notes, local};
use parity::Reply;
use serde_json::json;

impl Notes {
    fn read(&self, agent: &str, id: &str) -> (String, String) {
        let read = self.f.mcp_call(agent, "files_read", &json!({"id": id}));
        let read = read.structured();
        let text = |name: &str| read[name].as_str().unwrap().to_owned();
        (text("content"), text("content_etag"))
    }

    /// Saves `text` as the page does.
    fn tick(&self, token: &str, id: &str, etag: &str, text: &str, key: &str) -> Reply {
        let headers = [
            ("Upload-Complete", "?1".to_owned()),
            ("Upload-Length", text.len().to_string()),
        ];
        let bytes = Some(text);
        let upload = self
            .f
            .rest_with_headers(token, "POST", "/api/v1/uploads", &headers, bytes);
        assert_eq!(upload.status, 201, "{}", upload.text);
        let body = json!({"blob": upload.body["blake3"], "media_type": "text/markdown"});
        let headers = [
            ("Content-Type", "application/json".to_owned()),
            ("If-Match", etag.to_owned()),
            ("Idempotency-Key", format!("\"{key}\"")),
        ];
        let path = format!("/api/files/v1/files/{}/content", local(&json!(id)));
        self.f
            .rest_with_headers(token, "PUT", &path, &headers, Some(&body.to_string()))
    }

    fn versions(&self, id: &str) -> usize {
        let path = format!("/api/files/v1/files/{}/versions", local(&json!(id)));
        let reply = self.f.rest(&self.user, "GET", &path, None);
        assert_eq!(reply.status, 200, "{}", reply.text);
        reply.body["items"].as_array().unwrap().len()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tick_and_files_replace_keep_each_others_change() {
    let n = Notes::new().await;
    let (partner, theirs, _) = n.other().await;
    let (viewer, looks, _) = n.other().await;
    let (_, stranger, _) = n.other().await;
    let id = n.note(&n.home, "Shop.md", "- [ ] Milk\n- [ ] Eggs\n");
    n.share(&id, partner, "editor");
    n.share(&id, viewer, "viewer");
    let (_, first) = n.read(&n.agent, &id);

    // The assistant adds a line while the partner has the list open.
    let added = "- [ ] Tea\n- [ ] Milk\n- [ ] Eggs\n";
    let args = json!({"id": id, "content": added, "if_match": first, "idempotency_key": "tea"});
    let replaced = n.f.mcp_call(&n.agent, "files_replace", &args);
    assert!(!replaced.structured().is_null(), "{}", replaced.text);
    let late = n.tick(&theirs, &id, &first, "- [x] Milk\n- [ ] Eggs\n", "late");
    assert_eq!(late.status, 412, "{}", late.text);
    assert_eq!(late.body["type"], "urn:stube:problem:precondition-failed");
    assert_eq!(n.read(&n.agent, &id).0, added);

    // The page ticks the line in the newer text. A second try with the same key is the same save.
    let (_, second) = n.read(&n.agent, &id);
    let ticked = added.replace("[ ] Milk", "[x] Milk");
    let before = n.versions(&id);
    for _ in 0..2 {
        let saved = n.tick(&theirs, &id, &second, &ticked, "milk");
        assert_eq!(saved.status, 200, "{}", saved.text);
    }
    assert_eq!(n.versions(&id), before + 1);
    let (text, third) = n.read(&n.agent, &id);
    assert_eq!(text, ticked);

    // And the assistant does not write over the tick.
    let args =
        json!({"id": id, "content": "- [ ] Tea\n", "if_match": second, "idempotency_key": "old"});
    let refused = n.f.mcp_call(&n.agent, "files_replace", &args);
    assert!(
        refused.text.contains("precondition-failed"),
        "{}",
        refused.text
    );

    for (token, status, kind) in [(&looks, 403, "forbidden"), (&stranger, 404, "not-found")] {
        let denied = n.tick(token, &id, &third, "- [x] Tea\n", kind);
        assert_eq!(denied.status, status, "{}", denied.text);
        assert_eq!(denied.body["type"], format!("urn:stube:problem:{kind}"));
    }
    assert_eq!(n.read(&n.agent, &id).0, ticked);
    n.f.stop().await;
}
