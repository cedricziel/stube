//! The log says when events wait for an open transaction. Alone in its file, because `tracing`
//! keeps for a whole process which lines nobody wants.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::Fixture;
use stube_jobs::events::{EventTypes, ModuleEvents};
use stube_jobs::metrics::EventMetrics;
use stube_jobs::sequencer::run_sequencer;
use stube_sdk::events::{EventType, Events, NewEvent};
use uuid::Uuid;

const CREATED: &str = "dev.stube.files.file.created";

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl io::Write for Log {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Log {
    fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }

    async fn shows(&self, words: &str) {
        for _ in 0..100 {
            if self.text().contains(words) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(self.text().contains(words), "{words}: {}", self.text());
    }
}

#[tokio::test]
async fn the_log_says_that_events_wait_and_go_on() {
    let log = Log::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .without_time()
        .with_writer(move || writer.clone())
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);
    let fx = Fixture::new().await;
    let home = fx.household("A").await;
    let (stop, stopped) = tokio::sync::watch::channel(false);
    let metrics = EventMetrics::default();
    let sequencer = tokio::spawn(run_sequencer(fx.db().clone(), metrics, stopped));

    let mut holder = fx.db().instance_tx().await.unwrap();
    sqlx::query("SELECT pg_current_xact_id(), 'Secret milk'")
        .fetch_one(holder.conn())
        .await
        .unwrap();
    let mut types = EventTypes::default();
    types.register("files", EventType::new(CREATED));
    let subject = format!("stube:files:file:{}", Uuid::now_v7());
    let event = NewEvent::new(CREATED, subject.parse().unwrap(), "{}");
    let mut tx = fx.tx("files", home).await;
    let files = ModuleEvents::new("files", Arc::new(types));
    files.publish(&mut tx, event).await.unwrap();
    tx.commit().await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!log.text().contains("events"), "{}", log.text());

    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.events SET created_at = now() - interval '90 seconds'")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    log.shows("events wait for an open transaction").await;
    // Many more passes, and still one line.
    tokio::time::sleep(Duration::from_secs(1)).await;
    let text = log.text();
    assert_eq!(text.matches("events wait").count(), 1, "{text}");
    assert!(text.contains("seconds=9"), "{text}");
    assert!(text.contains("events=1"), "{text}");
    for foreign in [
        "Secret milk",
        "pg_current_xact_id",
        "stube_test_",
        "127.0.0.1",
    ] {
        assert!(!text.contains(foreign), "{foreign}: {text}");
    }

    holder.rollback().await.unwrap();
    log.shows("events are delivered again").await;
    stop.send_replace(true);
    sequencer.await.unwrap();
}
