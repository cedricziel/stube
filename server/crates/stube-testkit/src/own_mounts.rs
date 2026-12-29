//! Tests that mount something, in a namespace of their own.

use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;

/// Set for the test inside the namespace.
const INSIDE: &str = "STUBE_TEST_INSIDE_OWN_MOUNTS";
/// Set where a system that refuses the namespace must fail the test, as in CI.
const REQUIRED: &str = "STUBE_TEST_REQUIRE_OWN_MOUNTS";

fn unshare(program: &OsStr) -> Command {
    let mut command = Command::new("unshare");
    command.args(["-Urm", "--"]).arg(program);
    command
}

/// Runs the calling test, whose full name is `test`, again where it may mount without
/// touching the computer: `true` inside, where the test goes on, and `false` outside,
/// where it is done.
///
/// # Panics
///
/// When the test fails inside, or the system refuses the namespace where it is required.
#[must_use]
#[expect(clippy::panic, reason = "tests fail by panicking")]
#[expect(
    clippy::print_stderr,
    reason = "whoever runs the test sees why it was skipped"
)]
pub fn in_own_mounts(test: &str) -> bool {
    if std::env::var_os(INSIDE).is_some() {
        return true;
    }
    if !unshare(OsStr::new("true"))
        .output()
        .is_ok_and(|output| output.status.success())
    {
        assert!(
            std::env::var_os(REQUIRED).is_none(),
            "this system lets no test mount anything"
        );
        eprintln!("skipped `{test}`: this system lets no test mount anything");
        return false;
    }
    let output = std::env::current_exe().and_then(|program| {
        unshare(program.as_os_str())
            .args(["--exact", test])
            .env(INSIDE, "1")
            .output()
    });
    let output = output.unwrap_or_else(|error| panic!("cannot run `{test}` again: {error}"));
    let said = String::from_utf8_lossy(&output.stdout);
    // A wrong name runs no test and succeeds.
    assert!(
        output.status.success() && said.contains("test result: ok. 1 passed"),
        "{said}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    false
}

/// Shows the folder `from` at the folder `to` as well.
///
/// # Panics
///
/// When it cannot be mounted.
pub fn bind(from: &Path, to: &Path) {
    let status = Command::new("mount")
        .arg("--bind")
        .args([from, to])
        .status();
    assert!(
        status.is_ok_and(|status| status.success()),
        "cannot show {} at {}",
        from.display(),
        to.display()
    );
}
