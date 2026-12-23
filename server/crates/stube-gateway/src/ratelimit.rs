//! Rate limiting (design §7): a per-IP flood limit before any credential work (layer 7),
//! a stricter per-IP limit on requests without a valid credential ([`Unauthenticated`],
//! charged by the authentication layer) and, right inside authentication, a
//! per-(account or share link, client) limit with a per-account aggregate over all of an
//! account's clients (layer 10).
//!
//! Each limit is a keyed GCRA bucket held in memory: a key's state is its theoretical
//! arrival time, so a full bucket and a forgotten key are the same thing. Idle keys
//! are dropped once a minute, and a limiter holds at most [`MAX_KEYS`] keys, dropping
//! the oldest first. Responses carry `RateLimit-Policy` and `RateLimit`
//! (draft-ietf-httpapi-ratelimit-headers); a `429 rate-limited` adds `Retry-After`.

mod lookup;

pub(crate) use lookup::{Bearer, Lookup};

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;
use std::net::IpAddr;
use std::num::NonZeroU32;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::Router;
use axum::extract::{Request, State};
use axum::middleware::{self, Next};
use axum::response::Response;
use http::header::RETRY_AFTER;
use http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use serde::Deserialize;
use stube_sdk::{AccountId, ClientId, CoreProblem, GlobalId, Principal, Problem, TokenVerifier};
use tokio::time::Instant;

use crate::auth::bearer;
use crate::auth::settled_bearer;
use crate::errors::rejection;

const RATELIMIT: HeaderName = HeaderName::from_static("ratelimit");
const RATELIMIT_POLICY: HeaderName = HeaderName::from_static("ratelimit-policy");

/// The most keys one limiter holds; a new key beyond it drops the oldest.
const MAX_KEYS: usize = 100_000;

/// How often idle keys are dropped.
const SWEEP_EVERY: Duration = Duration::from_secs(60);

/// One limit: a sustained rate and the burst allowed on top of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct Quota {
    /// Requests per minute, sustained.
    pub per_minute: NonZeroU32,
    /// Requests accepted at once from a full bucket.
    pub burst: NonZeroU32,
}

impl Quota {
    /// `per_minute` sustained with bursts of `burst`.
    #[must_use]
    pub const fn new(per_minute: NonZeroU32, burst: NonZeroU32) -> Self {
        Self { per_minute, burst }
    }

    /// The time one request uses up.
    fn interval(self) -> Duration {
        Duration::from_secs(60) / self.per_minute.get()
    }

    /// How far ahead of now a key's arrival time may run: one full burst.
    fn tolerance(self) -> Duration {
        self.interval() * self.burst.get()
    }
}

/// A quota from literal numbers; zero counts as one.
const fn quota(per_minute: u32, burst: u32) -> Quota {
    Quota::new(
        NonZeroU32::MIN.saturating_add(per_minute.saturating_sub(1)),
        NonZeroU32::MIN.saturating_add(burst.saturating_sub(1)),
    )
}

/// The `[server.rate_limit]` configuration section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct RateLimitConfig {
    /// Per client IP (IPv6 by /64), before authentication: a flood guard for all of an
    /// address's requests.
    pub ip: Quota,
    /// Per client IP, for requests without a valid credential.
    pub ip_unauthenticated: Quota,
    /// Per (account or share link, OAuth client).
    pub client: Quota,
    /// Per account, over all its clients.
    pub account: Quota,
}

impl RateLimitConfig {
    /// The section path.
    pub const SECTION: &'static str = "server.rate_limit";
    /// No key of this section is secret.
    pub const SECRET_KEYS: &'static [&'static str] = &[];
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            ip: quota(12_000, 5000),
            ip_unauthenticated: quota(300, 60),
            client: quota(6000, 2400),
            account: quota(12_000, 4800),
        }
    }
}

/// Checks per IP of credentials that cost a lookup or a password hash, once
/// `ip_unauthenticated` is empty: anonymous requests and forged tokens alone cannot keep
/// an address's web session, personal access token or app password from its first check.
/// Access tokens this server signed have a reserve of the same size to themselves: apps
/// get a new one every few minutes, and nobody else can use that reserve up.
const LOOKUP_RESERVE: Quota = quota(60, 60);

/// What one limiter answers for one request.
#[derive(Debug, Clone, Copy)]
struct Decision {
    allowed: bool,
    /// The key's arrival time after this request (unchanged when refused).
    tat: Instant,
    /// Requests left in the bucket after this one.
    remaining: u32,
    /// Until the bucket is full again.
    reset: Duration,
    /// Until a refused request would be accepted.
    retry_after: Duration,
}

/// One key's bucket.
struct Bucket {
    /// The theoretical arrival time.
    tat: Instant,
    /// The stamp of the last use.
    stamp: u64,
    /// The charges that may be refunded and have not drained, in the order they were made:
    /// the stamp of each and when it will have drained.
    refundable: Vec<(u64, Instant)>,
}

/// The keyed buckets of one limiter.
struct Buckets<K> {
    tats: HashMap<K, Bucket>,
    /// Keys by use, least recent first; an entry whose stamp is not its key's current
    /// one is stale and skipped.
    order: VecDeque<(K, u64)>,
    /// The last stamp handed out.
    stamp: u64,
    /// When idle keys were last dropped.
    swept: Instant,
}

impl<K: Hash + Eq + Clone> Buckets<K> {
    /// `key`'s arrival time; a key not held has a full bucket.
    fn tat(&self, key: &K, now: Instant) -> Instant {
        self.tats.get(key).map_or(now, |bucket| bucket.tat)
    }

    /// Drops idle keys once a minute: a key whose arrival time has passed has a full
    /// bucket, so forgetting it changes nothing.
    fn sweep(&mut self, now: Instant) {
        if now.saturating_duration_since(self.swept) >= SWEEP_EVERY {
            self.tats.retain(|_, bucket| bucket.tat > now);
            self.compact();
            self.swept = now;
        }
    }

    /// Drops the stale entries of `order`.
    fn compact(&mut self) {
        let tats = &self.tats;
        self.order
            .retain(|(key, stamp)| tats.get(key).is_some_and(|held| held.stamp == *stamp));
    }

    /// Records a request for `key` that moved its arrival time to `tat`; at
    /// `capacity`, a new key drops the least recently used one.
    fn take(&mut self, key: &K, tat: Instant, capacity: usize) {
        self.stamp += 1;
        let stamp = self.stamp;
        if let Some(bucket) = self.tats.get_mut(key) {
            bucket.tat = tat;
            bucket.stamp = stamp;
        } else {
            while self.tats.len() >= capacity {
                let Some((oldest, used)) = self.order.pop_front() else {
                    break;
                };
                if self
                    .tats
                    .get(&oldest)
                    .is_some_and(|held| held.stamp == used)
                {
                    self.tats.remove(&oldest);
                }
            }
            let bucket = Bucket {
                tat,
                stamp,
                refundable: Vec::new(),
            };
            self.tats.insert(key.clone(), bucket);
        }
        self.order.push_back((key.clone(), stamp));
        if self.order.len() > 2 * self.tats.len().max(1024) {
            self.compact();
        }
    }
}

/// A request that [`Limiter::charge`] took and [`Limiter::refund`] may give back.
#[derive(Clone, Copy)]
struct Charge(u64);

/// One keyed GCRA limit.
struct Limiter<K> {
    /// The policy name in the response headers.
    policy: &'static str,
    quota: Quota,
    capacity: usize,
    buckets: Mutex<Buckets<K>>,
}

impl<K: Hash + Eq + Clone> Limiter<K> {
    fn new(policy: &'static str, quota: Quota, capacity: usize) -> Self {
        Self {
            policy,
            quota,
            capacity,
            buckets: Mutex::new(Buckets {
                tats: HashMap::new(),
                order: VecDeque::new(),
                stamp: 0,
                swept: Instant::now(),
            }),
        }
    }

