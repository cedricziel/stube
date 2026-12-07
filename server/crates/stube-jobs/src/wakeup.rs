//! LISTEN wakeups for the runtime loops (D5, D7). Each loop holds a listener on a
//! connection of its own — never one of the pool's — and falls back to its poll when no
//! listener can be established, so a lost notification only costs latency.

use sqlx::postgres::{PgListener, PgPoolOptions};
use stube_db::Db;

/// A listener on `channel` over a connection of its own, named after it so an operator
/// can find it in `pg_stat_activity`; `None` when it cannot be established.
pub(crate) async fn listen(db: &Db, channel: &str) -> Option<PgListener> {
    let connect = async {
        let options = db
            .pool()
            .connect_options()
            .as_ref()
            .clone()
            .application_name(&format!("stube-listen-{channel}"));
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .connect_lazy_with(options);
        let mut listener = PgListener::connect_with(&pool).await?;
        listener.listen(channel).await?;
        Ok::<_, sqlx::Error>(listener)
    };
    match connect.await {
        Ok(listener) => Some(listener),
        Err(error) => {
            tracing::warn!(%channel, %error, "LISTEN failed; polling instead");
            None
        }
    }
}

/// Resolves on the next notification; never when there is no listener (the poll takes
/// over). A broken listener is dropped, so the loop re-establishes it.
pub(crate) async fn wakeup(listener: &mut Option<PgListener>) {
    match listener {
        Some(l) => {
            if l.recv().await.is_err() {
                *listener = None;
                std::future::pending::<()>().await;
            }
        }
        None => std::future::pending().await,
    }
}
