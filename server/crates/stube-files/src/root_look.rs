//! Looking at a mount's root without letting a dead disk take the server down.
//!
//! A call on a hung network disk may never return, and its thread stays inside it. So each
//! path has at most one look under way: who asks meanwhile shares it, and once it is
//! overdue everyone gets `unreadable` at once, until it returns.

use std::collections::BTreeMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use rustix::fs::{Dir, Mode, OFlags};
use rustix::io::Errno;
use stube_sdk::ModuleCtx;
use tokio::sync::watch;
use tokio::time::Instant;

use crate::config::MountConfig;
use crate::external::ExternalFs;
use crate::file_id::{self, FileId};
use crate::mounts::MountProblem;

/// How long a disk may take to answer before it counts as unreadable: a hung disk must not
/// hang the page that says so.
pub(crate) const PATIENCE: Duration = Duration::from_secs(2);

/// What is at a mount's configured path now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Root {
    pub(crate) identity: FileId,
    pub(crate) empty: bool,
}

type Answer = Result<Root, MountProblem>;

/// Looks at the root of `spec`, off the async threads. A folder that overlaps the
/// server's own is [`MountProblem::ServerFolder`], whatever else is true of it.
pub(crate) async fn read_root(ctx: &ModuleCtx, spec: &MountConfig) -> Answer {
    static CONFIGURED: Looks = Looks::new(PATIENCE);
    // Apart, because the same path is opened in another way.
    static ADDED: Looks = Looks::new(PATIENCE);
    let ctx = ctx.clone();
    let overlaps = move |folder: &File| ctx.overlaps_server_folders(folder);
    if spec.inside.is_none() {
        return CONFIGURED
            .look(&spec.path, move |path| on_disk(path, overlaps))
            .await;
    }
    let added = spec.clone();
    ADDED
        .look(&spec.path, move |_| {
            let folder = ExternalFs::of_spec(&added, None)
                .and_then(|root| root.folder(""))
                .map_err(|_| MountProblem::Missing)?;
            look_at(&File::from(folder.ok_or(MountProblem::Missing)?), overlaps)
        })
        .await
}

fn on_disk(path: &Path, overlaps: impl FnOnce(&File) -> bool) -> Answer {
    const LOOK: OFlags = OFlags::RDONLY
        .union(OFlags::DIRECTORY)
        .union(OFlags::CLOEXEC);
    let folder = rustix::fs::open(path, LOOK, Mode::empty()).map_err(|error| match error {
        Errno::NOENT | Errno::NOTDIR => MountProblem::Missing,
        _ => MountProblem::Unreadable,
    })?;
    look_at(&File::from(folder), overlaps)
}

fn look_at(folder: &File, overlaps: impl FnOnce(&File) -> bool) -> Answer {
    if overlaps(folder) {
        return Err(MountProblem::ServerFolder);
    }
    let metadata = folder.metadata().map_err(|_| MountProblem::Unreadable)?;
    let entries = Dir::read_from(folder).map_err(|_| MountProblem::Unreadable)?;
    let mut entries = entries.filter(|entry| {
        entry.as_ref().map_or(true, |entry| {
            !matches!(entry.file_name().to_bytes(), b"." | b"..")
        })
    });
    Ok(Root {
        identity: file_id::of(&metadata),
        empty: entries.next().is_none(),
    })
}

/// The looks under way, by path.
struct Looks {
    patience: Duration,
    running: Mutex<BTreeMap<PathBuf, Running>>,
}

#[derive(Clone)]
struct Running {
    overdue_at: Instant,
    answer: watch::Receiver<Option<Answer>>,
}

/// Ends the look at `path` when its thread is done with it, also by a panic.
struct Done {
    looks: &'static Looks,
    path: PathBuf,
}

impl Drop for Done {
    fn drop(&mut self) {
        self.looks
            .running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.path);
    }
}

impl Looks {
    const fn new(patience: Duration) -> Self {
        Self {
            patience,
            running: Mutex::new(BTreeMap::new()),
        }
    }