    fn decide(&self, tat: Instant, now: Instant) -> Decision {
        let interval = self.quota.interval();
        let tolerance = self.quota.tolerance();
        let next = tat.max(now) + interval;
        let used = next - now;
        if used <= tolerance {
            let left = tolerance.saturating_sub(used).as_nanos() / interval.as_nanos();
            Decision {
                allowed: true,
                tat: next,
                remaining: u32::try_from(left).unwrap_or(u32::MAX),
                reset: used,
                retry_after: Duration::ZERO,
            }
        } else {
            Decision {
                allowed: false,
                tat,
                remaining: 0,
                reset: tat.saturating_duration_since(now),
                retry_after: used.saturating_sub(tolerance),
            }
        }
    }

    /// The buckets, swept of idle keys.
    fn lock(&self, now: Instant) -> MutexGuard<'_, Buckets<K>> {
        let mut buckets = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        buckets.sweep(now);
        buckets
    }

    /// Takes one request for `key` at `now` when the bucket allows it.
    fn acquire(&self, key: &K, now: Instant) -> Decision {
        let mut buckets = self.lock(now);
        let decision = self.decide(buckets.tat(key, now), now);
        if decision.allowed {
            buckets.take(key, decision.tat, self.capacity);
        }
        decision
    }

    /// [`acquire`](Self::acquire)s a request that may be refunded.
    ///
    /// # Errors
    ///
    /// The refusal when the bucket does not allow it.
    fn charge(&self, key: &K, now: Instant) -> Result<Charge, Decision> {
        let mut buckets = self.lock(now);
        let decision = self.decide(buckets.tat(key, now), now);
        if !decision.allowed {
            return Err(decision);
        }
        buckets.take(key, decision.tat, self.capacity);
        let stamp = buckets.stamp;
        if let Some(bucket) = buckets.tats.get_mut(key) {
            bucket.refundable.retain(|(_, drained)| *drained > now);
            bucket.refundable.push((stamp, decision.tat));
        }
        Ok(Charge(stamp))
    }

    /// Gives back to `key` what has not drained of `charge`. The charges made after it
    /// then drain that much earlier, so their own refunds must not count on the old time.
    fn refund(&self, key: &K, charge: Charge) {
        let now = Instant::now();
        let mut buckets = self.lock(now);
        let Some(bucket) = buckets.tats.get_mut(key) else {
            return;
        };
        let Some(at) = bucket
            .refundable
            .iter()
            .position(|(stamp, _)| *stamp == charge.0)
        else {
            return;
        };
        let (_, drained) = bucket.refundable.remove(at);
        let left = drained
            .saturating_duration_since(now)
            .min(self.quota.interval());
        let later = bucket.refundable.iter_mut().skip(at).map(|(_, end)| end);
        for end in later.chain([&mut bucket.tat]) {
            *end = end.checked_sub(left).unwrap_or(*end);
        }
    }

    /// This limit's `RateLimit-Policy` and `RateLimit` items for `decision`.
    fn items(&self, decision: &Decision) -> [(HeaderName, String); 2] {
        [
            (
                RATELIMIT_POLICY,
                format!(
                    "\"{}\";q={};w={}",
                    self.policy,
                    self.quota.burst,
                    ceil_secs(self.quota.tolerance())
                ),
            ),
            (
                RATELIMIT,
                format!(
                    "\"{}\";r={};t={}",
                    self.policy,
                    decision.remaining,
                    ceil_secs(decision.reset)
                ),
            ),
        ]
    }
}

/// Appends rate limit header `items` to `headers`.
fn annotate(headers: &mut HeaderMap, items: impl IntoIterator<Item = (HeaderName, String)>) {
    for (name, value) in items {
        // Policy names are fixed and numbers are digits: always header text.
        if let Ok(value) = HeaderValue::from_str(&value) {
            headers.append(name, value);
        }
    }
}

/// Whole seconds, rounded up.
fn ceil_secs(duration: Duration) -> u64 {
    duration.as_secs() + u64::from(duration.subsec_nanos() > 0)
}

/// The IP limit's key: an IPv4 address, or the /64 prefix of an IPv6 address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum IpKey {
    V4(u32),
    V6([u16; 4]),
}

impl From<IpAddr> for IpKey {
    fn from(ip: IpAddr) -> Self {
        match ip {
            IpAddr::V4(v4) => Self::V4(v4.into()),
            IpAddr::V6(v6) => {
                if let Some(v4) = v6.to_ipv4_mapped() {
                    Self::V4(v4.into())
                } else {
                    let [a, b, c, d, ..] = v6.segments();
                    Self::V6([a, b, c, d])
                }
            }
        }
    }
}

/// Whom a principal's requests are counted for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Holder {
    Account(AccountId),
    Link(GlobalId),
}

/// The client IP of a request, from its extensions (the TCP peer as
/// `ConnectInfo`) and headers (forwarding headers of trusted proxies); `None` when it
/// cannot be told, which refuses the request.
pub type ClientIp = Arc<dyn Fn(&http::Extensions, &HeaderMap) -> Option<IpAddr> + Send + Sync>;

struct Limits {
    ip: Limiter<IpKey>,
    ip_unauthenticated: Limiter<IpKey>,
    lookup_reserve: Limiter<IpKey>,
    signed_reserve: Limiter<IpKey>,
    slots: lookup::Slots,
    accepted: lookup::Accepted,
    client: Limiter<(Holder, Option<ClientId>)>,
    account: Limiter<AccountId>,
    client_ip: ClientIp,
}

/// The rate limits of one server, shared by every route.
#[derive(Clone)]
pub struct RateLimits(Arc<Limits>);

impl std::fmt::Debug for RateLimits {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RateLimits")
            .field("ip", &self.0.ip.quota)
            .field("ip_unauthenticated", &self.0.ip_unauthenticated.quota)
            .field("client", &self.0.client.quota)
            .field("account", &self.0.account.quota)
            .finish_non_exhaustive()
    }
}

impl RateLimits {
    /// The limits of `config`, telling client IPs with `client_ip`.
    pub fn new(config: &RateLimitConfig, client_ip: ClientIp) -> Self {
        Self(Arc::new(Limits {
            ip: Limiter::new("ip", config.ip, MAX_KEYS),
            ip_unauthenticated: Limiter::new(
                "ip_unauthenticated",
                config.ip_unauthenticated,
                MAX_KEYS,
            ),
            lookup_reserve: Limiter::new("lookup_reserve", LOOKUP_RESERVE, MAX_KEYS),
            signed_reserve: Limiter::new("signed_reserve", LOOKUP_RESERVE, MAX_KEYS),
            slots: lookup::Slots::default(),
            accepted: lookup::Accepted::new(),
            client: Limiter::new("client", config.client, MAX_KEYS),
            account: Limiter::new("account", config.account, MAX_KEYS),
            client_ip,
        }))
    }
}

/// The limit on one IP's requests without a valid credential. The per-IP layer puts it
/// into the request; whoever authenticates the request charges it.
#[derive(Clone)]
pub(crate) struct Unauthenticated {
    limits: RateLimits,
    ip: IpKey,
}

impl Unauthenticated {
    /// Counts one anonymous request or one refused signature.
    ///
    /// # Errors
    ///
    /// The `429` when the address has none left.
    pub(crate) fn take(&self) -> Result<(), Response> {
        let limiter = &self.limits.0.ip_unauthenticated;
        let decision = limiter.acquire(&self.ip, Instant::now());
        if decision.allowed {
            Ok(())
        } else {
            Err(limited(decision.retry_after, limiter.items(&decision)))
        }
    }
}

/// Puts the per-IP limit around `routes`; the route lookup layer must wrap it.
pub(crate) fn with_ip_limit(routes: Router, limits: RateLimits) -> Router {
    routes.layer(middleware::from_fn_with_state(limits, limit_ip))
}

