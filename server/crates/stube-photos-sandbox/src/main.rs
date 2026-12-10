use std::collections::HashMap;
use std::convert::TryInto;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use landlock::{
    ABI, Access, AccessFs, CompatLevel, Compatible, PathBeneath, PathFd, RestrictionStatus,
    Ruleset, RulesetAttr, RulesetCreatedAttr, RulesetStatus,
};
use nix::sys::prctl::set_no_new_privs;
use nix::sys::resource::{Resource, setrlimit};
use nix::unistd::close;
use seccompiler::{
    BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter,
    SeccompRule,
};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct Request {
    executable: PathBuf,
    arguments: Vec<String>,
    input: PathBuf,
    output_dir: PathBuf,
    thumbhash_image: Option<PathBuf>,
    thumbhash_output: Option<PathBuf>,
    memory_bytes: u64,
    cpu_seconds: u64,
    output_bytes: u64,
    allow_weak_sandbox: bool,
}

fn main() {
    let result = run();
    match result {
        Ok(status) => std::process::exit(status),
        Err(error) => {
            eprintln!("photos sandbox: {error}");
            std::process::exit(125);
        }
    }
}

fn run() -> Result<i32, Box<dyn std::error::Error>> {
    let encoded = env::args_os().nth(1).ok_or("missing runner request")?;
    let request: Request = serde_json::from_slice(encoded.as_encoded_bytes())?;
    validate_request(&request)?;

    // Drop any non-standard descriptors before restricting filesystem access.
    close_inherited_descriptors()?;
    setrlimit(
        Resource::RLIMIT_AS,
        request.memory_bytes,
        request.memory_bytes,
    )?;
    setrlimit(
        Resource::RLIMIT_CPU,
        request.cpu_seconds,
        request.cpu_seconds,
    )?;
    setrlimit(
        Resource::RLIMIT_FSIZE,
        request.output_bytes,
        request.output_bytes,
    )?;
    setrlimit(Resource::RLIMIT_NOFILE, 64, 64)?;
    set_no_new_privs()?;
    let landlock = apply_landlock(&request);
    if !landlock && !request.allow_weak_sandbox {
        return Err("Landlock is unavailable or not fully enforced".into());
    }
    install_seccomp()?;

    let output_dir = request.output_dir.canonicalize()?;
    let executable = request.executable.canonicalize()?;
    let path = env::var("PATH").unwrap_or_default();
    let mut command = Command::new(executable);
    command
        .args(&request.arguments)
        .env_clear()
        .env("PATH", path)
        .env("LANG", "C.UTF-8")
        .env("TMPDIR", output_dir.as_os_str())
        .env("VIPS_BLOCK_UNTRUSTED", "1")
        .current_dir(output_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let output = command.output()?;
    let status = output.status.code().unwrap_or(128);
    if output.status.success()
        && let (Some(image_path), Some(hash_path)) =
            (&request.thumbhash_image, &request.thumbhash_output)
    {
        write_thumbhash(image_path, hash_path)?;
    }
    use std::io::Write as _;
    std::io::stdout().write_all(&output.stdout)?;
    Ok(status)
}

fn write_thumbhash(image_path: &Path, hash_path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let bytes = fs::read(image_path)?;
    let image = image::load_from_memory(&bytes)?;
    let image = image.thumbnail(100, 100).to_rgba8();
    let hash = thumbhash::rgba_to_thumb_hash(
        usize::try_from(image.width())?,
        usize::try_from(image.height())?,
        image.as_raw(),
    );
    fs::write(hash_path, hash)?;
    Ok(())
}

fn validate_request(request: &Request) -> Result<(), Box<dyn std::error::Error>> {
    if request.memory_bytes == 0
        || request.cpu_seconds == 0
        || request.output_bytes == 0
        || !request.input.is_file()
        || !request.output_dir.is_dir()
        || !request.executable.is_absolute()
        || request.arguments.iter().any(|arg| arg.contains('\0'))
    {
        return Err("invalid runner request".into());
    }
    Ok(())
}

fn close_inherited_descriptors() -> Result<(), Box<dyn std::error::Error>> {
    let descriptors = fs::read_dir("/proc/self/fd")?;
    let process_fd_dir = format!("/proc/{}/fd", std::process::id());
    let mut numbers = Vec::new();
    for descriptor in descriptors {
        let descriptor = descriptor?;
        if let Some(number) = descriptor
            .file_name()
            .to_str()
            .and_then(|s| s.parse::<i32>().ok())
            && number > 2
        {
            let target = fs::read_link(format!("/proc/self/fd/{number}")).ok();
            if target.as_deref() != Some(Path::new(&process_fd_dir)) {
                numbers.push(number);
            }
        }
    }
    drop(descriptors);
    for descriptor in numbers {
        if let Err(error) = close(descriptor)
            && error != nix::errno::Errno::EBADF
        {
            return Err(error.into());
        }
    }
    Ok(())
}

fn apply_landlock(request: &Request) -> bool {
    let abi = ABI::V1;
    let result = (|| -> Result<RestrictionStatus, Box<dyn std::error::Error>> {
        let handled = AccessFs::from_all(abi);
        let read_execute = AccessFs::from_read(abi) | AccessFs::Execute;
        let ruleset = Ruleset::default()
            .set_compatibility(CompatLevel::HardRequirement)
            .handle_access(handled)?
            .create()?
            .add_rule(PathBeneath::new(PathFd::new("/usr")?, read_execute))?
            .add_rule(PathBeneath::new(PathFd::new("/lib")?, read_execute))?
            .add_rules(optional_read_rules(
                &[
                    "/lib64",
                    "/usr/local",
                    "/etc/ld.so.cache",
                    "/etc/fonts",
                    "/dev/null",
                    "/dev/urandom",
                ],
                read_execute,
            ))?
            .add_rule(PathBeneath::new(
                PathFd::new(&request.input)?,
                AccessFs::from_read(abi),
            ))?
            .add_rule(PathBeneath::new(
                PathFd::new(&request.output_dir)?,
                AccessFs::from_all(abi),
            ))?;
        let executable = request.executable.canonicalize()?;
        if let Some(toolchain) = toolchain_root(&executable) {
            if toolchain != Path::new("/usr/local") {
                ruleset.add_rule(PathBeneath::new(PathFd::new(toolchain)?, read_execute))?;
            }
        }
        let status = ruleset.restrict_self()?;
        Ok(status)
    })();
    matches!(result, Ok(status) if status.ruleset == RulesetStatus::FullyEnforced)
}

fn optional_read_rules<'a>(
    paths: &'a [&'a str],
    directory_access: AccessFs,
) -> impl Iterator<Item = Result<PathBeneath<PathFd>, landlock::PathFdError>> + 'a {
    paths.iter().filter_map(move |path| {
        Path::new(path).exists().then(|| {
            let access = if Path::new(path).is_dir() {
                directory_access
            } else {
                AccessFs::from_read(ABI::V1)
            };
            PathFd::new(path).map(|fd| PathBeneath::new(fd, access))
        })
    })
}

