//! A resolver that looks a name up once and returns only checked addresses.

use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use tokio::sync::Semaphore;

use crate::address::AddressPolicy;

/// Most DNS lookups in flight; the system resolver cannot be cancelled, so a
/// slow name server must not tie up the blocking pool.
const MAX_LOOKUPS: usize = 8;

/// Longest one lookup waits.
pub(crate) const fn lookup_timeout() -> Duration {
    Duration::from_secs(5)
}

/// The lookup error for a name with no allowed address.
#[derive(Debug, thiserror::Error)]
#[error("the name resolves to no allowed address")]
pub struct NoAllowedAddress;

/// The lookup did not finish within the timeout.
#[derive(Debug, thiserror::Error)]
#[error("the name lookup timed out")]
pub struct LookupTimeout;

/// What a resolver looks names up with.
pub(crate) type LookupFuture<'a> =
    Pin<Box<dyn Future<Output = std::io::Result<Vec<SocketAddr>>> + Send + 'a>>;

/// The system lookup a production resolver uses.
pub(crate) trait Lookup: Send + Sync {
    fn lookup<'a>(&'a self, host: &'a str) -> LookupFuture<'a>;
}

/// Resolves with the system resolver.
#[derive(Debug)]
pub(crate) struct SystemLookup;

impl Lookup for SystemLookup {
    fn lookup<'a>(&'a self, host: &'a str) -> LookupFuture<'a> {
        Box::pin(async move {
            let found = tokio::net::lookup_host((host, 443)).await?;
            Ok(found.collect())
        })
    }
}

/// Resolves a name once per lookup and keeps only addresses the policy allows.
/// A name with none fails, so the client never connects inward.
pub struct CheckedResolver {
    policy: Arc<AddressPolicy>,
    lookup: Arc<dyn Lookup>,
    lookups: Arc<Semaphore>,
    timeout: Duration,
}

impl std::fmt::Debug for CheckedResolver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CheckedResolver").finish_non_exhaustive()
    }
}

impl CheckedResolver {
    /// A resolver over the system resolver that keeps only addresses `policy`
    /// allows.
    #[must_use]
    pub fn new(policy: Arc<AddressPolicy>) -> Self {
        Self::with_lookup(policy, Arc::new(SystemLookup), lookup_timeout())
    }

    pub(crate) fn with_lookup(
        policy: Arc<AddressPolicy>,
        lookup: Arc<dyn Lookup>,
        timeout: Duration,
    ) -> Self {
        Self {
            policy,
            lookup,
            lookups: Arc::new(Semaphore::new(MAX_LOOKUPS)),
            timeout,
        }
    }
}

impl Resolve for CheckedResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let policy = Arc::clone(&self.policy);
        let lookup = Arc::clone(&self.lookup);
        let lookups = Arc::clone(&self.lookups);
        let timeout = self.timeout;
        Box::pin(async move {
            let permit = tokio::time::timeout(timeout, lookups.acquire_owned())
                .await
                .map_err(|_| boxed_error(LookupTimeout))?
                .map_err(boxed_error)?;
            let host = name.as_str().to_owned();
            let (sender, receiver) = tokio::sync::oneshot::channel();
            tokio::spawn(async move {
                let result = lookup.lookup(&host).await;
                drop(permit);
                let _ = sender.send(result);
            });
            let found = tokio::time::timeout(timeout, receiver)
                .await
                .map_err(|_| boxed_error(LookupTimeout))?
                .map_err(|_| boxed_error(LookupTimeout))?
                .map_err(boxed_error)?;
            let mut allowed: Vec<SocketAddr> = Vec::new();
            for addr in found {
                match policy.allows(addr.ip()) {
                    Ok(true) => allowed.push(addr),
                    Ok(false) => {}
                    Err(error) => return Err(boxed_error(error)),
                }
            }
            if allowed.is_empty() {
                return Err(boxed_error(NoAllowedAddress));
            }
            let addrs: Addrs = Box::new(allowed.into_iter());
            Ok(addrs)
        })
    }
}

