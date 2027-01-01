//! The password tries of a share link (design D13). A try takes one of
//! [`MAX_ATTEMPTS`] places before its password is checked. A wrong one keeps its place
//! for the window, so no more than that many wrong passwords are checked however many
//! arrive at once. A try that finds every place taken waits while a running check may
//! give one back, and is refused at once when wrong tries took them all.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use axum::http::{HeaderValue, header};
use stube_db::{Db, InstanceTx};
use stube_sdk::time::{Duration, OffsetDateTime};
use stube_sdk::{CoreProblem, Problem};
use tokio::sync::{Notify, Semaphore};
use tokio::time::Instant;

use super::{PASSWORD_PERMITS, password_matches, password_required};

/// The most wrong passwords checked for one link per window.
pub const MAX_ATTEMPTS: i32 = 5;
/// How long an attempt window lasts.
pub const ATTEMPT_WINDOW: Duration = Duration::minutes(15);

/// How long a try waits for a place and for its check to start.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(5);
/// How many tries of one link wait for a place at once.
pub(super) const WAITING_PER_LINK: usize = 32;
/// How many tries of all links wait for a place at once.
const WAITING: usize = 128;

/// The tries of this server.
pub(super) static TRIES: LazyLock<Tries> =
    LazyLock::new(|| Tries::new(WAITING_PER_LINK, WAITING, PATIENCE));

/// The SHA-256 of a link's token.
type Hash = [u8; 32];
/// The links with tries under way, each with how many use its entry.
type Links = Arc<Mutex<HashMap<Hash, (usize, Arc<Link>)>>>;

pub(super) struct Tries {
    links: Links,
    waiting: Semaphore,
    waiting_per_link: usize,
    patience: std::time::Duration,
}

struct Link {
    /// The checks that hold a place. Locked while places change in the database; whoever
    /// waits for it holds no connection.
    running: tokio::sync::Mutex<i32>,
    /// A place may be free, or none will be.
    changed: Notify,
    waiting: Semaphore,
}

/// The use of a link's entry, which goes with the last one.
struct Entry {
    links: Links,
    hash: Hash,
    link: Arc<Link>,
}

impl Drop for Entry {
    fn drop(&mut self) {
        let mut links = self.links.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((users, _)) = links.get_mut(&self.hash) {
            *users -= 1;
            if *users == 0 {
                links.remove(&self.hash);
            }
        }
    }
}

/// A live link's tries in the database, locked until the transaction ends.
#[derive(sqlx::FromRow)]
struct Count {
    failed_attempts: i32,
    window_started_at: Option<OffsetDateTime>,
    /// There is no window, or it is over.
    ended: bool,
    password_hash: Option<String>,
}

impl Tries {
    pub(super) fn new(
        waiting_per_link: usize,
        waiting: usize,
        patience: std::time::Duration,
    ) -> Self {
        Self {
            links: Links::default(),
            waiting: Semaphore::new(waiting),
            waiting_per_link,
            patience,
        }
    }

    /// Whether no try is under way.
    #[cfg(test)]
    pub(super) fn is_idle(&self) -> bool {
        self.links
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty()
    }

    fn entry(&self, hash: Hash) -> Arc<Entry> {
        let mut links = self.links.lock().unwrap_or_else(PoisonError::into_inner);
        let (users, link) = links.entry(hash).or_insert_with(|| {
            let link = Link {
                running: tokio::sync::Mutex::new(0),
                changed: Notify::new(),
                waiting: Semaphore::new(self.waiting_per_link),
            };
            (0, Arc::new(link))
        });
        *users += 1;
        Arc::new(Entry {
            links: Arc::clone(&self.links),
            hash,
            link: Arc::clone(link),
        })
    }

    /// The answer to somebody who opens a link with a password and did not send one. That
    /// is no try, but it clears a window that has ended, or a locked link would stay locked
    /// for a page that only shows the password field when asked.
    pub(super) async fn ask(&self, db: &Db, hash: Hash) -> Problem {
        self.entry(hash)
            .ask(db)
            .await
            .unwrap_or_else(|problem| problem)
    }

