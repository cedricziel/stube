//! The resource-server side of MCP (mcp-host design D8): the protected-resource metadata an
//! agent reads before it asks for a token, and the scopes a tool may require.

use axum::Json;
use axum::Router;
use axum::routing::get;
use serde_json::{Value, json};

/// The endpoint's path, as the challenge's `resource_metadata` names it.
pub const PROTECTED_RESOURCE_PATH: &str = "/.well-known/oauth-protected-resource/mcp";

/// The scopes a tool can require: the core's and every enabled module's read and write
/// scopes. Grants that only identity understands (`offline_access`, `instance:admin`) are
/// not MCP scopes and are left out.
#[must_use]
pub fn grantable_scopes<'a>(modules: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut scopes = vec![
        "core:read".to_owned(),
        "core:write".to_owned(),
        "core:admin".to_owned(),
    ];
    for module in modules {
        if module == stube_sdk::CORE_ID {
            continue;
        }
        scopes.push(format!("{module}:read"));
        scopes.push(format!("{module}:write"));
    }
    scopes
}

/// The RFC 9728 document for `public_url`'s `/mcp` resource.
#[must_use]
pub fn protected_resource_metadata(public_url: &str, modules: &[&'static str]) -> Value {
    let base = public_url.trim_end_matches('/');
    json!({
        "resource": format!("{base}/mcp"),
        "authorization_servers": [base],
        "bearer_methods_supported": ["header"],
        "resource_name": "Stube",
        "scopes_supported": grantable_scopes(modules.iter().copied()),
    })
}

/// The unauthenticated metadata route, serving the document for `modules`.
pub fn router(public_url: &str, modules: &[&'static str]) -> Router {
    let document = protected_resource_metadata(public_url, modules);
    Router::new().route(
        PROTECTED_RESOURCE_PATH,
        get(move || {
            let document = document.clone();
            async move { Json(document) }
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prm_lists_grantable_scopes_only() {
        let document =
            protected_resource_metadata("https://home.example.org", &["files", "photos"]);
        let scopes: Vec<&str> = document["scopes_supported"]
            .as_array()
            .unwrap()
            .iter()
            .map(|scope| scope.as_str().unwrap())
            .collect();

        for scope in [
            "core:read",
            "core:write",
            "core:admin",
            "files:read",
            "files:write",
            "photos:read",
            "photos:write",
        ] {
            assert!(scopes.contains(&scope), "missing `{scope}`: {scopes:?}");
        }
        assert!(!scopes.contains(&"offline_access"));
        assert!(!scopes.contains(&"instance:admin"));
        assert_eq!(document["resource"], "https://home.example.org/mcp");
        assert_eq!(
            document["authorization_servers"],
            json!(["https://home.example.org"])
        );
        assert_eq!(document["bearer_methods_supported"], json!(["header"]));
        assert_eq!(document["resource_name"], "Stube");
    }
}
