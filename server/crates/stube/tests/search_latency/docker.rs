//! The harness-owned PostgreSQL containers of the gate (task 2.7, proof steps 1 and 4 and
//! the timing path of step 6): their `docker run` arguments, nonces and the canonical form
//! in which the two builds' arguments are compared.

use uuid::Uuid;

/// The proof container's name prefix; the run's nonce follows.
pub(crate) const PROOF_PREFIX: &str = "stube-latency-proof-";
/// The timing container's name prefix; the run's nonce follows.
pub(crate) const TIMING_PREFIX: &str = "stube-latency-timing-";
/// Marks proof containers, for a person looking for one a crashed run left behind.
pub(crate) const PROOF_LABEL: &str = "stube.latency-proof=1";
/// Marks timing containers.
pub(crate) const TIMING_LABEL: &str = "stube.latency-timing=1";
/// Longest logged parameter; each parameter is cut on its own, so this exceeds every marker.
const PARAMETER_BOUND: usize = 4096;

/// The image `stube-db`'s test support starts, read from its source so the harness never
/// drifts from it; the tag is recorded with every run.
const DB_TESTING: &str = include_str!("../../../stube-db/src/testing.rs");

/// Which container: instrumented for plans, or plain for timing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// `auto_explain` preloaded, carrying the run's marker setting; never timed.
    Proof,
    /// No `-c` flags at all; the only database the timing blocks run against.
    Timing,
}

/// The `pgvector/pgvector:<tag>` literal in `testing_rs`.
pub(crate) fn image_tag(testing_rs: &str) -> Option<String> {
    let start = testing_rs.find("pgvector/pgvector:")?;
    let rest = &testing_rs[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_owned())
}

/// The image `stube-db` uses today.
pub(crate) fn current_image() -> Option<String> {
    image_tag(DB_TESTING)
}

/// A fresh random nonce: 32 lowercase hex digits.
pub(crate) fn new_nonce() -> String {
    Uuid::now_v7().simple().to_string()
}

/// The arguments of `docker run` for one run's container; the published host port is left
/// to Docker.
pub(crate) fn run_args(kind: Kind, nonce: &str, image: &str) -> Vec<String> {
    let (prefix, label) = match kind {
        Kind::Proof => (PROOF_PREFIX, PROOF_LABEL),
        Kind::Timing => (TIMING_PREFIX, TIMING_LABEL),
    };
    let mut args: Vec<String> = [
        "run",
        "--detach",
        "--rm",
        "--name",
        &format!("{prefix}{nonce}"),
        "--label",
        label,
        "--publish",
        "127.0.0.1::5432",
        "--env",
        "POSTGRES_PASSWORD=postgres",
        image,
    ]
    .map(str::to_owned)
    .to_vec();
    if kind == Kind::Proof {
        for setting in [
            format!("stube.latency_proof={nonce}"),
            "session_preload_libraries=auto_explain".to_owned(),
            "auto_explain.log_min_duration=0".to_owned(),
            "auto_explain.log_analyze=on".to_owned(),
            "auto_explain.log_buffers=on".to_owned(),
            "auto_explain.log_nested_statements=on".to_owned(),
            "auto_explain.log_format=json".to_owned(),
            format!("auto_explain.log_parameter_max_length={PARAMETER_BOUND}"),
        ] {
            args.push("-c".to_owned());
            args.push(setting);
        }
    }
    args
}

/// `args` with only the values derived from `nonce` replaced by `<NONCE>`, so the arguments
/// of two runs compare equal exactly when every other setting matches.
pub(crate) fn canonical(args: &[String], nonce: &str) -> Vec<String> {
    args.iter()
        .map(|arg| arg.replace(nonce, "<NONCE>"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const IMAGE: &str = "pgvector/pgvector:test";

    #[test]
    fn the_image_is_read_from_stube_dbs_test_support() {
        let image = current_image().unwrap();

        assert!(image.starts_with("pgvector/pgvector:"), "{image}");
        assert!(image.contains("pg19"), "{image}");
        assert_eq!(
            image_tag(r#"let id = docker(&["run", "pgvector/pgvector:1-pg9", ]);"#),
            Some("pgvector/pgvector:1-pg9".to_owned())
        );
        assert_eq!(image_tag("no image here"), None);
    }

    #[test]
    fn a_proof_container_is_named_labelled_marked_and_preloads_auto_explain() {
        let args = run_args(Kind::Proof, "abc123", IMAGE);

        let text = args.join(" ");
        assert!(text.contains("--name stube-latency-proof-abc123"));
        assert!(text.contains("--label stube.latency-proof=1"));
        assert!(text.contains("--publish 127.0.0.1::5432"));
        assert!(text.contains("--detach --rm"));
        let after: Vec<&str> = args
            .iter()
            .skip_while(|arg| *arg != IMAGE)
            .skip(1)
            .map(String::as_str)
            .collect();
        assert!(after.contains(&"stube.latency_proof=abc123"));
        assert!(after.contains(&"session_preload_libraries=auto_explain"));
        assert!(after.contains(&"auto_explain.log_min_duration=0"));
        assert!(after.contains(&"auto_explain.log_analyze=on"));
        assert!(after.contains(&"auto_explain.log_buffers=on"));
        assert!(after.contains(&"auto_explain.log_parameter_max_length=4096"));
    }

    #[test]
    fn a_timing_container_is_plain() {
        let args = run_args(Kind::Timing, "abc123", IMAGE);

        assert_eq!(args.last().map(String::as_str), Some(IMAGE), "no -c flags");
        assert!(
            !args
                .iter()
                .any(|arg| arg == "-c" || arg.contains("auto_explain"))
        );
        assert!(args.contains(&"stube-latency-timing-abc123".to_owned()));
        assert!(args.contains(&"stube.latency-timing=1".to_owned()));
    }

    #[test]
    fn arguments_compare_equal_after_canonicalizing_only_the_nonce() {
        let (a, b) = (new_nonce(), new_nonce());

        let first = canonical(&run_args(Kind::Proof, &a, IMAGE), &a);
        let second = canonical(&run_args(Kind::Proof, &b, IMAGE), &b);

        assert_eq!(first, second);
        assert!(first.contains(&"stube.latency_proof=<NONCE>".to_owned()));
        assert_ne!(
            canonical(&run_args(Kind::Proof, &a, IMAGE), &a),
            canonical(&run_args(Kind::Proof, &a, "pgvector/pgvector:other"), &a),
            "a different image is not canonicalized away"
        );
        assert_ne!(first, canonical(&run_args(Kind::Timing, &a, IMAGE), &a));
    }

    #[test]
    fn nonces_are_fresh_hex() {
        let (a, b) = (new_nonce(), new_nonce());

        assert_ne!(a, b);
        assert_eq!(a.len(), 32);
        assert!(a.bytes().all(|byte| byte.is_ascii_hexdigit()));
    }
}