    /// Checks `password` for the link with `hash`.
    ///
    /// # Errors
    ///
    /// The link-password challenge for a wrong password; `rate-limited` when wrong tries
    /// took every place, or no check could start in time; `not-found` for a link that is
    /// gone; and `internal` when the database fails.
    pub(super) async fn check(&self, db: &Db, hash: Hash, password: &str) -> Result<(), Problem> {
        let until = Instant::now() + self.patience;
        let entry = self.entry(hash);
        let mut waiting = None;
        loop {
            // Listens before it looks, or it would miss a place given back in between.
            let changed = entry.link.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            // On its own, so that a place taken for somebody who has gone is settled too.
            let attempt = Arc::clone(&entry).attempt(db.clone(), password.to_owned(), until);
            let checked = tokio::spawn(attempt)
                .await
                .map_err(|error| Problem::internal(&error))??;
            match checked {
                Some(true) => return Ok(()),
                Some(false) => return Err(password_required()),
                None => {}
            }
            if waiting.is_none() {
                let here = entry.link.waiting.try_acquire();
                let anywhere = self.waiting.try_acquire();
                let (Ok(here), Ok(anywhere)) = (here, anywhere) else {
                    return Err(busy());
                };
                waiting = Some((here, anywhere));
            }
            tokio::time::timeout_at(until, changed)
                .await
                .map_err(|_| busy())?;
        }
    }
}

impl Entry {
    /// Takes a place, checks the password and settles the place. `None` when running checks
    /// hold the places that wrong tries left.
    async fn attempt(
        self: Arc<Self>,
        db: Db,
        password: String,
        until: Instant,
    ) -> Result<Option<bool>, Problem> {
        let stored = {
            let mut running = self.link.running.lock().await;
            if *running >= MAX_ATTEMPTS {
                return Ok(None);
            }
            let Some(stored) = take_place(&db, self.hash, *running).await? else {
                return Ok(None);
            };
            *running += 1;
            stored
        };
        let checked = match tokio::time::timeout_at(until, PASSWORD_PERMITS.acquire()).await {
            Ok(Ok(_permit)) => password_matches(password, stored).await,
            Ok(Err(_)) => Err(Problem::core(CoreProblem::Internal)),
            Err(_) => Err(busy()),
        };
        let settled = self.settle(&db, checked.as_ref().ok().copied()).await;
        let right = checked?;
        settled?;
        Ok(Some(right))
    }

    /// Ends a check: `None` when the password was not checked. Should the database fail, the
    /// place stays taken for the window.
    async fn settle(&self, db: &Db, checked: Option<bool>) -> Result<(), Problem> {
        let mut running = self.link.running.lock().await;
        *running -= 1;
        let settled = match checked {
            Some(false) => Ok(()),
            // The right password clears the wrong tries, and leaves what still runs.
            Some(true) => set_places(db, self.hash, |_| *running).await,
            None => set_places(db, self.hash, |taken| taken.min(MAX_ATTEMPTS) - 1).await,
        };
        // A wrong try frees no place, but after the last check nobody has to wait.
        if checked != Some(false) || *running == 0 {
            self.link.changed.notify_waiters();
        }
        settled
    }

    async fn ask(&self, db: &Db) -> Result<Problem, Problem> {
        let running = self.link.running.lock().await;
        let mut tx = begin(db).await?;
        let count = count(&mut tx, self.hash).await?;
        if !count.ended && count.failed_attempts > MAX_ATTEMPTS {
            return Ok(too_many_attempts(count.window_started_at));
        }
        if count.ended && count.failed_attempts > 0 {
            write(&mut tx, self.hash, *running, *running > 0).await?;
            commit(tx).await?;
        }
        Ok(password_required())
    }
}

