//! What a program that runs under the real launcher may not ask of the kernel.
#![cfg(target_os = "linux")]

use std::process::Command;

use nix::libc;

const REFUSED: [libc::c_long; 3] = [
    libc::SYS_io_uring_setup,
    libc::SYS_io_uring_enter,
    libc::SYS_io_uring_register,
];

/// Makes each call it is given with arguments that no kernel accepts, and prints the error
/// number, or 0 when the call worked.
const PROBE: &str = r#"for (@ARGV) { $! = 0; my $r = syscall($_ + 0, -1, 0, 0, 0, 0, 0); print(($r < 0 ? $! + 0 : 0), "\n") }"#;

type Outcome<T> = Result<T, Box<dyn std::error::Error>>;

fn errors(command: &mut Command) -> Outcome<Vec<i32>> {
    let output = command.output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?
        .lines()
        .map(str::parse)
        .collect::<Result<_, _>>()?)
}

#[test]
fn calls_that_no_decoder_needs_are_refused() -> Outcome<()> {
    let input = std::env::current_exe()?;
    let work = std::env::temp_dir().join(format!("stube-refused-calls-{}", std::process::id()));
    std::fs::create_dir(&work)?;
    // The last call is a harmless one, to see that the probe can make calls at all.
    let mut arguments = vec!["-e".to_owned(), PROBE.to_owned()];
    arguments.extend(REFUSED.map(|call| call.to_string()));
    arguments.push(libc::SYS_getpid.to_string());

    let outside = errors(Command::new("/usr/bin/perl").args(&arguments));
    let inside = errors(
        Command::new(env!("CARGO_BIN_EXE_stube-photos-sandbox")).arg(
            serde_json::json!({
                "executable": "/usr/bin/perl",
                "stage": "thumbnail",
                "arguments": arguments,
                "input": input,
                "output_dir": work,
                "thumbhash_image": null,
                "thumbhash_output": null,
                "memory_bytes": 256 << 20,
                "cpu_seconds": 10,
                "output_bytes": 1 << 20,
                // The refusal does not depend on Landlock, which a test machine may lack.
                "allow_weak_sandbox": true,
            })
            .to_string(),
        ),
    );
    std::fs::remove_dir(&work)?;

    assert_eq!(inside?, [libc::EPERM, libc::EPERM, libc::EPERM, 0]);
    // Some containers refuse the calls themselves, which would hide a launcher that does not.
    let outside = outside?;
    if std::env::var_os("GITHUB_ACTIONS").is_some() {
        assert!(!outside.contains(&libc::EPERM), "{outside:?}");
    }
    Ok(())
}
