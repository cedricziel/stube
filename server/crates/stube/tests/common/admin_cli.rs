//! Running `stube admin …` from the tests.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

use std::process::{Command, Output};

pub(crate) fn admin(url: &str, args: &[&str]) -> Output {
    let dir = tempfile::tempdir().unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_stube"));
    command
        .arg("admin")
        .args(args)
        .current_dir(dir.path())
        .env_clear();
    command
        .env("STUBE_DATABASE__URL", url)
        .env("STUBE_SERVER__DATA_DIR", dir.path());
    command
        .env("STUBE_SERVER__PUBLIC_URL", "https://home.example")
        .output()
        .unwrap()
}