    /// The answer of the look at `path` that is under way, or of `look`, started now.
    async fn look(
        &'static self,
        path: &Path,
        look: impl FnOnce(&Path) -> Answer + Send + 'static,
    ) -> Answer {
        let mut running = self.join(path, look);
        let answer = running.answer.wait_for(Option::is_some);
        match tokio::time::timeout_at(running.overdue_at, answer).await {
            Ok(Ok(answer)) => answer.unwrap_or(Err(MountProblem::Unreadable)),
            _ => Err(MountProblem::Unreadable),
        }
    }

    fn join(
        &'static self,
        path: &Path,
        look: impl FnOnce(&Path) -> Answer + Send + 'static,
    ) -> Running {
        let mut looks = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(running) = looks.get(path) {
            return running.clone();
        }
        let (tell, answer) = watch::channel(None);
        let running = Running {
            overdue_at: Instant::now() + self.patience,
            answer,
        };
        looks.insert(path.to_owned(), running.clone());
        let done = Done {
            looks: self,
            path: path.to_owned(),
        };
        tokio::task::spawn_blocking(move || {
            let answer = look(&done.path);
            let _ = tell.send(Some(answer));
        });
        running
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;

    use super::*;

    const ROOT: Root = Root {
        identity: (1, 2),
        empty: false,
    };

    fn looks(patience: Duration) -> &'static Looks {
        Box::leak(Box::new(Looks::new(patience)))
    }

    /// A disk that counts the looks at it and answers none until it is dropped.
    struct Stuck {
        _release: mpsc::Sender<()>,
        held: Arc<Mutex<mpsc::Receiver<()>>>,
        started: Arc<AtomicUsize>,
    }

    impl Stuck {
        fn new() -> Self {
            let (release, held) = mpsc::channel();
            Self {
                _release: release,
                held: Arc::new(Mutex::new(held)),
                started: Arc::default(),
            }
        }

        fn look(&self) -> impl FnOnce(&Path) -> Answer + Send + use<> {
            let (held, started) = (Arc::clone(&self.held), Arc::clone(&self.started));
            move |_| {
                started.fetch_add(1, Ordering::SeqCst);
                let _ = held.lock().unwrap().recv();
                Ok(ROOT)
            }
        }
    }

    #[tokio::test]
    async fn ten_looks_at_a_hung_disk_start_one() {
        let patience = Duration::from_millis(200);
        let looks = looks(patience);
        let disk = Stuck::new();
        let started = Arc::clone(&disk.started);
        let path = Path::new("/hung");

        let first = looks.look(path, disk.look()).await;
        assert_eq!(first, Err(MountProblem::Unreadable));
        let asked = Instant::now();
        for _ in 0..9 {
            let answer = looks.look(path, disk.look()).await;
            assert_eq!(answer, Err(MountProblem::Unreadable));
        }
        assert!(asked.elapsed() < patience, "the others do not wait");
        assert_eq!(started.load(Ordering::SeqCst), 1);

        // Another disk is not held up by it.
        let other = looks.look(Path::new("/fine"), |_| Ok(ROOT)).await;
        assert_eq!(other, Ok(ROOT));

        // Once the disk answers, the next look is a new one.
        let again = disk.look();
        drop(disk);
        while !looks.running.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
        assert_eq!(looks.look(path, again).await, Ok(ROOT));
        assert_eq!(started.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn looks_at_the_same_time_share_the_answer() {
        let looks = looks(Duration::from_secs(30));
        let disk = Stuck::new();
        let started = Arc::clone(&disk.started);
        let path = Path::new("/slow");
        let all: Vec<_> = (0..10).map(|_| looks.look(path, disk.look())).collect();
        let all = futures_util::future::join_all(all);
        let answers = async {
            tokio::task::yield_now().await;
            drop(disk);
        };

        let (answers, ()) = tokio::join!(all, answers);

        assert_eq!(answers, vec![Ok(ROOT); 10]);
        assert_eq!(started.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_look_that_panics_does_not_block_the_path() {
        let looks = looks(Duration::from_secs(30));
        let path = Path::new("/odd");
        let answer = looks.look(path, |_| panic!("a bug in the look")).await;
        assert_eq!(answer, Err(MountProblem::Unreadable));
        while !looks.running.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
        assert_eq!(looks.look(path, |_| Ok(ROOT)).await, Ok(ROOT));
    }
}
