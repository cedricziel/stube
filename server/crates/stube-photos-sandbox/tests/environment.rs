//! What a program that runs under the real launcher finds in its environment.
#![cfg(target_os = "linux")]

use std::process::Command;

#[test]
fn the_memory_setting_is_fixed_whatever_the_caller_sets() -> Result<(), Box<dyn std::error::Error>>
{
    let work = std::env::temp_dir().join(format!("stube-environment-{}", std::process::id()));
    std::fs::create_dir(&work)?;

    let output = Command::new(env!("CARGO_BIN_EXE_stube-photos-sandbox"))
        .env("MALLOC_ARENA_MAX", "99")
        .env("STUBE_UNRELATED", "1")
        .arg(
            serde_json::json!({
                "executable": "/usr/bin/env",
                "stage": "thumbnail",
                "arguments": [],
                "input": std::env::current_exe()?,
                "output_dir": work,
                "thumbhash_image": null,
                "thumbhash_output": null,
                "memory_bytes": 256 << 20,
                "cpu_seconds": 10,
                "output_bytes": 1 << 20,
                // The environment does not depend on Landlock, which a test machine may lack.
                "allow_weak_sandbox": true,
            })
            .to_string(),
        )
        .output();
    std::fs::remove_dir(&work)?;

    let output = output?;
    let stdout = String::from_utf8(output.stdout)?;
    let mut names: Vec<&str> = stdout
        .lines()
        .map(|line| line.split_once('=').map_or(line, |(name, _)| name))
        .collect();
    names.sort_unstable();
    assert!(output.status.success());
    assert!(
        stdout.lines().any(|line| line == "MALLOC_ARENA_MAX=2"),
        "{stdout}"
    );
    assert_eq!(
        names,
        [
            "LANG",
            "MALLOC_ARENA_MAX",
            "PATH",
            "TMPDIR",
            "VIPS_BLOCK_UNTRUSTED"
        ]
    );
    Ok(())
}