/// Puts only the per-IP limits around `routes`, which authenticate bearer tokens with
/// `verifier` themselves and answer `401` when they refuse one.
///
/// The MCP endpoint mounts outside the route table (mcp-host design D2), so it asks for
/// the same first gates the gateway applies to every other public request.
pub fn ip_limited(routes: Router, limits: RateLimits, verifier: Arc<dyn TokenVerifier>) -> Router {
    with_ip_limit(
        routes.layer(middleware::from_fn_with_state(verifier, limit_refused)),
        limits,
    )
}

/// [`Unauthenticated`] for routes that authenticate their requests themselves.
async fn limit_refused(
    State(verifier): State<Arc<dyn TokenVerifier>>,
    request: Request,
    next: Next,
) -> Response {
    let Some(unauthenticated) = request.extensions().get::<Unauthenticated>().cloned() else {
        return rejection(Problem::core(CoreProblem::Internal));
    };
    let Some(token) = bearer(request.headers()) else {
        return match unauthenticated.take() {
            Ok(()) => next.run(request).await,
            Err(limited) => limited,
        };
    };
    let lookup = match unauthenticated.bearer(&*verifier, &token).await {
        Ok(Bearer::Check(lookup)) => lookup,
        Ok(Bearer::Expired) => return next.run(request).await,
        Ok(Bearer::Forged) => {
            return match unauthenticated.take() {
                Ok(()) => next.run(request).await,
                Err(limited) => limited,
            };
        }
        Err(refused) => return refused,
    };
    if lookup.is_charged() {
        // Checked by itself: the answer may take as long as a tool call, and its status
        // does not tell whether the token or the tool failed.
        return match settled_bearer(verifier, token, lookup).await {
            Some(Ok(_)) => next.run(request).await,
            // The routes word the refusal.
            Some(Err(problem)) if problem.status() == StatusCode::UNAUTHORIZED => {
                next.run(request).await
            }
            Some(Err(problem)) => rejection(problem),
            None => rejection(Problem::core(CoreProblem::Internal)),
        };
    }
    let response = next.run(request).await;
    if response.status() == StatusCode::UNAUTHORIZED {
        lookup.refused_bearer(&*verifier, &token).await;
    }
    response
}

/// Puts the per-principal limits around `routes`; the authentication layer must wrap
/// it.
pub(crate) fn with_principal_limit(routes: Router, limits: RateLimits) -> Router {
    routes.layer(middleware::from_fn_with_state(limits, limit_principal))
}

async fn limit_ip(State(limits): State<RateLimits>, mut request: Request, next: Next) -> Response {
    let Some(ip) = (limits.0.client_ip)(request.extensions(), request.headers()) else {
        return rejection(Problem::core(CoreProblem::Internal));
    };
    let ip = IpKey::from(ip);
    let decision = limits.0.ip.acquire(&ip, Instant::now());
    if !decision.allowed {
        return limited(decision.retry_after, limits.0.ip.items(&decision));
    }
    request.extensions_mut().insert(Unauthenticated {
        limits: limits.clone(),
        ip,
    });
    let mut response = next.run(request).await;
    annotate(response.headers_mut(), limits.0.ip.items(&decision));
    response
}

async fn limit_principal(
    State(limits): State<RateLimits>,
    request: Request,
    next: Next,
) -> Response {
    let Some(principal) = request.extensions().get::<Principal>() else {
        return next.run(request).await;
    };
    let holder = match (principal.account_id(), principal.link_id()) {
        (Some(account), _) => Holder::Account(account),
        (None, Some(link)) => Holder::Link(link.clone()),
        // Every principal kind has one or the other; nothing to count otherwise.
        (None, None) => return next.run(request).await,
    };
    let client_key = (holder, principal.client_id().cloned());
    let account = principal.account_id();
    let Limits {
        client: by_client,
        account: by_account,
        ..
    } = &*limits.0;
    let now = Instant::now();
    // Decide and take under both locks (always client, then account): a refused
    // request costs no quota, and concurrent requests cannot all pass one check.
    let (client, account) = {
        let mut clients = by_client.lock(now);
        let mut accounts = by_account.lock(now);
        let client = by_client.decide(clients.tat(&client_key, now), now);
        let account = account.map(|id| (id, by_account.decide(accounts.tat(&id, now), now)));
        let mut wait = Duration::ZERO;
        let mut refused = Vec::new();
        if !client.allowed {
            wait = wait.max(client.retry_after);
            refused.extend(by_client.items(&client));
        }
        if let Some((_, account)) = account.filter(|(_, decision)| !decision.allowed) {
            wait = wait.max(account.retry_after);
            refused.extend(by_account.items(&account));
        }
        if !refused.is_empty() {
            return limited(wait, refused);
        }
        clients.take(&client_key, client.tat, by_client.capacity);
        if let Some((id, decision)) = account {
            accounts.take(&id, decision.tat, by_account.capacity);
        }
        (client, account.map(|(_, decision)| decision))
    };
    let mut response = next.run(request).await;
    annotate(response.headers_mut(), by_client.items(&client));
    if let Some(account) = account {
        annotate(response.headers_mut(), by_account.items(&account));
    }
    response
}

