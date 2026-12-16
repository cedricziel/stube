//! What the timing child proves before it creates any fixture or record (task 2.7, step 6).
//!
//! [`verify_timing_run`] is the one function the child and the outer test call. It returns a
//! [`Verified`] token that only this module can make, and the measuring code takes that token,
//! so nothing is seeded on a run that failed a check. No error carries the database URL or any
//! other secret.

use crate::child::Run;
use crate::record::Input;
use crate::seed::SEED;
use serde::{Deserialize, Serialize};
use stube_sdk::db::sqlx;

/// The prefix of the per-run database the timing container is created with.
pub(crate) const DATABASE_PREFIX: &str = "stube_latency_timing_";
/// libpq's environment overrides of the connection, refused so the URL alone decides.
pub(crate) const CONNECTION_ENVIRONMENT: [&str; 4] =
    ["PGHOST", "PGHOSTADDR", "PGOPTIONS", "PGSERVICE"];

/// Proof that [`verify_timing_run`] passed; it cannot be made anywhere else.
#[derive(Debug)]
pub(crate) struct Verified {
    _private: (),
}

/// Where the child connects: the non-secret parts of the database URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Connection {
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) database: String,
}

/// Parses a `postgres://` URL for the one shape the gate accepts: no query string (so no
/// `host=`, `hostaddr=`, `options=` or `sslmode=` override), one loopback host (`127.0.0.1`,
/// `[::1]` or `localhost`) and a plain database name. The effective host is judged after
/// parsing, so `postgres://127.0.0.1@evil.example/db` is the host `evil.example`.
pub(crate) fn parse_connection(url: &str) -> Result<Connection, String> {
    let rest = url
        .strip_prefix("postgres://")
        .or_else(|| url.strip_prefix("postgresql://"))
        .ok_or("the database URL is not a postgres URL")?;
    if rest.contains('?') || rest.contains('#') {
        return Err("the database URL carries query parameters, which are refused".to_owned());
    }
    let (authority, database) = rest
        .split_once('/')
        .ok_or("the database URL names no database")?;
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    if host_port.contains(',') || host_port.contains('%') {
        return Err("the database URL names several or encoded hosts".to_owned());
    }
    let (host, port) = match host_port.strip_prefix('[') {
        Some(bracketed) => {
            let (host, after) = bracketed
                .split_once(']')
                .ok_or("the database host is malformed")?;
            (host, after.strip_prefix(':'))
        }
        None => match host_port.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (host_port, None),
        },
    };
    if !matches!(host, "127.0.0.1" | "::1" | "localhost") {
        return Err("the database host is not a loopback address".to_owned());
    }
    let port = match port {
        Some(port) => port
            .parse::<u16>()
            .map_err(|_| "the database port is not a number".to_owned())?,
        None => 5432,
    };
    if database.is_empty() || database.contains(['/', '%']) {
        return Err("the database name is empty or malformed".to_owned());
    }
    Ok(Connection {
        host: host.to_owned(),
        port,
        database: database.to_owned(),
    })
}

/// A 40-digit lowercase hex hash that is not all zeros.
fn check_hash(name: &str, value: &str) -> Result<(), String> {
    let hex = value.len() == 40
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
    if !hex {
        return Err(format!("{name} is not a 40-digit lowercase hex hash"));
    }
    if value.bytes().all(|byte| byte == b'0') {
        return Err(format!("{name} is all zeros"));
    }
    Ok(())
}

fn bound<'a>(run: &'a Run, key: &str) -> Result<&'a str, String> {
    match run.inputs.get(key) {
        Some(Input::Value(value)) => Ok(value),
        _ => Err(format!("input {key} is not recorded")),
    }
}

