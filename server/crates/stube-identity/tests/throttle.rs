//! Brute-force throttling of sign-in: fixed windows per submitted username
//! and per client IP, checked before any credential is evaluated.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use std::net::IpAddr;

use stube_identity::accounts::{Accounts, NewAccount};
use stube_identity::authn::ip::{ForwardedHeader, client_ip};
use stube_identity::authn::login::LoginError;
use stube_identity::authn::totp::TotpSecret;
use stube_identity::clock::Clock;
use stube_sdk::AccountId;

use common::Fixture;

const PASSWORD: &str = "correct horse battery";

fn ip(s: &str) -> IpAddr {
    s.parse().unwrap()
}

/// `alice` with a password and TOTP authenticator.
async fn alice(fx: &Fixture) -> (AccountId, TotpSecret) {
    let id = Accounts::new(fx.db().clone())
        .create(NewAccount::person("alice", "Alice"))
        .await
        .unwrap()
        .id;
    let secret = TotpSecret::generate().unwrap();
    let code = secret.code_at(fx.clock.now_unix());
    fx.passwords()
        .set(id, PASSWORD, &secret, &code)
        .await
        .unwrap();
    fx.clock.advance_secs(30);
    (id, secret)
}

fn is_limited(result: &Result<AccountId, LoginError>) -> bool {
    matches!(result, Err(LoginError::RateLimited(_)))
}

#[tokio::test]
async fn sixth_username_failure_is_rate_limited() {
    let fx = Fixture::new().await;
    let (alice, secret) = alice(&fx).await;
    let login = fx.login();
    let passwords = login.passwords().clone();

    for attempt in 0..5 {
        let from = ip(&format!("192.0.2.{attempt}"));
        let result = login
            .password("alice", "wrong password!", "000000", from)
            .await;
        assert!(
            matches!(result, Err(LoginError::Failed)),
            "{attempt}: {result:?}"
        );
    }
    // The sixth attempt, even with the right credentials and from a fresh
    // IP, is refused without hashing.
    let before = passwords.hash_verifications();
    let code = secret.code_at(fx.clock.now_unix());
    let sixth = login
        .password("Alice", PASSWORD, &code, ip("192.0.2.99"))
        .await;
    assert!(is_limited(&sixth), "{sixth:?}");
    assert_eq!(passwords.hash_verifications(), before);
    let Err(LoginError::RateLimited(limited)) = sixth else {
        unreachable!()
    };
    assert!(limited.retry_after.whole_seconds() > 0);
    assert!(limited.retry_after.whole_seconds() <= 15 * 60);
    let _ = alice;
}

#[tokio::test]
async fn unknown_username_limited_identically() {
    let fx = Fixture::new().await;
    alice(&fx).await;
    let login = fx.login();

    let mut answers = Vec::new();
    for username in ["alice", "nobody"] {
        for attempt in 0..6 {
            let from = ip(&format!("198.51.100.{attempt}"));
            let result = login
                .password(username, "wrong password!", "000000", from)
                .await;
            answers.push(format!("{result:?}"));
        }
    }
    let (existing, missing) = answers.split_at(6);
    assert_eq!(existing, missing);
    assert!(existing[5].starts_with("Err(RateLimited"), "{existing:?}");
}

#[tokio::test]
async fn window_expiry_resets() {
    let fx = Fixture::new().await;
    let (alice, secret) = alice(&fx).await;
    let login = fx.login();
    for _ in 0..5 {
        let _ = login
            .password("alice", "wrong password!", "000000", ip("192.0.2.1"))
            .await;
    }
    let code = secret.code_at(fx.clock.now_unix());
    assert!(is_limited(
        &login
            .password("alice", PASSWORD, &code, ip("192.0.2.1"))
            .await
    ));

    fx.clock.advance_secs(15 * 60);
    let code = secret.code_at(fx.clock.now_unix());
    assert_eq!(
        login
            .password("alice", PASSWORD, &code, ip("192.0.2.1"))
            .await
            .unwrap(),
        alice
    );
}

#[tokio::test]
async fn ip_limit_spans_usernames() {
    let fx = Fixture::new().await;
    let login = fx.login();
    let attacker = ip("203.0.113.9");
    for n in 0..30 {
        let result = login
            .password(&format!("user{n}"), "wrong password!", "000000", attacker)
            .await;
        assert!(matches!(result, Err(LoginError::Failed)), "{n}: {result:?}");
    }
    let result = login
        .password("user30", "wrong password!", "000000", attacker)
        .await;
    assert!(is_limited(&result), "{result:?}");
    // Another IP is unaffected.
    let result = login
        .password("user30", "wrong password!", "000000", ip("203.0.113.10"))
        .await;
    assert!(matches!(result, Err(LoginError::Failed)), "{result:?}");
}

#[tokio::test]
async fn password_throttle_does_not_block_passkey() {
    let fx = Fixture::new().await;
    alice(&fx).await;
    let login = fx.login();
    for n in 0..5 {
        let _ = login
            .password(
                "alice",
                "wrong password!",
                "000000",
                ip(&format!("192.0.2.{n}")),
            )
            .await;
    }
    // The username is throttled for passwords, but a passkey from another
    // IP only answers to that IP's bucket.
    let attempt = login.passkey_attempt(ip("198.51.100.7")).await.unwrap();
    login.passkey_succeeded(attempt).await;

    // Passkey failures count per IP only: 30 of them throttle that IP, and
    // never the username.
    let phone = ip("198.51.100.8");
    for _ in 0..30 {
        let _failed = login.passkey_attempt(phone).await.unwrap();
    }
    assert!(matches!(
        login.passkey_attempt(phone).await,
        Err(LoginError::RateLimited(_))
    ));
}

