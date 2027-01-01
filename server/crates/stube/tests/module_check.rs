//! `stube module check`, as an author runs it without a server.
#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use std::path::Path;
use std::process::{Command, Output};

use tempfile::TempDir;

const COMPONENT: &[u8] = include_bytes!("../../stube-wasm/tests/components/contract-1.63.wasm");

fn check(folder: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_stube"))
        .args(["module", "check"])
        .arg(folder)
        .env_clear()
        .output()
        .unwrap()
}

fn package(id: &str, component: &[u8]) -> TempDir {
    versioned(id, "1.2.0", component)
}

fn versioned(id: &str, version: &str, component: &[u8]) -> TempDir {
    let folder = TempDir::new().unwrap();
    let manifest =
        format!("id = \"{id}\"\nname = \"Shelf\"\nversion = \"{version}\"\ncontract = \"^1.63\"\n");
    std::fs::write(folder.path().join("module.toml"), manifest).unwrap();
    std::fs::write(folder.path().join("module.wasm"), component).unwrap();
    folder
}

#[test]
fn fitting_module_is_described_without_a_server() {
    let done = check(package("shelf", COMPONENT).path());
    let (out, err) = (
        String::from_utf8(done.stdout).unwrap(),
        String::from_utf8(done.stderr).unwrap(),
    );
    assert!(done.status.success(), "{err}");
    assert!(out.starts_with("Shelf 1.2.0 (shelf) can run.\n"), "{out}");
    assert!(out.contains("\n- "), "{out}");
}

#[test]
fn module_that_a_server_refuses_ends_with_the_reason() {
    let empty = TempDir::new().unwrap();
    let large = package("shelf", &vec![0; 16 * 1024 * 1024 + 1]);
    for (folder, reason) in [
        (empty, "module.toml cannot be read"),
        (large, "module.wasm is larger than"),
        (package("files", COMPONENT), "Stube itself has a module"),
        (package("Shelf!", COMPONENT), "its id in module.toml"),
        (
            versioned("shelf", "1.0", COMPONENT),
            "its version in module",
        ),
        (package("shelf", b"text"), "A server cannot run this module"),
    ] {
        let done = check(folder.path());
        let err = String::from_utf8(done.stderr).unwrap();
        assert_eq!(done.status.code(), Some(1), "{err}");
        assert!(err.contains(reason), "{err}");
        assert_eq!(done.stdout, b"");
    }
}