/// `429 rate-limited` after `wait`, with the refusing limits' header `items`.
fn limited(wait: Duration, items: impl IntoIterator<Item = (HeaderName, String)>) -> Response {
    let mut response = rejection(Problem::core(CoreProblem::RateLimited));
    let headers = response.headers_mut();
    headers.insert(RETRY_AFTER, HeaderValue::from(ceil_secs(wait).max(1)));
    annotate(headers, items);
    response
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::routing::get;
    use http::Method;
    use stube_identity::authn::ip::{ClientIpConfig, ForwardedHeader};
    use stube_sdk::openapi::openapi::path::Operation;
    use stube_sdk::{HouseholdId, Id, Jti, PrincipalKind, ProtocolSpec, RouteMeta, RouteSpec};

    use super::*;
    use crate::testing::{
        FakeAppPasswordVerifier, FakeVerifier, FakeWebSessions, TestModule, contributions, ctx,
        limits_with, send_from,
    };
    use crate::{RouteTable, Verifiers};

    const PEER: &str = "198.51.100.7:4711";

    fn files() -> TestModule {
        TestModule::new("files", |c| {
            c.add(RouteSpec::new(
                1,
                Method::GET,
                "/items",
                get(|| async { "items" }),
                Operation::new(),
            ));
        })
    }

    fn app(tokens: FakeVerifier, limits: &RateLimits) -> Router {
        app_of(files(), tokens, limits)
    }

    fn app_of(module: TestModule, tokens: FakeVerifier, limits: &RateLimits) -> Router {
        let verifiers = Verifiers::builder()
            .token(Arc::new(tokens))
            .app_password(Arc::new(FakeAppPasswordVerifier::default()))
            .build()
            .unwrap();
        crate::with_error_rendering(
            RouteTable::build(&contributions(vec![module]).unwrap())
                .unwrap()
                .router(
                    &ctx,
                    &verifiers,
                    &crate::testing::binding(),
                    limits,
                    &crate::testing::idempotency(),
                ),
        )
    }

    /// `ip`, `client` and `account` bursts, each refilling one request a minute.
    fn config(ip: u32, client: u32, account: u32) -> RateLimitConfig {
        let one = NonZeroU32::MIN;
        let burst = |n| Quota::new(one, NonZeroU32::new(n).unwrap());
        RateLimitConfig {
            ip: burst(ip),
            ip_unauthenticated: burst(1000),
            client: burst(client),
            account: burst(account),
        }
    }

    /// A user of `account` in `household` signed in with `client`.
    fn member(account: AccountId, household: HouseholdId, client: &str) -> Principal {
        Principal::mint(
            PrincipalKind::User,
            Jti::new(client),
            ["files:read"].into_iter().collect(),
        )
        .with_account_id(account)
        .with_household_id(household)
        .with_client_id(ClientId::new(client))
    }

    async fn get_items(app: &Router, peer: &str, token: &str) -> (StatusCode, HeaderMap, String) {
        let bearer = format!("Bearer {token}");
        send_from(
            app.clone(),
            peer,
            "GET",
            "/api/files/v1/items",
            &[("authorization", &bearer)],
        )
        .await
    }

    #[tokio::test]
    async fn garbage_tokens_hit_ip_429_without_verifier_calls() {
        let calls = Arc::new(AtomicUsize::new(0));
        let app = app(
            FakeVerifier::default().counting(Arc::clone(&calls)),
            &limits_with(config(3, 1000, 1000)),
        );
        for _ in 0..3 {
            let (status, headers, _) = get_items(&app, PEER, "pat-garbage").await;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
            assert!(headers.contains_key(RATELIMIT_POLICY), "{headers:?}");
        }
        for _ in 0..5 {
            let (status, headers, body) = get_items(&app, PEER, "pat-garbage").await;
            assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
            assert!(body.contains("urn:stube:problem:rate-limited"), "{body}");
            assert!(headers.contains_key(RETRY_AFTER), "{headers:?}");
            assert_eq!(headers[RATELIMIT_POLICY], "\"ip\";q=3;w=180");
            assert!(
                headers[RATELIMIT]
                    .to_str()
                    .unwrap()
                    .starts_with("\"ip\";r=0;"),
                "{headers:?}"
            );
        }
        assert_eq!(
            calls.load(Ordering::SeqCst),
            3,
            "verifier not called when limited"
        );
    }

    #[tokio::test]
    async fn ipv6_addresses_in_one_slash64_share_a_bucket() {
        let app = app(FakeVerifier::default(), &limits_with(config(2, 1000, 1000)));
        let peers = [
            "[2001:db8:1:2::1]:1",
            "[2001:db8:1:2:ffff::7]:2",
            "[2001:db8:1:2:1234:5678:9abc:def0]:3",
        ];
        let mut statuses = Vec::new();
        for peer in peers {
            statuses.push(get_items(&app, peer, "x").await.0);
        }
        assert_eq!(
            statuses,
            [
                StatusCode::UNAUTHORIZED,
                StatusCode::UNAUTHORIZED,
                StatusCode::TOO_MANY_REQUESTS
            ]
        );
        // Another /64 has its own bucket, and IPv4 addresses are keyed one by one.
        let (other, _, _) = get_items(&app, "[2001:db8:1:3::1]:1", "x").await;
        assert_eq!(other, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn untrusted_x_forwarded_for_is_ignored() {
        let trusted = ClientIpConfig::new(
            vec!["10.0.0.0/8".parse().unwrap()],
            ForwardedHeader::XForwardedFor,
        );
        let limits = RateLimits::new(
            &config(2, 1000, 1000),
            Arc::new(move |extensions, headers| trusted.resolve(extensions, headers)),
        );
        let app = app(FakeVerifier::default(), &limits);
        let mut statuses = Vec::new();
        for n in 1..=3 {
            let forged = format!("192.0.2.{n}");
            let (status, _, _) = send_from(
                app.clone(),
                "203.0.113.5:443",
                "GET",
                "/api/files/v1/items",
                &[("x-forwarded-for", &forged)],
            )
            .await;
            statuses.push(status);
        }
        assert_eq!(statuses[2], StatusCode::TOO_MANY_REQUESTS, "{statuses:?}");

        // Behind a trusted proxy, the forwarded client is counted instead.
        let (status, _, _) = send_from(
            app.clone(),
            "10.0.0.2:443",
            "GET",
            "/api/files/v1/items",
            &[("x-forwarded-for", "192.0.2.200")],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }

    #[tokio::test]
    async fn exceeding_client_limit_returns_429_with_retry_after() {
        let account = Id::new();
        let app = app(
            FakeVerifier::default().accept("a", member(account, HouseholdId::new(), "app")),
            &limits_with(config(1000, 2, 1000)),
        );
        for _ in 0..2 {
            let (status, headers, _) = get_items(&app, PEER, "a").await;
            assert_eq!(status, StatusCode::OK);
            let policies: Vec<_> = headers.get_all(RATELIMIT_POLICY).iter().collect();
            assert_eq!(policies.len(), 3, "ip, client and account: {headers:?}");
        }
        let (status, headers, body) = get_items(&app, PEER, "a").await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert!(body.contains("urn:stube:problem:rate-limited"), "{body}");
        assert_eq!(headers[RETRY_AFTER], "60");
        assert_eq!(headers[RATELIMIT_POLICY], "\"client\";q=2;w=120");
    }

    #[tokio::test]
    async fn second_client_of_same_account_is_not_limited() {
        let (account, household) = (Id::new(), HouseholdId::new());
        let app = app(
            FakeVerifier::default()
                .accept("web", member(account, household, "stube-web"))
                .accept("app", member(account, household, "stube-app")),
            &limits_with(config(1000, 2, 10)),
        );
        for _ in 0..2 {
            assert_eq!(get_items(&app, PEER, "web").await.0, StatusCode::OK);
        }
        assert_eq!(
            get_items(&app, PEER, "web").await.0,
            StatusCode::TOO_MANY_REQUESTS
        );
        assert_eq!(get_items(&app, PEER, "app").await.0, StatusCode::OK);
    }

    #[tokio::test]
    async fn account_aggregate_caps_many_clients() {
        let (account, household) = (Id::new(), HouseholdId::new());
        let mut tokens = FakeVerifier::default();
        for n in 0..5 {
            let client = format!("dyn-{n}");
            tokens = tokens.accept(&client, member(account, household, &client));
        }
        let app = app(tokens, &limits_with(config(1000, 2, 3)));
        let mut statuses = Vec::new();
        for n in 0..5 {
            statuses.push(get_items(&app, PEER, &format!("dyn-{n}")).await.0);
        }
        assert_eq!(
            statuses,
            [
                StatusCode::OK,
                StatusCode::OK,
                StatusCode::OK,
                StatusCode::TOO_MANY_REQUESTS,
                StatusCode::TOO_MANY_REQUESTS
            ]
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 8)]
    async fn concurrent_requests_are_admitted_only_within_the_burst() {
        let account = Id::new();
        let app = app(
            FakeVerifier::default().accept("a", member(account, HouseholdId::new(), "app")),
            &limits_with(config(1000, 3, 1000)),
        );
        let requests: Vec<_> = (0..64)
            .map(|n| {
                let app = app.clone();
                // From many addresses, so only the principal limits can refuse.
                tokio::spawn(async move { get_items(&app, &format!("192.0.2.{n}:1"), "a").await.0 })
            })
            .collect();
        let mut admitted = 0;
        for request in requests {
            if request.await.unwrap() == StatusCode::OK {
                admitted += 1;
            }
        }
        assert_eq!(admitted, 3);
    }

    #[tokio::test]
    async fn link_principals_are_keyed_by_link() {
        let link = |uuid: &str| {
            Principal::mint_link(
                format!("stube:core:link:{uuid}").parse().unwrap(),
                HouseholdId::new(),
                Jti::new(uuid),
                ["files:read"].into_iter().collect(),
            )
        };
        let app = app(
            FakeVerifier::default()
                .accept("one", link("0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10"))
                .accept("two", link("0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b11")),
            &limits_with(config(1000, 2, 1000)),
        );
        for _ in 0..2 {
            assert_eq!(get_items(&app, PEER, "one").await.0, StatusCode::OK);
        }
        assert_eq!(
            get_items(&app, PEER, "one").await.0,
            StatusCode::TOO_MANY_REQUESTS
        );
        assert_eq!(get_items(&app, PEER, "two").await.0, StatusCode::OK);
    }

    /// Limits where only `ip_unauthenticated`, with a burst of `burst`, can refuse.
    fn unauthenticated(burst: u32) -> RateLimits {
        limits_with(RateLimitConfig {
            ip_unauthenticated: Quota::new(NonZeroU32::MIN, NonZeroU32::new(burst).unwrap()),
            ..config(100_000, 100_000, 100_000)
        })
    }

    /// `files` with a protocol route, behind a web session, an app password and
    /// every kind of bearer token.
    fn web_app(limits: &RateLimits, calls: &Arc<AtomicUsize>) -> Router {
        let scopes = || ["files:read"].into_iter().collect();
        let link = Principal::mint_link(
            "stube:core:link:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10"
                .parse()
                .unwrap(),
            HouseholdId::new(),
            Jti::new("link"),
            scopes(),
        );
        let who = || member(Id::new(), HouseholdId::new(), "app");
        let sessions = FakeWebSessions::default().session("s1", "web", "csrf-1");
        let verifiers = Verifiers::builder()
            .token(Arc::new(
                FakeVerifier::default()
                    .accept("good", who())
                    .accept("web", who())
                    .accept("pat-good", who())
                    .accept("link", link)
                    .fail("down", Problem::core(CoreProblem::Internal))
                    .counting(Arc::clone(calls)),
            ))
            .app_password(Arc::new(FakeAppPasswordVerifier::default().accept(
                "alice",
                "pw",
                who(),
            )))
            .web_session(Arc::new(sessions), "https://home.example")
            .build()
            .unwrap();
        let module = TestModule::new("files", |c| {
            c.add(RouteSpec::new(
                1,
                Method::GET,
                "/items",
                get(|| async { "items" }),
                Operation::new(),
            ))
            .add(
                ProtocolSpec::new("/dav/files/{*path}", get(|| async { "dav" }))
                    .with_meta(RouteMeta::protocol()),
            );
        });
        crate::with_error_rendering(
            RouteTable::build(&contributions(vec![module]).unwrap())
                .unwrap()
                .router(
                    &ctx,
                    &verifiers,
                    &crate::testing::binding(),
                    limits,
                    &crate::testing::idempotency(),
                ),
        )
    }

    const REST: &str = "/api/files/v1/items";
    const DAV: &str = "/dav/files/a";
    const VALID_COOKIE: (&str, &str) = ("cookie", "__Host-stube_web=s1");
    const BAD_COOKIE: (&str, &str) = ("cookie", "__Host-stube_web=gone");
    /// `alice:pw` and `alice:no`.
    const VALID_PASSWORD: (&str, &str) = ("authorization", "Basic YWxpY2U6cHc=");
    const BAD_PASSWORD: (&str, &str) = ("authorization", "Basic YWxpY2U6bm8=");

    async fn status(app: &Router, path: &str, header: Option<(&str, &str)>) -> StatusCode {
        let headers: Vec<_> = header.into_iter().collect();
        send_from(app.clone(), PEER, "GET", path, &headers).await.0
    }

    #[tokio::test]
    async fn forged_tokens_do_not_lock_out_valid_signed_ones() {
        let app = web_app(&unauthenticated(3), &Arc::default());
        for _ in 0..3 {
            let (status, _, _) = get_items(&app, PEER, "forged").await;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
        }
        let (refused, headers, _) = get_items(&app, PEER, "forged").await;
        assert_eq!(refused, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            headers[RATELIMIT_POLICY],
            "\"ip_unauthenticated\";q=3;w=180"
        );
        assert_eq!(headers[RETRY_AFTER], "60");
        for token in ["good", "link"] {
            assert_eq!(get_items(&app, PEER, token).await.0, StatusCode::OK);
        }
        // Another address has its own budget.
        let (other, _, _) = get_items(&app, "198.51.100.8:1", "forged").await;
        assert_eq!(other, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn expired_tokens_cost_nothing() {
        let app = web_app(&unauthenticated(1), &Arc::default());
        for _ in 0..5 {
            let (status, _, _) = get_items(&app, PEER, "expired").await;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
        }
        assert_eq!(status(&app, REST, None).await, StatusCode::OK);
        // The budget is spent: an expired token still learns that it must refresh.
        assert_eq!(
            status(&app, REST, None).await,
            StatusCode::TOO_MANY_REQUESTS
        );
        let (status, _, _) = get_items(&app, PEER, "expired").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn anonymous_and_unreadable_requests_are_counted() {
        for (path, header, first) in [
            (REST, None, StatusCode::OK),
            (DAV, None, StatusCode::UNAUTHORIZED),
            (
                REST,
                Some(("authorization", "Digest x")),
                StatusCode::UNAUTHORIZED,
            ),
            (REST, Some(VALID_PASSWORD), StatusCode::UNAUTHORIZED),
        ] {
            let app = web_app(&unauthenticated(1), &Arc::default());
            assert_eq!(status(&app, path, header).await, first, "{path} {header:?}");
            assert_eq!(
                status(&app, path, header).await,
                StatusCode::TOO_MANY_REQUESTS,
                "{path} {header:?}"
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn refused_credentials_never_lock_out_a_valid_one_beside_them() {
        for (path, valid, bad) in [
            (REST, VALID_COOKIE, BAD_COOKIE),
            (
                REST,
                ("authorization", "Bearer pat-good"),
                ("authorization", "Bearer pat-bad"),
            ),
            (DAV, VALID_PASSWORD, BAD_PASSWORD),
        ] {
            let app = web_app(&unauthenticated(1), &Arc::default());
            for _ in 0..200 {
                assert_eq!(status(&app, path, Some(valid)).await, StatusCode::OK);
            }
            // The valid ones cost nothing: the whole budget and reserve are left.
            for _ in 0..=LOOKUP_RESERVE.burst.get() {
                assert_eq!(
                    status(&app, path, Some(bad)).await,
                    StatusCode::UNAUTHORIZED
                );
            }
            for _ in 0..200 {
                assert_eq!(
                    status(&app, path, Some(bad)).await,
                    StatusCode::TOO_MANY_REQUESTS
                );
                assert_eq!(status(&app, path, Some(valid)).await, StatusCode::OK);
            }
            assert_eq!(get_items(&app, PEER, "good").await.0, StatusCode::OK);
        }
    }

    /// A browser tab whose session ended keeps asking for thumbnails, at the defaults.
    #[tokio::test(start_paused = true)]
    async fn a_dead_cookie_does_not_disturb_a_valid_session_for_half_an_hour() {
        let app = web_app(&limits_with(RateLimitConfig::default()), &Arc::default());
        assert_eq!(status(&app, REST, Some(VALID_COOKIE)).await, StatusCode::OK);
        for _ in 0..1000 {
            status(&app, REST, Some(BAD_COOKIE)).await;
        }
        // Longer than an exemption lasts without use.
        for _ in 0..1800 {
            for _ in 0..6 {
                status(&app, REST, Some(BAD_COOKIE)).await;
            }
            assert_eq!(status(&app, REST, Some(VALID_COOKIE)).await, StatusCode::OK);
            tokio::time::advance(Duration::from_secs(1)).await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_accepted_credential_is_verified_every_time_and_loses_its_exemption() {
        let calls = Arc::new(AtomicUsize::new(0));
        let tokens = FakeVerifier::default()
            .accept("pat-good", member(Id::new(), HouseholdId::new(), "app"))
            .counting(Arc::clone(&calls));
        let revoked = tokens.revoked();
        let app = app(tokens, &unauthenticated(1));
        for _ in 0..5 {
            assert_eq!(get_items(&app, PEER, "pat-good").await.0, StatusCode::OK);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 5);
        revoked.lock().unwrap().insert("pat-good".to_owned());
        for _ in 0..100 {
            get_items(&app, PEER, "pat-good").await;
        }
        // Its first refusal used the budget, the others only the reserve.
        assert_eq!(calls.load(Ordering::SeqCst), 5 + 1 + 60);
    }

    /// Whoever holds a revoked token that has not expired gets no more lookups with it than
    /// with any other bad credential, and nobody else's tokens suffer.
    #[tokio::test(start_paused = true)]
    async fn revoked_signed_tokens_are_looked_up_within_the_budget_only() {
        let calls = Arc::new(AtomicUsize::new(0));
        let who = || member(Id::new(), HouseholdId::new(), "app");
        let tokens = FakeVerifier::default()
            .accept("good", who())
            .accept("fresh", who())
            .reject("revoked")
            .counting(Arc::clone(&calls));
        let app = app(tokens, &unauthenticated(1));
        // Credentials anybody can make up use up what they can.
        for _ in 0..100 {
            get_items(&app, PEER, "forged").await;
            get_items(&app, PEER, "pat-bad").await;
        }
        assert_eq!(get_items(&app, PEER, "good").await.0, StatusCode::OK);
        assert_eq!(calls.swap(0, Ordering::SeqCst), 60 + 1);

        let mut answers = Vec::new();
        for _ in 0..100 {
            answers.push(get_items(&app, PEER, "revoked").await.0);
        }
        assert!(answers[..60].iter().all(|a| *a == StatusCode::UNAUTHORIZED));
        assert!(
            answers[60..]
                .iter()
                .all(|a| *a == StatusCode::TOO_MANY_REQUESTS)
        );
        assert_eq!(calls.load(Ordering::SeqCst), 60);
        assert_eq!(get_items(&app, PEER, "good").await.0, StatusCode::OK);
        let elsewhere = get_items(&app, "198.51.100.8:1", "fresh").await.0;
        assert_eq!(elsewhere, StatusCode::OK);
    }

    #[tokio::test(start_paused = true)]
    async fn a_token_that_expires_while_exempt_costs_nothing() {
        let tokens = FakeVerifier::default()
            .accept("aging-token", member(Id::new(), HouseholdId::new(), "app"));
        let ended = tokens.revoked();
        let app = app(tokens, &unauthenticated(1));
        assert_eq!(get_items(&app, PEER, "aging-token").await.0, StatusCode::OK);
        ended.lock().unwrap().insert("aging-token".to_owned());
        for _ in 0..100 {
            let answer = get_items(&app, PEER, "aging-token").await.0;
            assert_eq!(answer, StatusCode::UNAUTHORIZED);
        }
        let forged = get_items(&app, PEER, "forged").await.0;
        assert_eq!(forged, StatusCode::UNAUTHORIZED, "the budget is whole");
    }

    /// `count` requests with `token` at once.
    async fn at_once(app: &Router, token: &'static str, count: usize) -> Vec<StatusCode> {
        let requests: Vec<_> = (0..count)
            .map(|_| {
                let app = app.clone();
                tokio::spawn(async move { get_items(&app, PEER, token).await.0 })
            })
            .collect();
        let mut answers = Vec::with_capacity(count);
        for request in requests {
            answers.push(request.await.unwrap());
        }
        answers
    }

    #[tokio::test(start_paused = true)]
    async fn parallel_refused_lookups_stay_within_the_budget() {
        for delay in [Duration::ZERO, Duration::from_millis(500)] {
            let calls = Arc::new(AtomicUsize::new(0));
            let tokens = FakeVerifier::default()
                .slow(delay)
                .counting(Arc::clone(&calls));
            let limits = limits_with(RateLimitConfig::default());
            let app = app(tokens, &limits);
            for _ in 0..20 {
                at_once(&app, "pat-bad", 200).await;
            }
            let calls = calls.load(Ordering::SeqCst);
            // Both bursts, and what they regain in the time the requests took.
            let regained = if delay.is_zero() { 0 } else { 6 * 40 };
            assert!((60..=120 + regained).contains(&calls), "{delay:?}: {calls}");
            assert_eq!(limits.0.slots.addresses(), 0);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_valid_credential_seen_first_in_many_parallel_requests_is_served() {
        let tokens = FakeVerifier::default()
            .accept("pat-good", member(Id::new(), HouseholdId::new(), "app"))
            .slow(Duration::from_millis(500));
        let app = app(tokens, &unauthenticated(60));
        let answers = at_once(&app, "pat-good", 500).await;
        assert!(answers.iter().all(|status| *status == StatusCode::OK));
    }

    #[tokio::test(start_paused = true)]
    async fn lookups_that_time_out_stay_charged_and_given_up_ones_keep_their_turn() {
        let calls = Arc::new(AtomicUsize::new(0));
        let tokens = FakeVerifier::default()
            .slow(Duration::from_secs(3600))
            .counting(Arc::clone(&calls));
        let limits = unauthenticated(1);
        let app = app(tokens, &limits);
        assert_eq!(
            get_items(&app, PEER, "pat-bad").await.0,
            StatusCode::INTERNAL_SERVER_ERROR
        );
        let forged = get_items(&app, PEER, "forged").await.0;
        assert_eq!(forged, StatusCode::TOO_MANY_REQUESTS, "it cost the budget");
        for _ in 0..100 {
            let given_up = get_items(&app, PEER, "pat-bad");
            let _ = tokio::time::timeout(Duration::from_millis(1), given_up).await;
        }
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1 + lookup::LOOKUPS_IN_FLIGHT,
            "checks run on, so hanging up makes no room for more"
        );
        tokio::time::sleep(Duration::from_secs(11)).await;
        assert_eq!(limits.0.slots.addresses(), 0);
    }

    /// Whoever hangs up early must not use up what other people's new tokens need.
    #[tokio::test(start_paused = true)]
    async fn a_valid_credential_costs_nothing_when_its_request_is_given_up() {
        for token in ["good", "pat-good", "link"] {
            let calls = Arc::new(AtomicUsize::new(0));
            let link = Principal::mint_link(
                "stube:core:link:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10"
                    .parse()
                    .unwrap(),
                HouseholdId::new(),
                Jti::new("link"),
                ["files:read"].into_iter().collect(),
            );
            let who = || member(Id::new(), HouseholdId::new(), "app");
            let tokens = FakeVerifier::default()
                .accept("good", who())
                .accept("pat-good", who())
                .accept("link", link)
                .slow(Duration::from_millis(5))
                .counting(Arc::clone(&calls));
            let limits = unauthenticated(1);
            let app = app(tokens, &limits);
            for _ in 0..200 {
                let given_up = get_items(&app, PEER, token);
                let _ = tokio::time::timeout(Duration::from_millis(1), given_up).await;
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            assert!(calls.load(Ordering::SeqCst) >= 200, "{token}");
            let forged = get_items(&app, PEER, "forged").await.0;
            assert_eq!(forged, StatusCode::UNAUTHORIZED, "{token}: budget is whole");
            assert_eq!(get_items(&app, PEER, token).await.0, StatusCode::OK);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn repeated_outages_count_for_credentials_not_accepted_lately() {
        let calls = Arc::new(AtomicUsize::new(0));
        let tokens = FakeVerifier::default()
            .fail("down", Problem::core(CoreProblem::Internal))
            .counting(Arc::clone(&calls));
        let app = app(tokens, &unauthenticated(1));
        for n in 0..100 {
            let expected = if n < 61 {
                StatusCode::INTERNAL_SERVER_ERROR
            } else {
                StatusCode::TOO_MANY_REQUESTS
            };
            let answer = get_items(&app, PEER, "down").await.0;
            assert_eq!(answer, expected, "request {n}");
        }
        assert_eq!(calls.load(Ordering::SeqCst), 61);
    }

    #[tokio::test(start_paused = true)]
    async fn a_token_revoked_during_parallel_use_loses_its_exemption() {
        let calls = Arc::new(AtomicUsize::new(0));
        let tokens = FakeVerifier::default()
            .accept("good", member(Id::new(), HouseholdId::new(), "app"))
            .slow(Duration::from_millis(5))
            .counting(Arc::clone(&calls));
        let revoked = tokens.revoked();
        let limits = unauthenticated(1);
        let app = app(tokens, &limits);
        assert!(at_once(&app, "good", 50).await.contains(&StatusCode::OK));
        let used = {
            let app = app.clone();
            tokio::spawn(async move { at_once(&app, "good", 50).await })
        };
        tokio::time::sleep(Duration::from_millis(1)).await;
        revoked.lock().unwrap().insert("good".to_owned());
        let refused = at_once(&app, "good", 50).await;
        assert!(refused.iter().all(|a| *a == StatusCode::UNAUTHORIZED));
        // These were verified before the token was revoked.
        assert!(used.await.unwrap().iter().all(|a| *a == StatusCode::OK));

        assert_eq!(limits.0.accepted.held(), 0);
        calls.store(0, Ordering::SeqCst);
        for _ in 0..20 {
            at_once(&app, "good", 50).await;
        }
        assert!(calls.load(Ordering::SeqCst) <= 61);
    }

    #[tokio::test]
    async fn share_link_tokens_are_not_remembered() {
        let limits = unauthenticated(1);
        let app = web_app(&limits, &Arc::default());
        for _ in 0..100 {
            assert_eq!(get_items(&app, PEER, "link").await.0, StatusCode::OK);
        }
        assert_eq!(limits.0.accepted.held(), 0);
        assert_eq!(get_items(&app, PEER, "good").await.0, StatusCode::OK);
        assert_eq!(limits.0.accepted.held(), 1);
    }

    /// Identity's own throttle did not look at the password.
    #[tokio::test]
    async fn a_throttled_app_password_is_429_and_keeps_its_exemption() {
        struct Throttled(Principal, std::sync::atomic::AtomicBool);
        impl stube_sdk::AppPasswordVerifier for Throttled {
            fn verify<'a>(
                &'a self,
                _: &'a str,
                _: &'a str,
            ) -> stube_sdk::BoxFuture<'a, Result<Principal, Problem>> {
                let throttled = self.1.swap(true, Ordering::SeqCst);
                let answer = if throttled {
                    let wait = HeaderValue::from_static("900");
                    Err(Problem::core(CoreProblem::RateLimited).with_header(RETRY_AFTER, wait))
                } else {
                    Ok(self.0.clone())
                };
                Box::pin(std::future::ready(answer))
            }
        }
        let limits = unauthenticated(1);
        let who = member(Id::new(), HouseholdId::new(), "app");
        let verifiers = Verifiers::builder()
            .token(Arc::new(FakeVerifier::default()))
            .app_password(Arc::new(Throttled(who, false.into())))
            .build()
            .unwrap();
        let module = TestModule::new("files", |c| {
            c.add(
                ProtocolSpec::new("/dav/files/{*path}", get(|| async { "dav" }))
                    .with_meta(RouteMeta::protocol()),
            );
        });
        let app = RouteTable::build(&contributions(vec![module]).unwrap())
            .unwrap()
            .router(
                &ctx,
                &verifiers,
                &crate::testing::binding(),
                &limits,
                &crate::testing::idempotency(),
            );
        assert_eq!(
            status(&app, DAV, Some(VALID_PASSWORD)).await,
            StatusCode::OK
        );
        for _ in 0..3 {
            let (status, headers, _) =
                send_from(app.clone(), PEER, "GET", DAV, &[VALID_PASSWORD]).await;
            assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
            assert_eq!(headers[RETRY_AFTER], "900");
        }
        assert_eq!(limits.0.accepted.held(), 1);
    }

    /// A tool call may take long; calls beside it must not wait for its turn.
    #[tokio::test(start_paused = true)]
    async fn long_answers_of_self_authenticating_routes_hold_no_turn() {
        let slow = get(|| async {
            tokio::time::sleep(Duration::from_secs(25)).await;
            "mcp"
        });
        let mut tokens = FakeVerifier::default();
        for n in 0..40 {
            let token = format!("agent-{n}");
            tokens = tokens.accept(&token, member(Id::new(), HouseholdId::new(), "agent"));
        }
        let routes = Router::new().route("/mcp", slow);
        let app = ip_limited(routes, unauthenticated(60), Arc::new(tokens));
        let calls: Vec<_> = (0..40)
            .map(|n| {
                let app = app.clone();
                let bearer = format!("Bearer agent-{n}");
                tokio::spawn(
                    async move { status(&app, "/mcp", Some(("authorization", &bearer))).await },
                )
            })
            .collect();
        for call in calls {
            assert_eq!(call.await.unwrap(), StatusCode::OK);
        }
    }

    #[tokio::test]
    async fn a_valid_credential_does_not_lift_the_limit_of_a_route_counted_per_address() {
        let module = || {
            TestModule::new("files", |c| {
                c.add(
                    RouteSpec::new(
                        1,
                        Method::GET,
                        "/items",
                        get(|| async { "items" }),
                        Operation::new(),
                    )
                    .with_meta(RouteMeta::rest(&Method::GET).counted_per_address()),
                );
            })
        };
        let tokens = || {
            FakeVerifier::default()
                .accept("good", member(Id::new(), HouseholdId::new(), "app"))
                .accept("pat-good", member(Id::new(), HouseholdId::new(), "app"))
        };
        for token in ["good", "pat-good"] {
            let app = app_of(module(), tokens(), &unauthenticated(3));
            for _ in 0..3 {
                assert_eq!(get_items(&app, PEER, token).await.0, StatusCode::OK);
            }
            assert_eq!(
                get_items(&app, PEER, token).await.0,
                StatusCode::TOO_MANY_REQUESTS
            );
        }
    }

    #[tokio::test]
    async fn requests_without_the_scope_count_for_their_principal() {
        let stranger = Principal::mint(
            PrincipalKind::User,
            Jti::new("t"),
            ["calendar:read"].into_iter().collect(),
        )
        .with_account_id(Id::new())
        .with_household_id(HouseholdId::new());
        let app = app(
            FakeVerifier::default().accept("a", stranger),
            &limits_with(config(1000, 2, 1000)),
        );
        for expected in [
            StatusCode::FORBIDDEN,
            StatusCode::FORBIDDEN,
            StatusCode::TOO_MANY_REQUESTS,
        ] {
            assert_eq!(get_items(&app, PEER, "a").await.0, expected);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn no_lookup_is_made_once_both_budgets_are_spent() {
        let calls = Arc::new(AtomicUsize::new(0));
        let app = web_app(&unauthenticated(1), &calls);
        for _ in 0..100 {
            get_items(&app, PEER, "pat-bad").await;
        }
        assert_eq!(calls.load(Ordering::SeqCst), 61);
    }

    /// The defaults let four people behind one address each load 1,000 thumbnails as
    /// fast as the network allows, by token or web session.
    #[tokio::test(start_paused = true)]
    async fn four_people_scroll_a_thousand_photos_each_at_one_address() {
        let household = HouseholdId::new();
        let mut tokens = FakeVerifier::default();
        let mut sessions = FakeWebSessions::default();
        for n in 0..4 {
            let person = format!("person-{n}");
            tokens = tokens.accept(&person, member(Id::new(), household, "stube-app"));
            sessions = sessions.session(&person, &person, "csrf");
        }
        let verifiers = Verifiers::builder()
            .token(Arc::new(tokens))
            .app_password(Arc::new(FakeAppPasswordVerifier::default()))
            .web_session(Arc::new(sessions), "https://home.example")
            .build()
            .unwrap();
        for web in [false, true] {
            let app = RouteTable::build(&contributions(vec![files()]).unwrap())
                .unwrap()
                .router(
                    &ctx,
                    &verifiers,
                    &crate::testing::binding(),
                    &limits_with(RateLimitConfig::default()),
                    &crate::testing::idempotency(),
                );
            for photo in 0..1000 {
                for n in 0..4 {
                    let header = if web {
                        ("cookie", format!("__Host-stube_web=person-{n}"))
                    } else {
                        ("authorization", format!("Bearer person-{n}"))
                    };
                    let header = Some((header.0, header.1.as_str()));
                    let answer = status(&app, REST, header).await;
                    assert_eq!(answer, StatusCode::OK, "photo {photo} of person {n}");
                }
            }
        }
    }

    /// How many requests get 429 of one phone pair and of a scrolling person, all at one
    /// address, in one minute. The phones are signed in to one account and send
    /// `per_second` requests each; the other person loads 1,000 thumbnails in the first
    /// five seconds.
    async fn backup_beside_scrolling(per_second: u64) -> (u32, u32) {
        let household = HouseholdId::new();
        let tokens = FakeVerifier::default()
            .accept("phones", member(Id::new(), household, "stube-app"))
            .accept("scroller", member(Id::new(), household, "stube-app"));
        let verifiers = Verifiers::builder()
            .token(Arc::new(tokens))
            .app_password(Arc::new(FakeAppPasswordVerifier::default()))
            .build()
            .unwrap();
        let app = RouteTable::build(&contributions(vec![files()]).unwrap())
            .unwrap()
            .router(
                &ctx,
                &verifiers,
                &crate::testing::binding(),
                &limits_with(RateLimitConfig::default()),
                &crate::testing::idempotency(),
            );
        let refused = async |token: &str| {
            let header = format!("Bearer {token}");
            let answer = status(&app, REST, Some(("authorization", &header))).await;
            u32::from(answer != StatusCode::OK)
        };
        let (mut phones, mut scroller) = (0, 0);
        for ms in (0..60_000_u64).step_by(5) {
            if ms % (1000 / per_second) == 0 {
                phones += refused("phones").await + refused("phones").await;
            }
            if ms < 5000 {
                scroller += refused("scroller").await;
            }
            tokio::time::advance(Duration::from_millis(5)).await;
        }
        (phones, scroller)
    }

    /// Two phones of one person back up photos the server already has, while somebody else
    /// scrolls. 40 requests a second is a phone that handles two photos at once, each in
    /// 100 ms with two requests.
    #[tokio::test(start_paused = true)]
    async fn two_phones_back_up_while_another_person_scrolls_at_one_address() {
        let refused = backup_beside_scrolling(40).await;
        assert_eq!(refused, (0, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn self_authenticating_routes_share_the_unauthenticated_limit() {
        async fn guard(request: Request, next: Next) -> Response {
            match bearer(request.headers()).as_deref() {
                Some("good") => next.run(request).await,
                _ => rejection(Problem::core(CoreProblem::Unauthenticated)),
            }
        }
        let app = |limits| {
            let routes = Router::new()
                .route("/mcp", get(|| async { "mcp" }))
                .layer(middleware::from_fn(guard));
            let tokens = FakeVerifier::default()
                .accept("good", member(Id::new(), HouseholdId::new(), "app"))
                .reject("revoked");
            ip_limited(routes, limits, Arc::new(tokens))
        };
        let bearer = |token| Some(("authorization", token));
        let revoked = app(unauthenticated(1));
        for n in 0..100 {
            let expected = if n < 61 {
                StatusCode::UNAUTHORIZED
            } else {
                StatusCode::TOO_MANY_REQUESTS
            };
            let answer = status(&revoked, "/mcp", bearer("Bearer revoked")).await;
            assert_eq!(answer, expected, "request {n}");
        }
        for refused in [None, bearer("Bearer forged")] {
            let app = app(unauthenticated(1));
            assert_eq!(
                status(&app, "/mcp", bearer("Bearer expired")).await,
                StatusCode::UNAUTHORIZED
            );
            assert_eq!(
                status(&app, "/mcp", refused).await,
                StatusCode::UNAUTHORIZED
            );
            assert_eq!(
                status(&app, "/mcp", refused).await,
                StatusCode::TOO_MANY_REQUESTS
            );
            assert_eq!(
                status(&app, "/mcp", bearer("Bearer good")).await,
                StatusCode::OK
            );
        }
    }

    /// Which of the limits.
    type Pick = fn(&Limits) -> &Limiter<IpKey>;

    /// One address whose checks are charged to the main budget, and one whose checks are
    /// charged to the reserve; both limits take one request per second.
    fn budgets() -> [(Unauthenticated, Pick); 2] {
        let of = |quota| Unauthenticated {
            limits: limits_with(RateLimitConfig {
                ip_unauthenticated: quota,
                ..config(100_000, 100_000, 100_000)
            }),
            ip: IpKey::V4(1),
        };
        let spent = of(quota(1, 1));
        spent.take().unwrap();
        [
            (of(quota(60, 60)), |limits| &limits.ip_unauthenticated),
            (spent, |limits| &limits.lookup_reserve),
        ]
    }

    /// How long `limiter` needs to drain what `address` still owes.
    fn owed(address: &Unauthenticated, limiter: Pick) -> Duration {
        let now = Instant::now();
        let buckets = limiter(&address.limits.0).buckets.lock().unwrap();
        buckets.tat(&address.ip, now).saturating_duration_since(now)
    }

    async fn check(address: &Unauthenticated, credential: &str) -> Lookup {
        address.lookup("cookie", credential).await.unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_accepted_check_leaves_a_later_charge_alone() {
        let who = member(Id::new(), HouseholdId::new(), "app");
        for (address, limiter) in budgets() {
            let slow = check(&address, "slow").await;
            tokio::time::advance(Duration::from_millis(1500)).await;
            let _later = check(&address, "later").await;
            slow.accepted(&who);
            assert_eq!(owed(&address, limiter), Duration::from_secs(1));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_half_drained_charge_gives_back_its_other_half() {
        let who = member(Id::new(), HouseholdId::new(), "app");
        for (address, limiter) in budgets() {
            let half = check(&address, "half").await;
            tokio::time::advance(Duration::from_millis(500)).await;
            let _later = check(&address, "later").await;
            half.accepted(&who);
            assert_eq!(owed(&address, limiter), Duration::from_secs(1));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_refund_moves_the_open_charges_behind_it() {
        let who = member(Id::new(), HouseholdId::new(), "app");
        for (address, limiter) in budgets() {
            let first = check(&address, "first").await;
            let second = check(&address, "second").await;
            first.accepted(&who);
            // The second charge drains in the first one's place, before the third is made.
            tokio::time::advance(Duration::from_millis(1500)).await;
            let _third = check(&address, "third").await;
            second.accepted(&who);
            assert_eq!(owed(&address, limiter), Duration::from_secs(1));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn overlapping_accepted_checks_give_back_exactly_their_own_charges() {
        let who = member(Id::new(), HouseholdId::new(), "app");
        for (address, limiter) in budgets() {
            let mut open = Vec::new();
            for n in 0..lookup::LOOKUPS_IN_FLIGHT {
                open.push(check(&address, &n.to_string()).await);
            }
            open.remove(3).refused();
            // Last, first, last, ...: no order may matter.
            while let Some(last) = open.pop() {
                last.accepted(&who);
                if !open.is_empty() {
                    open.remove(0).accepted(&who);
                }
            }
            assert_eq!(owed(&address, limiter), Duration::from_secs(1));
        }
    }

    #[test]
    fn oldest_key_is_dropped_at_capacity() {
        let limiter = Limiter::new("ip", quota(1, 1), 2);
        let now = Instant::now();
        for key in [1, 2, 3] {
            assert!(limiter.acquire(&key, now).allowed);
        }
        // Key 1 was dropped for key 3, so its bucket is full again; 3 is spent.
        assert!(limiter.acquire(&1, now).allowed);
        assert!(!limiter.acquire(&3, now).allowed);
    }

    #[tokio::test(start_paused = true)]
    async fn idle_keys_are_swept_after_a_minute() {
        let limiter = Limiter::new("ip", quota(60, 1), 10);
        assert!(limiter.acquire(&1, Instant::now()).allowed);
        tokio::time::advance(SWEEP_EVERY).await;
        assert!(limiter.acquire(&2, Instant::now()).allowed);
        let buckets = limiter.buckets.lock().unwrap();
        assert_eq!(buckets.tats.keys().collect::<Vec<_>>(), [&2]);
        assert_eq!(
            buckets
                .order
                .iter()
                .map(|(key, _)| *key)
                .collect::<Vec<_>>(),
            [2]
        );
    }

    #[test]
    fn recently_used_key_outlives_older_ones_at_capacity() {
        let limiter = Limiter::new("ip", quota(60, 5), 2);
        let now = Instant::now();
        for key in [1, 2, 1, 3] {
            assert!(limiter.acquire(&key, now).allowed);
        }
        let buckets = limiter.buckets.lock().unwrap();
        let mut held: Vec<_> = buckets.tats.keys().copied().collect();
        held.sort_unstable();
        assert_eq!(held, [1, 3], "key 2 was the least recently used");
    }
}
