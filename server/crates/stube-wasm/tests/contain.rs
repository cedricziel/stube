//! A component that misbehaves ends its own call and nothing else.
#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use std::time::{Duration, Instant};

use stube_wasm::{CallError, Host, Limits, LoadError, Loaded};

/// Built for the first contract with a `wasm-module` world; see `components/README.md`.
const FIRST_CONTRACT: &[u8] = include_bytes!("components/contract-1.62.wasm");

fn load(limits: Limits) -> Loaded {
    Host::new(limits).unwrap().load(FIRST_CONTRACT).unwrap()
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
    assert_eq!(module.call("echo", "drill").await.unwrap(), "drill");
    assert!(matches!(
        module.call("unknown", "").await,
        Err(CallError::Refused { status: 404, .. })
    ));
}

/// One thread runs everything here, so a loop that never yields would stop the test.
#[tokio::test(flavor = "current_thread")]
async fn endless_loop_ends_at_the_deadline_while_others_run() {
    let module = load(quick());
    let start = Instant::now();
    let looping = tokio::spawn({
        let module = module.clone();
        async move { module.call("loop", "").await }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        module.call("echo", "still here").await.unwrap(),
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
    let (first, second) = tokio::join!(module.call("loop", ""), module.call("loop", ""));
    assert!(matches!(first, Err(CallError::TimedOut)));
    assert!(matches!(second, Err(CallError::TimedOut)));
    // Both gave their turn back.
    assert_eq!(module.call("echo", "next").await.unwrap(), "next");
}

#[tokio::test]
async fn memory_limit_ends_only_the_call() {
    let module = load(Limits::default());
    assert!(matches!(
        module.call("fill", "").await,
        Err(CallError::Failed)
    ));
    assert_eq!(module.call("echo", "next").await.unwrap(), "next");
}

#[tokio::test]
async fn trap_hides_its_text_and_next_call_works() {
    let module = load(Limits::default());
    let error = module.call("trap", "").await.unwrap_err();
    assert!(!format!("{error} {error:?}").contains("secret"));
    assert_eq!(module.call("echo", "next").await.unwrap(), "next");
}

#[tokio::test]
async fn nothing_stays_from_one_call_to_the_next() {
    let module = load(Limits::default());
    assert_eq!(module.call("count", "").await.unwrap(), "0");
    assert_eq!(module.call("count", "").await.unwrap(), "0");
}

#[tokio::test]
async fn oversized_answer_is_refused() {
    let module = load(Limits::default());
    assert_eq!(module.call("answer", "1000").await.unwrap().len(), 1000);
    assert!(matches!(
        module.call("answer", "2000000").await,
        Err(CallError::Failed)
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
