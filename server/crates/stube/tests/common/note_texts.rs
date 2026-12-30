//! What the tests that rename and move notes share.

use serde_json::{Value, json};

use crate::notes::Notes;
use crate::parity::Reply;

impl Notes {
    pub(crate) fn read(&self, id: &str) -> Value {
        let args = json!({"id": id});
        let read = self.f.mcp_call(&self.agent, "files_read", &args);
        assert!(read.structured()["content"].is_string(), "{}", read.text);
        read.structured().clone()
    }

    pub(crate) fn text(&self, id: &str) -> String {
        self.read(id)["content"].as_str().unwrap().to_owned()
    }

    pub(crate) fn book(&self) -> String {
        let book = self.folder(&self.home, "Notes");
        self.mark(&self.user, &book);
        book
    }
}

pub(crate) fn counts(reply: &Reply) -> (i64, i64) {
    let count = |field: &str| reply.body[field].as_i64().unwrap();
    (count("changed"), count("not_changed"))
}