/// The checks that need no server: identity, seed, profile and connection.
fn check_run(run: &Run, debug_assertions: bool) -> Result<(), String> {
    check_hash("revision", &run.revision)?;
    check_hash("tree", &run.tree)?;
    check_hash("support_hash", bound(run, "support_hash")?)?;
    check_hash("harness_blob", bound(run, "harness_blob")?)?;
    let digest = bound(run, "image_digest")?;
    let strong = digest.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    });
    if !strong {
        return Err("image_digest is not sha256: followed by 64 lowercase hex digits".to_owned());
    }
    if bound(run, "seed")? != SEED.to_string() {
        return Err(format!(
            "the recorded seed is not the harness's seed {SEED}"
        ));
    }
    if bound(run, "profile")? != "release" {
        return Err(
            "the gate measures the release profile; the recorded profile is not it".to_owned(),
        );
    }
    if debug_assertions {
        return Err(
            "the recorded profile is release but this binary has debug assertions".to_owned(),
        );
    }
    if !bound(run, "cargo_command")?
        .split_whitespace()
        .any(|word| word == "--release")
    {
        return Err("the recorded cargo command does not build with --release".to_owned());
    }
    Ok(())
}

/// What the timing server reports about itself, as the child observed it and as its record
/// carries it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ServerFacts {
    /// Whether `pg_database` lists this run's database `stube_latency_timing_<nonce>`.
    pub(crate) nonce_database_listed: bool,
    pub(crate) shared_preload_libraries: String,
    pub(crate) session_preload_libraries: String,
    /// `auto_explain.log_min_duration` if the module is loaded, else `None`.
    pub(crate) auto_explain_setting: Option<String>,
    /// `stube.latency_proof` if the server was started for a proof run, else `None`: SQL
    /// NULL and nothing else, so even an empty string is a value.
    pub(crate) proof_setting: Option<String>,
}

pub(crate) fn check_server(facts: &ServerFacts) -> Result<(), String> {
    if !facts.nonce_database_listed {
        return Err("pg_database does not list this run's nonce database".to_owned());
    }
    if facts.shared_preload_libraries.contains("auto_explain") {
        return Err("shared_preload_libraries loads auto_explain on the timing server".to_owned());
    }
    if facts.session_preload_libraries.contains("auto_explain") {
        return Err("session_preload_libraries loads auto_explain on the timing server".to_owned());
    }
    if facts.auto_explain_setting.is_some() {
        return Err("auto_explain is loaded on the timing server".to_owned());
    }
    if facts.proof_setting.is_some() {
        return Err("the timing server is a proof server (stube.latency_proof is set)".to_owned());
    }
    Ok(())
}

/// Every check the timing child makes before it creates a fixture or a record; `Verified` is
/// the only way to start measuring. `debug_assertions` is `cfg!(debug_assertions)` of the
/// running binary.
pub(crate) fn verify_timing_run(
    run: &Run,
    facts: &ServerFacts,
    debug_assertions: bool,
) -> Result<Verified, String> {
    check_run(run, debug_assertions)?;
    check_server(facts)?;
    Ok(Verified { _private: () })
}

/// The same run-only checks, for [`crate::child::configure_with`], which has no server yet.
pub(crate) fn verify_run_only(run: &Run, debug_assertions: bool) -> Result<(), String> {
    check_run(run, debug_assertions)
}

/// Reads the facts from the server the (admin) URL names, for the database
/// `stube_latency_timing_<nonce>`. Read-only catalog reads; errors never include the URL.
pub(crate) async fn read_server_facts(url: &str, nonce: &str) -> Result<ServerFacts, String> {
    use sqlx::Connection as _;
    let mut connection = sqlx::postgres::PgConnection::connect(url)
        .await
        .map_err(|_| "cannot connect to the timing server".to_owned())?;
    let (listed, shared, session, auto_explain, proof): (
        bool,
        String,
        String,
        Option<String>,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = $1), \
                current_setting('shared_preload_libraries'), \
                current_setting('session_preload_libraries'), \
                current_setting('auto_explain.log_min_duration', true), \
                current_setting('stube.latency_proof', true)",
    )
    .bind(format!("{DATABASE_PREFIX}{nonce}"))
    .fetch_one(&mut connection)
    .await
    .map_err(|_| "cannot read the timing server's settings".to_owned())?;
    Ok(ServerFacts {
        nonce_database_listed: listed,
        shared_preload_libraries: shared,
        session_preload_libraries: session,
        auto_explain_setting: auto_explain,
        proof_setting: proof,
    })
}