/// Counts a try of a live link and returns the hash to check its password against, or
/// `None` when only the end of a running check can make room.
async fn take_place(db: &Db, hash: Hash, running: i32) -> Result<Option<String>, Problem> {
    let mut tx = begin(db).await?;
    let count = count(&mut tx, hash).await?;
    // What still runs when a window ends belongs to the next one.
    let taken = if count.ended {
        running
    } else {
        count.failed_attempts
    };
    if taken < MAX_ATTEMPTS {
        write(&mut tx, hash, taken + 1, count.ended).await?;
        commit(tx).await?;
        let stored = count.password_hash;
        return stored
            .map(Some)
            .ok_or_else(|| Problem::core(CoreProblem::NotFound));
    }
    if running > 0 {
        return Ok(None);
    }
    // One more than the limit marks the link as locked for those who only open it.
    write(&mut tx, hash, MAX_ATTEMPTS + 1, false).await?;
    commit(tx).await?;
    Err(too_many_attempts(count.window_started_at))
}

/// Sets how many places of a link are taken, from how many are now.
async fn set_places(db: &Db, hash: Hash, places: impl FnOnce(i32) -> i32) -> Result<(), Problem> {
    let mut tx = begin(db).await?;
    let count = match count(&mut tx, hash).await {
        Ok(count) => count,
        // Revoked meanwhile: its places no longer matter.
        Err(problem) if problem.type_uri() == CoreProblem::NotFound.type_uri() => return Ok(()),
        Err(problem) => return Err(problem),
    };
    write(&mut tx, hash, places(count.failed_attempts).max(0), false).await?;
    commit(tx).await
}

async fn begin(db: &Db) -> Result<InstanceTx, Problem> {
    db.instance_tx()
        .await
        .map_err(|error| Problem::internal(&error))
}

async fn commit(tx: InstanceTx) -> Result<(), Problem> {
    tx.commit().await.map_err(|error| Problem::internal(&error))
}

/// Reads and locks the count of a live link.
async fn count(tx: &mut InstanceTx, hash: Hash) -> Result<Count, Problem> {
    sqlx::query_as(
        "SELECT failed_attempts, window_started_at, password_hash, \
                window_started_at IS NULL \
                  OR window_started_at < now() - make_interval(secs => $2) AS ended \
           FROM core.share_links \
          WHERE token_hash = $1 AND revoked_at IS NULL AND expires_at > now() \
            FOR UPDATE",
    )
    .bind(&hash[..])
    .bind(ATTEMPT_WINDOW.as_seconds_f64())
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?
    .ok_or_else(|| Problem::core(CoreProblem::NotFound))
}

/// Stores how many places are taken. A link without any has no window.
async fn write(
    tx: &mut InstanceTx,
    hash: Hash,
    taken: i32,
    new_window: bool,
) -> Result<(), Problem> {
    sqlx::query(
        "UPDATE core.share_links \
            SET failed_attempts = $2, \
                window_started_at = CASE WHEN $2 = 0 THEN NULL \
                                         WHEN $3 THEN now() \
                                         ELSE window_started_at END \
          WHERE token_hash = $1",
    )
    .bind(&hash[..])
    .bind(taken)
    .bind(new_window)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(())
}

/// `429` until the attempt window resets.
fn too_many_attempts(window_started_at: Option<OffsetDateTime>) -> Problem {
    let retry = window_started_at
        .map_or(1, |started| {
            let remaining = (started + ATTEMPT_WINDOW - OffsetDateTime::now_utc()).whole_seconds();
            remaining.clamp(1, ATTEMPT_WINDOW.whole_seconds())
        })
        .to_string();
    let value = HeaderValue::from_str(&retry).unwrap_or_else(|_| HeaderValue::from_static("1"));
    Problem::core(CoreProblem::RateLimited).with_header(header::RETRY_AFTER, value)
}

/// `429` for somebody who did nothing wrong: other checks were in the way.
fn busy() -> Problem {
    Problem::core(CoreProblem::RateLimited)
        .with_header(header::RETRY_AFTER, HeaderValue::from_static("5"))
}
