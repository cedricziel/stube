//! A component that misbehaves ends its own call and nothing else.
#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use std::sync::Arc;
use std::time::{Duration, Instant};

use stube_sdk::{Jti, Principal, PrincipalKind, Scopes};
use stube_testkit::fakes::NoRecords;
use stube_wasm::{CallError, Caller, Host, Limits, LoadError, Loaded, Rights};

/// Built for the first contract with a `wasm-module` world; see `components/README.md`.
const FIRST_CONTRACT: &[u8] = include_bytes!("components/contract-1.63.wasm");

fn load(limits: Limits) -> Loaded {
    Host::new(limits).unwrap().load(FIRST_CONTRACT).unwrap()
}

/// These actions do not use Records.
fn nobody() -> Caller {
    Caller {
        records: Arc::new(NoRecords),
        actor: Principal::mint(PrincipalKind::User, Jti::new("nobody"), Scopes::default()),
        rights: Rights::Read,
    }
}

fn quick() -> Limits {
    Limits {
        time: Duration::from_millis(400),
        ..Limits::default()
    }
}

#[tokio::test]
async fn component_from_the_first_contract_still_loads() {
    let module = load(Limits::default());
    assert_eq!(
        module.call(nobody(), "echo", "drill").await.unwrap().result,
        "drill"
    );
    assert!(matches!(
        module.call(nobody(), "unknown", "").await,
        Err(CallError::Refused { status: 404, .. })
    ));
}

#[tokio::test]
async fn component_reaches_its_call() {
    let module = load(Limits::default());
    let cancelled = module.call(nobody(), "progress", "").await.unwrap();
    assert_eq!(cancelled.result, "false");
}

/// One thread runs everything here, so a loop that never yields would stop the test.
#[tokio::test(flavor = "current_thread")]
async fn endless_loop_ends_at_the_deadline_while_others_run() {
    let module = load(quick());
    let start = Instant::now();
    let looping = tokio::spawn({
        let module = module.clone();
        async move { module.call(nobody(), "loop", "").await }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        module
            .call(nobody(), "echo", "still here")
            .await
            .unwrap()
            .result,
        "still here"
    );
    assert!(!looping.is_finished(), "the other call ran beside the loop");
    assert!(matches!(looping.await.unwrap(), Err(CallError::TimedOut)));
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn waiting_for_a_turn_counts_as_time() {
    let module = load(Limits {
        calls: 1,
        ..quick()
    });
    let (first, second) = tokio::join!(
        module.call(nobody(), "loop", ""),
        module.call(nobody(), "loop", "")
    );
    assert!(matches!(first, Err(CallError::TimedOut)));
    assert!(matches!(second, Err(CallError::TimedOut)));
    // Both gave their turn back.
    assert_eq!(
        module.call(nobody(), "echo", "next").await.unwrap().result,
        "next"
    );
}

#[tokio::test]
async fn memory_limit_ends_only_the_call() {
    let module = load(Limits::default());
    // A 32-bit memory could hold both, so only the limit of 64 MiB tells them apart.
    assert_eq!(
        module.call(nobody(), "hold", "50").await.unwrap().result,
        "52428800"
    );
    for (action, arguments) in [("hold", "70"), ("fill", "")] {
        assert!(matches!(
            module.call(nobody(), action, arguments).await,
            Err(CallError::Failed)
        ));
    }
    assert_eq!(
        module.call(nobody(), "echo", "next").await.unwrap().result,
        "next"
    );
}

/// Each asks for memory of the server that its own memories do not show.
#[test]
fn component_made_of_too_much_is_refused() {
    let instances = |module: &str, count: usize| {
        let each = "(core instance (instantiate $m))".repeat(count);
        wat::parse_str(format!("(component (core module $m {module}) {each})")).unwrap()
    };
    let globals = "(global i64 (i64.const 0))".repeat(100_000);
    let host = Host::new(Limits::default()).unwrap();
    for (component, part) in [
        (instances("", 17), "core module instances"),
        (instances("(memory 0)", 3), "linear memories"),
        (instances("(table 0 funcref)", 17), "core module instances"),
        (instances(&"(table 0 funcref)".repeat(9), 2), "tables"),
        (instances(&globals, 1), "bytes"),
        (instances(&globals[..globals.len() / 5], 8), "bytes"),
        (instances("(memory 1025)", 1), "memory"),
    ] {
        let error = host.load(&component).unwrap_err().to_string();
        assert!(error.contains(part), "{part}: {error}");
    }
}

#[tokio::test]
async fn trap_hides_its_text_and_next_call_works() {
    let module = load(Limits::default());
    let error = module.call(nobody(), "trap", "").await.unwrap_err();
    assert!(!format!("{error} {error:?}").contains("secret"));
    assert_eq!(
        module.call(nobody(), "echo", "next").await.unwrap().result,
        "next"
    );
}

#[tokio::test]
async fn nothing_stays_from_one_call_to_the_next() {
    let module = load(Limits::default());
    assert_eq!(
        module.call(nobody(), "count", "").await.unwrap().result,
        "0"
    );
    assert_eq!(
        module.call(nobody(), "count", "").await.unwrap().result,
        "0"
    );
}

#[tokio::test]
async fn oversized_messages_are_refused() {
    let module = load(Limits::default());
    assert_eq!(
        module
            .call(nobody(), "answer", "1000")
            .await
            .unwrap()
            .result
            .len(),
        1000
    );
    assert!(matches!(
        module.call(nobody(), "answer", "2000000").await,
        Err(CallError::Failed)
    ));
    let long = "x".repeat((1 << 20) + 1);
    assert!(matches!(
        module.call(nobody(), "echo", &long).await,
        Err(CallError::TooLarge)
    ));
}

#[test]
fn component_with_a_wasi_import_is_refused() {
    let component = wat::parse_str(
        r#"(component (import "wasi:clocks/monotonic-clock@0.2.0" (instance
            (export "now" (func (result u64))))))"#,
    )
    .unwrap();
    let error = Host::new(Limits::default())
        .unwrap()
        .load(&component)
        .unwrap_err();
    assert!(
        matches!(&error, LoadError::Import(name) if name == "wasi:clocks/monotonic-clock@0.2.0"),
        "{error}"
    );
}

#[test]
fn unusable_files_are_refused() {
    let host = Host::new(Limits {
        component: 100,
        ..Limits::default()
    })
    .unwrap();
    assert!(matches!(
        host.load(&[0; 101]),
        Err(LoadError::TooLarge { .. })
    ));
    assert!(matches!(
        host.load(b"not a component"),
        Err(LoadError::Invalid(_))
    ));
    // A component without the exports of the world.
    let empty = wat::parse_str("(component)").unwrap();
    assert!(matches!(host.load(&empty), Err(LoadError::Invalid(_))));
}
