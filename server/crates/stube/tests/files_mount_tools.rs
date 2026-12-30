//! The assistant's tools for mounted folders give the result of the REST routes and refuse
//! the same people (manage-mounts D5, task 3.1).
#![cfg(feature = "files")]
#![expect(clippy::unwrap_used, reason = "failed fixture setup fails the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use parity::{Fixture, Reply};
use serde_json::{Value, json};

const SCOPES: &str = "core:read core:write files:read files:write";
const MOUNTS: &str = "/api/files/v1/mounts";
const FORBIDDEN: &str = "urn:stube:problem:forbidden";

struct World {
    f: Fixture,
    user: String,
    agent: String,
    home: String,
    disk: tempfile::TempDir,
}

impl World {
    /// A household whose owner may attach `media` and `scans`.
    async fn new() -> Self {
        let disk = tempfile::tempdir().unwrap();
        let mut env = vec![(
            "STUBE_MODULES__FILES__ENABLED".to_owned(),
            "true".to_owned(),
        )];
        for mount in ["MEDIA", "SCANS"] {
            let path = disk.path().canonicalize().unwrap().join(mount);
            std::fs::create_dir(&path).unwrap();
            std::fs::write(path.join("a.txt"), b"a").unwrap();
            let at = format!("STUBE_MODULES__FILES__EXTERNAL_MOUNTS__{mount}__");
            env.extend([
                (format!("{at}PATH"), path.display().to_string()),
                (format!("{at}READ_ONLY"), "true".to_owned()),
                (format!("{at}HOUSEHOLDS"), r#"["*"]"#.to_owned()),
                (format!("{at}WATCH"), "false".to_owned()),
            ]);
        }
        // The fixture keeps the names of its variables for the life of the process.
        let env: Vec<(&'static str, String)> = env
            .into_iter()
            .map(|(name, value)| (&*name.leak(), value))
            .collect();
        let env: Vec<_> = env
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        let files: Box<dyn stube_sdk::Module> = Box::new(stube_files::Files::default());
        let f = Fixture::with_modules_and_env(vec![files], &env).await;
        f.own_home().await;
        let user = f.token("user", SCOPES, "/api", f.home);
        let agent = f.token("agent", SCOPES, "/mcp", f.home);
        let spaces = f.rest(&user, "GET", "/api/files/v1/spaces", None);
        let home = spaces.body["items"][0]["root"].as_str().unwrap().to_owned();
        Self {
            f,
            user,
            agent,
            home,
            disk,
        }
    }

    fn attach_args(&self, mount: &str) -> Value {
        json!({"config_id": mount, "parent": self.home, "name": mount})
    }

    /// The question that `tool` puts to the person before it runs.
    fn question(&self, agent: &str, tool: &str, args: &Value) -> String {
        let capabilities = json!({"elicitation": {"form": {}}});
        let asked = self.f.mcp_call_as(agent, tool, args, &capabilities);
        asked.body["result"]["inputRequests"]["confirm"].to_string()
    }

    /// Calls `tool` and answers its question with `accept`.
    fn confirmed(&self, agent: &str, tool: &str, args: &Value, accept: bool) -> Reply {
        let capabilities = json!({"elicitation": {"form": {}}});
        let asked = self.f.mcp_call_as(agent, tool, args, &capabilities);
        assert_eq!(
            asked.body["result"]["resultType"], "input_required",
            "{}",
            asked.text
        );
        let answer = if accept {
            json!({"action": "accept", "content": {"confirm": true}})
        } else {
            json!({"action": "decline"})
        };
        let params = json!({
            "arguments": args,
            "requestState": asked.body["result"]["requestState"],
            "inputResponses": {"confirm": answer},
        });
        self.f.mcp_call_params(agent, tool, params, &capabilities)
    }

    fn mounts(&self) -> Vec<Value> {
        let listed = self.f.rest(&self.user, "GET", MOUNTS, None);
        assert_eq!(listed.status, 200, "{}", listed.text);
        listed.body["items"].as_array().unwrap().clone()
    }

    fn path(id: &Value) -> String {
        format!("{MOUNTS}/{}", id.as_str().unwrap())
    }
}

/// `value` without what names this one object or changes while a scan runs.
fn shape(value: &Value) -> Value {
    let mut value = value.clone();
    let fields = value.as_object_mut().unwrap();
    for name in [
        "id",
        "folder",
        "config_id",
        "job",
        "state",
        "entries",
        "last_scan",
        "last_scan_at",
    ] {
        if let Some(field) = fields.get_mut(name) {
            *field = Value::Null;
        }
    }
    value
}

#[tokio::test(flavor = "multi_thread")]
async fn the_tools_give_the_result_of_the_routes() {
    let w = World::new().await;
    let attach = |mount: &str| {
        let args = Some(w.attach_args(mount));
        w.f.rest_with_idempotency(&w.user, "POST", MOUNTS, args, mount)
    };
    let rest = attach("media");
    assert_eq!(rest.status, 201, "{}", rest.text);
    let tool = w.confirmed(
        &w.agent,
        "files_mount_attach",
        &w.attach_args("scans"),
        true,
    );
    assert_eq!(shape(tool.structured()), shape(&rest.body), "{}", tool.text);
    assert_eq!(tool.structured()["config_id"], "scans");

    // A scan may end between the two lists.
    let same = (0..20).any(|_| {
        let listed = w.f.mcp_call(&w.agent, "files_mounts", &json!({}));
        listed.structured()["items"] == json!(w.mounts())
    });
    assert!(same);
    let available =
        w.f.rest(&w.user, "GET", &format!("{MOUNTS}/available"), None);
    let listed = w.f.mcp_call(&w.agent, "files_mounts", &json!({}));
    assert_eq!(listed.structured()["available"], available.body["items"]);
    let disk = w.disk.path().file_name().unwrap().to_str().unwrap();
    for answer in [&tool, &listed] {
        assert!(!answer.text.contains(disk), "{}", answer.text);
    }

    let id = json!({"id": tool.structured()["id"]});
    let scan = format!("{}/scan", World::path(&rest.body["id"]));
    let rest_scan = w.f.rest(&w.user, "POST", &scan, None);
    assert_eq!(rest_scan.status, 202, "{}", rest_scan.text);
    let scanned = w.f.mcp_call(&w.agent, "files_mount_scan", &id);
    assert_eq!(shape(scanned.structured()), shape(&rest_scan.body));

    let change = json!({"background_reading": false});
    let path = World::path(&rest.body["id"]);
    let changed = w.f.rest(&w.user, "PATCH", &path, Some(change.clone()));
    assert_eq!(changed.status, 200, "{}", changed.text);
    assert_eq!(changed.body["background_reading"], false);
    let mut args = id.clone();
    args["background_reading"] = json!(false);
    let tool = w.f.mcp_call(&w.agent, "files_mount_reading", &args);
    assert_eq!(
        shape(tool.structured()),
        shape(&changed.body),
        "{}",
        tool.text
    );
    let off = |mount: &Value| mount["background_reading"] == false;
    assert!(w.mounts().iter().all(off));

    let detach = World::path(&rest.body["id"]);
    let rest =
        w.f.rest_with_idempotency(&w.user, "DELETE", &detach, None, "off");
    assert_eq!(rest.status, 202, "{}", rest.text);
    let mut args = id.clone();
    args["idempotency_key"] = json!("detach");
    let tool = w.confirmed(&w.agent, "files_mount_detach", &args, true);
    assert_eq!(shape(tool.structured()), shape(&rest.body), "{}", tool.text);
    // Nothing runs again, so nobody is asked again.
    let again = w.f.mcp_call(&w.agent, "files_mount_detach", &args);
    assert_eq!(again.structured(), tool.structured());
    w.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn attaching_and_detaching_wait_for_the_person() {
    let w = World::new().await;
    let mut args = w.attach_args("media");
    args["name"] = json!("Films");
    let asked = w.question(&w.agent, "files_mount_attach", &args);
    assert!(asked.contains("media, shown in Files as Films"), "{asked}");
    let refused = w.f.mcp_call(&w.agent, "files_mount_attach", &args);
    assert_eq!(
        refused.tool_problem()["type"],
        "urn:stube:problem:mcp:confirmation-required"
    );
    w.confirmed(&w.agent, "files_mount_attach", &args, false);
    assert_eq!(w.mounts(), Vec::<Value>::new());

    w.confirmed(&w.agent, "files_mount_attach", &args, true);
    let args = json!({"id": w.mounts()[0]["id"], "idempotency_key": "off"});
    let asked = w.question(&w.agent, "files_mount_detach", &args);
    assert!(asked.contains("Films"), "{asked}");
    w.confirmed(&w.agent, "files_mount_detach", &args, false);
    assert_ne!(w.mounts()[0]["state"], "detaching");
    w.f.stop().await;
}

/// The question names the folder by its ID, so an ID it cannot read asks nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_mount_id_written_another_way_is_refused_before_the_question() {
    let w = World::new().await;
    let args = w.attach_args("media");
    w.confirmed(&w.agent, "files_mount_attach", &args, true);
    let mount = w.mounts()[0].clone();
    let uuid = mount["id"].as_str().unwrap().rsplit(':').next().unwrap();
    for other in [
        uuid.to_uppercase(),
        uuid.replace('-', ""),
        format!("{{{uuid}}}"),
        format!("urn:uuid:{uuid}"),
    ] {
        let id = format!("stube:files:mount:{other}");
        for tool in ["files_mount_detach", "files_mount_scan"] {
            let args = json!({"id": id, "idempotency_key": "off"});
            assert_eq!(w.question(&w.agent, tool, &args), "null", "{tool} {id}");
            let refused = w.f.mcp_call(&w.agent, tool, &args);
            assert_eq!(refused.tool_problem()["status"], 400, "{}", refused.text);
        }
    }
    for other in [uuid.to_uppercase(), uuid.replace('-', "")] {
        let path = format!("{MOUNTS}/stube:files:mount:{other}");
        assert_eq!(w.f.rest(&w.user, "GET", &path, None).status, 404, "{path}");
    }
    // A question about a mount that is not there still says which one was meant.
    let unknown = format!("stube:files:mount:{}", uuid::Uuid::now_v7());
    let args = json!({"id": unknown, "idempotency_key": "off"});
    let asked = w.question(&w.agent, "files_mount_detach", &args);
    assert!(asked.contains(&unknown), "{asked}");
    assert_ne!(w.mounts()[0]["state"], "detaching");
    w.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_member_and_another_household_are_refused_as_over_rest() {
    let w = World::new().await;
    let made = w.confirmed(
        &w.agent,
        "files_mount_attach",
        &w.attach_args("media"),
        true,
    );
    let id = made.structured()["id"].clone();
    let member = w.f.new_member().await;
    w.f.approve_account(member).await;
    let (user, agent) = (
        w.f.token_for(member, "user", SCOPES, "/api"),
        w.f.token_for(member, "agent", SCOPES, "/mcp"),
    );

    let rest = w.f.rest(&user, "GET", MOUNTS, None);
    assert_eq!((rest.status, rest.problem()), (403, FORBIDDEN));
    let mut calls = vec![
        w.f.mcp_call(&agent, "files_mounts", &json!({})),
        w.f.mcp_call(&agent, "files_mount_scan", &json!({"id": id})),
        w.f.mcp_call(
            &agent,
            "files_mount_reading",
            &json!({"id": id, "background_reading": false}),
        ),
        w.confirmed(&agent, "files_mount_attach", &w.attach_args("scans"), true),
    ];
    let detach = json!({"id": id, "idempotency_key": "off"});
    // What a folder is called and whether it exists stay with the household's admins.
    for (tool, args, unknown) in [
        (
            "files_mount_attach",
            w.attach_args("media"),
            w.attach_args("nothing"),
        ),
        (
            "files_mount_detach",
            detach.clone(),
            json!({"id": format!("stube:files:mount:{}", uuid::Uuid::now_v7()), "idempotency_key": "off"}),
        ),
    ] {
        let (asked, about) = (w.question(&agent, tool, &args), args.to_string());
        let other = w.question(&agent, tool, &unknown);
        let plain = |asked: &str, id: &Value| asked.replace(id.as_str().unwrap_or("-"), "ID");
        let named = |asked: &str| asked.replace("nothing", "media");
        assert_eq!(
            plain(&asked, &args["id"]),
            named(&plain(&other, &unknown["id"])),
            "{about}"
        );
    }
    calls.push(w.confirmed(&agent, "files_mount_detach", &detach, true));
    for call in calls {
        assert_eq!(call.tool_problem()["type"], FORBIDDEN, "{}", call.text);
        assert!(!call.text.contains("media"), "{}", call.text);
    }

    // The owner is a plain member of the other household.
    w.f.join_other().await;
    let other = w.f.token("agent", SCOPES, "/mcp", w.f.other);
    w.f.approve_client_in(w.f.account, parity::CLIENT, w.f.other)
        .await;
    let listed = w.f.mcp_call(&other, "files_mounts", &json!({}));
    assert_eq!(listed.tool_problem()["type"], FORBIDDEN, "{}", listed.text);
    assert_eq!(w.mounts().len(), 1);
    assert_ne!(w.mounts()[0]["state"], "detaching");
    assert_eq!(w.mounts()[0]["background_reading"], true);
    w.f.stop().await;
}

/// A repeated call gives its result only to someone who still manages the household.
#[tokio::test(flavor = "multi_thread")]
async fn a_repeated_call_is_checked_again() {
    let w = World::new().await;
    let mut args = w.attach_args("media");
    args["idempotency_key"] = json!("on");
    let made = w.confirmed(&w.agent, "files_mount_attach", &args, true);
    let again = w.f.mcp_call(&w.agent, "files_mount_attach", &args);
    assert_eq!(again.structured(), made.structured());
    w.f.admin_sql(&["UPDATE core.memberships SET role = 'member'"])
        .await;

    let refused = w.f.mcp_call(&w.agent, "files_mount_attach", &args);

    assert_eq!(
        refused.tool_problem()["type"],
        FORBIDDEN,
        "{}",
        refused.text
    );
    w.f.stop().await;
}
