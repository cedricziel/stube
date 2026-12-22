//! A bad background activity provider costs only itself: the server starts, the UI
//! manifest lists the good one and the module's routes still answer.

#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use axum::http::Method;
use axum::routing::get;
use parity::Fixture;
use stube_sdk::background_activity::{Audience, BackgroundActivityProvider};
use stube_sdk::mcp::{ToolAnnotations, ToolSpec};
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::{Capability, Contributions, Manifest, Module, ModuleError, RouteSpec};

/// A module with a status read, its tool and providers naming the read of `reads`.
struct Part {
    id: &'static str,
    reads: &'static [&'static str],
}

impl Module for Part {
    fn manifest(&self) -> Manifest {
        Manifest::new(self.id, "0.1.0")
            .contract("^1.9")
            .capabilities(&[Capability::Mcp])
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        let id = self.id;
        contributions.add(RouteSpec::new(
            1,
            Method::GET,
            "/status",
            get(|| async { "{}" }),
            OperationBuilder::new()
                .operation_id(Some(format!("{id}Status")))
                .build(),
        ));
        contributions.add(
            ToolSpec::builder("status", "Status", "Reads the status")
                .input_schema(serde_json::json!({"type": "object"}))
                .output_schema(serde_json::json!({"type": "object"}))
                .annotations(ToolAnnotations::new(true, false, true, false))
                .rest_counterpart("GET", "/status")
                .build()
                .map_err(|e| ModuleError(e.to_string()))?,
        );
        for read in self.reads {
            contributions.add(BackgroundActivityProvider::new(
                format!("{id}.work"),
                "Work",
                "folder",
                Audience::ModuleReader,
                format!("/api/{read}/v1/status"),
                format!("{id}_status"),
            ));
        }
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn invalid_provider_is_dropped_and_the_server_starts() {
    // `broken` names another module's read; `chores` does too, before its good one.
    let fixture = Fixture::with_modules(vec![
        Box::new(Part {
            id: "broken",
            reads: &["chores"],
        }),
        Box::new(Part {
            id: "chores",
            reads: &["broken", "chores"],
        }),
    ])
    .await;
    let token = fixture.token(
        "user",
        "core:read broken:read chores:read",
        "/api",
        fixture.home,
    );

    let manifest = fixture.rest(&token, "GET", "/api/v1/ui/manifest", None);
    assert_eq!(manifest.status, 200, "{}", manifest.text);
    let listed: Vec<_> = manifest.body["modules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|module| (&module["id"], &module["background_activity"]["read"]))
        .collect();
    assert_eq!(
        serde_json::json!(listed),
        serde_json::json!([["broken", null], ["chores", "/api/chores/v1/status"]])
    );
    let status = fixture.rest(&token, "GET", "/api/broken/v1/status", None);
    assert_eq!(status.status, 200, "{}", status.text);
}