fn toolchain_root(executable: &Path) -> Option<PathBuf> {
    let bin = executable.parent()?;
    if bin.file_name() == Some(OsStr::new("bin")) {
        bin.parent().map(Path::to_path_buf)
    } else {
        Some(bin.to_path_buf())
    }
}

fn install_seccomp() -> Result<(), Box<dyn std::error::Error>> {
    let mut syscalls = HashMap::new();
    let socket_rule = SeccompRule::new(vec![SeccompCondition::new(
        0,
        SeccompCmpArgLen::Dword,
        SeccompCmpOp::Ne,
        u64::try_from(nix::libc::AF_UNIX)?,
    )?])?;
    syscalls.insert(nix::libc::SYS_socket, vec![socket_rule]);
    for syscall in [
        nix::libc::SYS_ptrace,
        nix::libc::SYS_process_vm_readv,
        nix::libc::SYS_process_vm_writev,
    ] {
        syscalls.insert(syscall, Vec::new());
    }
    let filter: BpfProgram = SeccompFilter::new(
        syscalls,
        SeccompAction::Errno(u32::try_from(nix::libc::EPERM)?),
        SeccompAction::Allow,
        env::consts::ARCH.try_into()?,
    )?
    .try_into()?;
    seccompiler::apply_filter(&filter)?;
    Ok(())
}