fn boxed_error(
    error: impl std::error::Error + Send + Sync + 'static,
) -> Box<dyn std::error::Error + Send + Sync> {
    Box::new(error)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use tokio::sync::Notify;

    use super::*;

    #[derive(Debug)]
    struct Fixed {
        answers: Vec<SocketAddr>,
        calls: Arc<AtomicUsize>,
    }

    impl Lookup for Fixed {
        fn lookup<'a>(&'a self, _: &'a str) -> LookupFuture<'a> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let answers = self.answers.clone();
            Box::pin(async move { Ok(answers) })
        }
    }

    #[tokio::test]
    async fn resolver_refuses_private_answers_and_keeps_public_ones() {
        let calls = Arc::new(AtomicUsize::new(0));
        let policy = Arc::new(AddressPolicy::for_test(Vec::new(), &[], false));
        let resolver = CheckedResolver::with_lookup(
            Arc::clone(&policy),
            Arc::new(Fixed {
                answers: vec![
                    "203.0.114.7:443".parse().unwrap(),
                    "127.0.0.1:443".parse().unwrap(),
                ],
                calls: Arc::clone(&calls),
            }),
            lookup_timeout(),
        );
        let found: Vec<_> = resolver
            .resolve("mixed.example".parse::<Name>().unwrap())
            .await
            .unwrap()
            .collect();
        assert_eq!(found, ["203.0.114.7:443".parse().unwrap()]);
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let refused = CheckedResolver::with_lookup(
            policy,
            Arc::new(Fixed {
                answers: vec!["10.0.0.5:443".parse().unwrap()],
                calls: Arc::new(AtomicUsize::new(0)),
            }),
            lookup_timeout(),
        );
        let error = refused
            .resolve("home.example".parse::<Name>().unwrap())
            .await
            .err()
            .expect("private answer");
        assert!(error.to_string().contains("no allowed address"), "{error}");
    }

    #[derive(Debug)]
    struct Gate {
        open: AtomicBool,
        wake: Notify,
    }

    impl Gate {
        fn new() -> Self {
            Self {
                open: AtomicBool::new(false),
                wake: Notify::new(),
            }
        }
        fn open(&self) {
            self.open.store(true, Ordering::SeqCst);
            self.wake.notify_waiters();
        }
        async fn wait(&self) {
            loop {
                let notified = self.wake.notified();
                if self.open.load(Ordering::SeqCst) {
                    return;
                }
                notified.await;
            }
        }
    }

    struct Blocking {
        gate: Arc<Gate>,
        calls: Arc<AtomicUsize>,
    }

    impl Lookup for Blocking {
        fn lookup<'a>(&'a self, _: &'a str) -> LookupFuture<'a> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let gate = Arc::clone(&self.gate);
            Box::pin(async move {
                gate.wait().await;
                Ok(vec!["203.0.114.7:443".parse().unwrap()])
            })
        }
    }

    #[tokio::test]
    async fn timed_out_lookup_holds_its_permit_until_it_finishes() {
        let calls = Arc::new(AtomicUsize::new(0));
        let gate = Arc::new(Gate::new());
        let timeout = Duration::from_millis(20);
        let resolver = Arc::new(CheckedResolver::with_lookup(
            Arc::new(AddressPolicy::for_test(Vec::new(), &[], false)),
            Arc::new(Blocking {
                gate: Arc::clone(&gate),
                calls: Arc::clone(&calls),
            }),
            timeout,
        ));
        let mut tasks = tokio::task::JoinSet::new();
        for _ in 0..MAX_LOOKUPS {
            let resolver = Arc::clone(&resolver);
            tasks.spawn(async move {
                let name: Name = "slow.example".parse().unwrap();
                resolver.resolve(name).await
            });
        }
        while let Some(result) = tasks.join_next().await {
            let result = result.expect("task");
            assert!(result.is_err(), "lookup should time out");
        }
        assert_eq!(calls.load(Ordering::SeqCst), MAX_LOOKUPS);

        let name: Name = "later.example".parse().unwrap();
        let refused = resolver.resolve(name).await;
        assert!(refused.is_err(), "all permits must still be held");
        assert_eq!(calls.load(Ordering::SeqCst), MAX_LOOKUPS);

        gate.open();
        let name: Name = "after.example".parse().unwrap();
        let allowed = tokio::time::timeout(Duration::from_secs(1), resolver.resolve(name))
            .await
            .expect("permit returned after lookup finished")
            .expect("checked address");
        assert_eq!(allowed.count(), 1);
        assert_eq!(calls.load(Ordering::SeqCst), MAX_LOOKUPS + 1);
    }
}