#[tokio::test]
async fn throttled_ip_does_not_touch_username_buckets() {
    let fx = Fixture::new().await;
    let (alice, secret) = alice(&fx).await;
    let login = fx.login();
    let attacker = ip("203.0.113.9");
    for n in 0..30 {
        let _ = login
            .password(&format!("user{n}"), "wrong password!", "000000", attacker)
            .await;
    }
    // Refused attempts from the throttled IP against alice count nothing.
    for _ in 0..10 {
        let result = login
            .password("alice", "wrong password!", "000000", attacker)
            .await;
        assert!(is_limited(&result), "{result:?}");
    }
    let code = secret.code_at(fx.clock.now_unix());
    assert_eq!(
        login
            .password("alice", PASSWORD, &code, ip("192.0.2.1"))
            .await
            .unwrap(),
        alice
    );
}

#[tokio::test]
async fn expired_counters_are_swept() {
    let fx = Fixture::new().await;
    let login = fx.login();
    let throttle = stube_identity::authn::throttle::Throttle::new(fx.db().clone());
    for n in 0..3 {
        let _ = login
            .password(&format!("user{n}"), "x", "000000", ip("192.0.2.1"))
            .await;
    }
    assert_eq!(throttle.sweep(fx.clock.now()).await.unwrap(), 0);
    fx.clock.advance_secs(15 * 60);
    // Three username counters and one IP counter.
    assert_eq!(throttle.sweep(fx.clock.now()).await.unwrap(), 4);
}

#[tokio::test]
async fn recovery_failures_share_the_username_bucket() {
    let fx = Fixture::new().await;
    let (alice, _) = alice(&fx).await;
    let codes = fx.recovery_codes().regenerate(alice).await.unwrap();
    let login = fx.login();

    for n in 0..3 {
        let from = ip(&format!("192.0.2.{n}"));
        let result = login
            .password("alice", "wrong password!", "000000", from)
            .await;
        assert!(matches!(result, Err(LoginError::Failed)), "{result:?}");
    }
    for n in 3..5 {
        let from = ip(&format!("192.0.2.{n}"));
        let result = login.recovery("alice", "0000-0000-0000", from).await;
        assert!(matches!(result, Err(LoginError::Failed)), "{result:?}");
    }
    // Five failures across both methods: the valid code is not even tried.
    let result = login.recovery("alice", &codes[0], ip("192.0.2.9")).await;
    assert!(is_limited(&result), "{result:?}");
    fx.clock.advance_secs(15 * 60);
    assert_eq!(
        login
            .recovery("alice", &codes[0], ip("192.0.2.9"))
            .await
            .unwrap(),
        alice
    );
}

#[tokio::test]
async fn concurrent_attempts_cannot_exceed_the_limit() {
    let fx = Fixture::new().await;
    alice(&fx).await;
    let login = fx.login();
    let before = login.passwords().hash_verifications();

    let attempts = (0..20).map(|n| {
        let login = login.clone();
        tokio::spawn(async move {
            let from: IpAddr = format!("192.0.2.{n}").parse().unwrap();
            login
                .password("alice", "wrong password!", "000000", from)
                .await
        })
    });
    let results = futures_join(attempts).await;

    let limited = results.iter().filter(|r| is_limited(r)).count();
    assert_eq!(limited, 15, "{results:?}");
    assert_eq!(login.passwords().hash_verifications() - before, 5);
}

async fn futures_join<T: Send + 'static>(
    handles: impl Iterator<Item = tokio::task::JoinHandle<T>>,
) -> Vec<T> {
    let mut out = Vec::new();
    for handle in handles.collect::<Vec<_>>() {
        out.push(handle.await.unwrap());
    }
    out
}

#[tokio::test]
async fn forged_xff_prefix_does_not_reset_login_ip_bucket() {
    let fx = Fixture::new().await;
    let login = fx.login();
    let proxy = ip("10.0.0.1");
    let trusted: Vec<ipnet::IpNet> = vec!["10.0.0.0/8".parse().unwrap()];
    let resolve = |forged: &str| {
        let mut headers = http::HeaderMap::new();
        headers.insert(
            "x-forwarded-for",
            format!("{forged}, 198.51.100.20").parse().unwrap(),
        );
        client_ip(proxy, &headers, &trusted, ForwardedHeader::XForwardedFor)
    };

    for n in 0..30 {
        let from = resolve(&format!("203.0.113.{n}"));
        assert_eq!(from, ip("198.51.100.20"));
        let result = login
            .password(&format!("user{n}"), "wrong password!", "000000", from)
            .await;
        assert!(matches!(result, Err(LoginError::Failed)), "{n}: {result:?}");
    }
    // A fresh forged value lands in the same, now full, bucket.
    let from = resolve("192.0.2.250");
    let result = login
        .password("user31", "wrong password!", "000000", from)
        .await;
    assert!(is_limited(&result), "{result:?}");
}

#[tokio::test]
async fn rate_limited_problem_has_retry_after() {
    let fx = Fixture::new().await;
    let login = fx.login();
    for _ in 0..5 {
        let _ = login
            .password("alice", "wrong password!", "000000", ip("192.0.2.1"))
            .await;
    }
    fx.clock.advance_secs(60);
    let Err(LoginError::RateLimited(limited)) = login
        .password("alice", "wrong password!", "000000", ip("192.0.2.2"))
        .await
    else {
        panic!("not rate limited");
    };

    let problem = limited.problem();
    assert_eq!(problem.type_uri(), "urn:stube:problem:rate-limited");
    let response = axum::response::IntoResponse::into_response(problem);
    assert_eq!(response.status(), http::StatusCode::TOO_MANY_REQUESTS);
    // 15 minutes from the first failure, one minute of which has passed.
    assert_eq!(response.headers()[http::header::RETRY_AFTER], "840");
}
