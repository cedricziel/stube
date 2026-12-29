//! Sandboxed image and video decoder process for the Photos module.

#[cfg(target_os = "linux")]
use std::collections::{BTreeMap, VecDeque};
#[cfg(target_os = "linux")]
use std::convert::TryInto;
use std::env;
use std::fs;
#[cfg(target_os = "linux")]
use std::io::Read;
use std::io::{self, Write as _};
#[cfg(target_os = "linux")]
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
#[cfg(target_os = "linux")]
use std::process::{Command, Stdio};

#[cfg(target_os = "linux")]
mod deskew;

// Landlock, seccomp and the linux syscall bindings exist only on Linux.
#[cfg(target_os = "linux")]
use landlock::{
    ABI, Access, AccessFs, BitFlags, CompatLevel, Compatible, PathBeneath, PathFd,
    RestrictionStatus, Ruleset, RulesetAttr, RulesetCreatedAttr, RulesetStatus,
};
#[cfg(target_os = "linux")]
use nix::fcntl::{OFlag, open, openat};
#[cfg(target_os = "linux")]
use nix::sys::prctl::set_no_new_privs;
#[cfg(target_os = "linux")]
use nix::sys::resource::{Resource, setrlimit};
#[cfg(target_os = "linux")]
use nix::sys::stat::{Mode, SFlag, fstat};
#[cfg(target_os = "linux")]
use nix::unistd::close;
#[cfg(target_os = "linux")]
use seccompiler::{
    BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter,
    SeccompRule,
};
#[cfg(target_os = "linux")]
use serde::Deserialize;

#[cfg(target_os = "linux")]
#[derive(Debug, Deserialize)]
struct Request {
    executable: PathBuf,
    stage: String,
    arguments: Vec<String>,
    input: PathBuf,
    output_dir: PathBuf,
    thumbhash_image: Option<String>,
    thumbhash_output: Option<String>,
    memory_bytes: u64,
    cpu_seconds: u64,
    output_bytes: u64,
    allow_weak_sandbox: bool,
}

fn main() {
    checkpoint("helper-main");
    let result = run();
    match result {
        Ok(status) => std::process::exit(status),
        Err(error) => {
            let mut stderr = io::stderr().lock();
            let _ = writeln!(stderr, "photos sandbox: {error}");
            let _ = stderr.flush();
            std::process::exit(125);
        }
    }
}

fn run() -> Result<i32, Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let encoded = args.next().ok_or("missing runner request")?;
    if encoded == "--check-decoder" {
        let path = args.next().ok_or("missing decoder path")?;
        if let Some(loader) = elf_interpreter(Path::new(&path))? {
            fs::metadata(loader)?;
        }
        return Ok(0);
    }
    // Off-Linux there is no Landlock or seccomp: refuse before touching a runner request,
    // rather than run an unconfined decoder.
    #[cfg(not(target_os = "linux"))]
    return Err("sandbox confinement is unavailable on this platform".into());

    #[cfg(target_os = "linux")]
    {
        checkpoint("request-argument-read");
        let request: Request = serde_json::from_slice(encoded.as_encoded_bytes())?;
        checkpoint("request-deserialized");
        validate_request(&request)?;
        checkpoint("request-validated");

        // Drop any non-standard descriptors before restricting filesystem access.
        close_inherited_descriptors()?;
        checkpoint("inherited-descriptors-closed");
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
        checkpoint("resource-limits-set");
        set_no_new_privs()?;
        checkpoint("no-new-privileges-set");
        checkpoint("landlock-start");
        let landlock = apply_landlock(&request);
        checkpoint("landlock-returned");
        if !landlock && !request.allow_weak_sandbox {
            return Err("Landlock is unavailable or not fully enforced".into());
        }
        install_seccomp()?;
        checkpoint("seccomp-installed");

        run_decoder(&request)
    }
}

// The confinement helpers below exist only on Linux. Off-Linux `run` refuses before reaching them.
#[cfg(target_os = "linux")]
const SCRATCH_PRESSURE_EXIT: i32 = 123;
#[cfg(target_os = "linux")]
const OUTPUT_LIMIT_EXIT: i32 = 124;

#[cfg(target_os = "linux")]
fn run_decoder(request: &Request) -> Result<i32, Box<dyn std::error::Error>> {
    let output_dir = request.output_dir.canonicalize()?;
    let output_directory = open(
        &output_dir,
        OFlag::O_RDONLY | OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
        Mode::empty(),
    )?;
    let executable = request.executable.canonicalize()?;
    checkpoint("child-paths-canonicalized");
    let path = env::var("PATH").unwrap_or_default();
    let _ = nix::sys::stat::umask(Mode::from_bits_truncate(0o077));
    let mut command = Command::new(executable);
    command
        .args(&request.arguments)
        .env_clear()
        .env("PATH", path)
        .env("LANG", "C.UTF-8")
        .env("TMPDIR", output_dir.as_os_str())
        .env("VIPS_BLOCK_UNTRUSTED", "1")
        // Each thread's malloc arena reserves 64 MB of the address space that is limited, used
        // or not. A HEIC picture is decoded on many threads and ran out of it.
        .env("MALLOC_ARENA_MAX", "2")
        .envs(stage_environment(&request.stage).iter().copied())
        .current_dir(output_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    checkpoint("child-spawn-start");
    let mut child = command.spawn()?;
    let stdout = child.stdout.take().ok_or("decoder stdout unavailable")?;
    let stderr = child.stderr.take().ok_or("decoder stderr unavailable")?;
    let output_limit = usize::try_from(request.output_bytes)?;
    let stdout_reader = std::thread::spawn(move || read_bounded(stdout, output_limit));
    let stderr_reader = std::thread::spawn(move || read_bounded_tail(stderr, 16 * 1024));
    let status = child.wait()?;
    let (stdout, stdout_truncated) = stdout_reader
        .join()
        .map_err(|_| "decoder stdout reader failed")??;
    let (stderr, stderr_truncated, storage_full) = stderr_reader
        .join()
        .map_err(|_| "decoder stderr reader failed")??;
    checkpoint("child-exited");
    if stdout_truncated {
        return Ok(OUTPUT_LIMIT_EXIT);
    }
    let exit_code = status.code().unwrap_or(128);
    if !status.success() {
        use std::os::unix::process::ExitStatusExt as _;
        let termination = if let Some(code) = status.code() {
            format!("exit:{code}")
        } else {
            format!("signal:{}", status.signal().unwrap_or_default())
        };
        let mut diagnostic = io::stderr().lock();
        let _ = writeln!(
            diagnostic,
            "photos sandbox decoder failure: stage={} termination={} args={} detail={}",
            request.stage,
            termination,
            sanitize_arguments(&request.arguments),
            sanitize_stderr(&stderr, stderr_truncated, request),
        );
        let _ = diagnostic.flush();
        if storage_full {
            return Ok(SCRATCH_PRESSURE_EXIT);
        }
    }
    if status.success() && request.stage == "page-image" {
        // A status of 125 would read as "no sandbox": a failure here is one of this page.
        if let Err(error) = straighten_page(&output_directory, request.output_bytes) {
            return Ok(if scratch_exhausted(error.as_ref()) {
                SCRATCH_PRESSURE_EXIT
            } else {
                1
            });
        }
    }
    if status.success()
        && let (Some(image_path), Some(hash_path)) =
            (&request.thumbhash_image, &request.thumbhash_output)
    {
        match write_thumbhash(
            &output_directory,
            image_path,
            hash_path,
            request.output_bytes,
        ) {
            Err(error) if scratch_exhausted(error.as_ref()) => return Ok(SCRATCH_PRESSURE_EXIT),
            result => result?,
        }
    }
    io::stdout().write_all(&stdout)?;
    // Decoder exits must not impersonate a helper status.
    Ok(
        if matches!(exit_code, OUTPUT_LIMIT_EXIT | SCRATCH_PRESSURE_EXIT) {
            1
        } else {
            exit_code
        },
    )
}

/// Turns the page `pdftoppm` rendered upright when its lines are crooked, still confined to
/// the output directory. A bitmap it cannot read is left for the reader to refuse.
#[cfg(target_os = "linux")]
fn straighten_page(
    output_dir: &OwnedFd,
    output_limit: u64,
) -> Result<(), Box<dyn std::error::Error>> {
    const PAGE_BITMAP: &str = "page.pgm";
    let bytes = open_regular_at(output_dir, PAGE_BITMAP, output_limit)?;
    let Ok(Some(straight)) = deskew::straighten(&bytes) else {
        return Ok(());
    };
    if u64::try_from(straight.len())? > output_limit {
        return Ok(());
    }
    let file = openat(
        output_dir,
        PAGE_BITMAP,
        OFlag::O_WRONLY | OFlag::O_TRUNC | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
        Mode::empty(),
    )?;
    fs::File::from(file).write_all(&straight)?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn scratch_exhausted(error: &(dyn std::error::Error + 'static)) -> bool {
    let errno = error
        .downcast_ref::<io::Error>()
        .and_then(io::Error::raw_os_error)
        .or_else(|| {
            error
                .downcast_ref::<nix::errno::Errno>()
                .map(|errno| *errno as i32)
        });
    matches!(errno, Some(nix::libc::ENOSPC | nix::libc::EDQUOT))
}

fn checkpoint(stage: &'static str) {
    #[cfg(debug_assertions)]
    {
        let mut stderr = io::stderr().lock();
        let _ = writeln!(stderr, "photos sandbox checkpoint: {stage}");
        let _ = stderr.flush();
    }
    #[cfg(not(debug_assertions))]
    let _ = stage;
}

#[cfg(target_os = "linux")]
fn sanitize_stderr(stderr: &[u8], truncated: bool, request: &Request) -> String {
    let text = String::from_utf8_lossy(stderr);
    let input = request.input.to_string_lossy();
    let output_dir = request.output_dir.to_string_lossy();
    let executable = request.executable.to_string_lossy();
    let text = text
        .replace(input.as_ref(), "[input]")
        .replace(output_dir.as_ref(), "[output]")
        .replace(executable.as_ref(), "[program]");
    let sanitized = text
        .split_whitespace()
        .map(|part| if part.contains('/') { "[path]" } else { part })
        .collect::<Vec<_>>()
        .join(" ");
    let mut sanitized = sanitized
        .chars()
        .rev()
        .take(400)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<String>();
    if truncated {
        sanitized.push_str(" [truncated]");
    }
    sanitized
}

#[cfg(target_os = "linux")]
fn read_bounded(mut reader: impl Read, limit: usize) -> io::Result<(Vec<u8>, bool)> {
    let mut output = Vec::with_capacity(limit.min(8192));
    let mut buffer = [0; 8192];
    let mut truncated = false;
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        let retained = read.min(limit.saturating_sub(output.len()));
        output.extend_from_slice(&buffer[..retained]);
        truncated |= retained < read;
    }
    Ok((output, truncated))
}

#[cfg(target_os = "linux")]
fn read_bounded_tail(mut reader: impl Read, limit: usize) -> io::Result<(Vec<u8>, bool, bool)> {
    let mut output = VecDeque::with_capacity(limit);
    let mut buffer = [0; 8192];
    let mut truncated = false;
    let markers: &[&[u8]] = &[
        b"ENOSPC",
        b"EDQUOT",
        b"No space left on device",
        b"Disk quota exceeded",
    ];
    let overlap = markers.iter().map(|marker| marker.len()).max().unwrap_or(1) - 1;
    let mut scan = Vec::with_capacity(buffer.len() + overlap);
    let mut storage_full = false;
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        if !storage_full {
            scan.extend_from_slice(&buffer[..read]);
            storage_full = markers
                .iter()
                .any(|marker| scan.windows(marker.len()).any(|part| part == *marker));
            scan.drain(..scan.len().saturating_sub(overlap));
        }
        truncated |= read > limit.saturating_sub(output.len());
        for byte in &buffer[..read] {
            if output.len() == limit {
                output.pop_front();
            }
            output.push_back(*byte);
        }
    }
    Ok((output.into_iter().collect(), truncated, storage_full))
}

#[cfg(target_os = "linux")]
fn sanitize_arguments(arguments: &[String]) -> String {
    arguments
        .iter()
        .map(|arg| {
            if arg.contains('/') {
                "[path]".to_owned()
            } else {
                arg.chars().take(80).collect()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(400)
        .collect()
}

#[cfg(target_os = "linux")]
fn write_thumbhash(
    output_dir: &OwnedFd,
    image_name: &str,
    hash_name: &str,
    output_limit: u64,
) -> Result<(), Box<dyn std::error::Error>> {
    let bytes = open_regular_at(output_dir, image_name, output_limit)?;
    let hash_fd = openat(
        output_dir,
        hash_name,
        OFlag::O_WRONLY | OFlag::O_CREAT | OFlag::O_EXCL | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
        Mode::S_IRUSR | Mode::S_IWUSR,
    )?;
    let mut hash_file = fs::File::from(hash_fd);
    let image = image::load_from_memory(&bytes)?;
    let image = image.thumbnail(100, 100).to_rgba8();
    let hash = thumbhash::rgba_to_thumb_hash(
        usize::try_from(image.width())?,
        usize::try_from(image.height())?,
        image.as_raw(),
    );
    hash_file.write_all(&hash)?;
    hash_file.flush()?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn open_regular_at(
    directory: &OwnedFd,
    name: &str,
    limit: u64,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    if name.is_empty() || name.contains('/') || name == "." || name == ".." {
        return Err("invalid output filename".into());
    }
    let file = openat(
        directory,
        name,
        OFlag::O_RDONLY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC | OFlag::O_NONBLOCK,
        Mode::empty(),
    )?;
    let metadata = fstat(&file)?;
    if (SFlag::from_bits_truncate(metadata.st_mode) & SFlag::S_IFMT) != SFlag::S_IFREG {
        return Err("decoder output is not a regular file".into());
    }
    let size = u64::try_from(metadata.st_size)?;
    if size == 0 || size > limit {
        return Err("decoder output size is outside the permitted range".into());
    }
    let file = fs::File::from(file);
    let mut bytes = Vec::with_capacity(usize::try_from(size)?);
    file.take(limit.saturating_add(1)).read_to_end(&mut bytes)?;
    if u64::try_from(bytes.len())? != size {
        return Err("decoder output changed while being read".into());
    }
    Ok(bytes)
}

/// The kinds of work the launcher confines a decoder for.
#[cfg(target_os = "linux")]
const STAGES: [&str; 9] = [
    "video-probe",
    "video-poster",
    "thumbnail",
    "preview",
    "pdf-text",
    "page-image",
    "first-page",
    "page-text",
    "document-text",
];

/// What a stage adds to its decoder's cleared environment. Tesseract would otherwise start
/// a thread per core.
#[cfg(target_os = "linux")]
fn stage_environment(stage: &str) -> &'static [(&'static str, &'static str)] {
    match stage {
        "page-text" => &[("OMP_THREAD_LIMIT", "1")],
        _ => &[],
    }
}

#[cfg(target_os = "linux")]
fn validate_request(request: &Request) -> Result<(), Box<dyn std::error::Error>> {
    if request.memory_bytes == 0
        || request.cpu_seconds == 0
        || request.output_bytes == 0
        || !request.input.is_file()
        || !request.output_dir.is_dir()
        || !request.executable.is_absolute()
        || !STAGES.contains(&request.stage.as_str())
        || request.arguments.iter().any(|arg| arg.contains('\0'))
        || request
            .thumbhash_image
            .iter()
            .chain(request.thumbhash_output.iter())
            .any(|name| name.is_empty() || name.contains('/') || name == "." || name == "..")
    {
        return Err("invalid runner request".into());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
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
    for descriptor in numbers {
        if let Err(error) = close(descriptor)
            && error != nix::errno::Errno::EBADF
        {
            return Err(error.into());
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn apply_landlock(request: &Request) -> bool {
    // ABI V3 adds LANDLOCK_ACCESS_FS_TRUNCATE. REFER is deliberately not granted:
    // decoders only need to create and replace entries inside their output directory.
    let abi = ABI::V3;
    let result = (|| -> Result<RestrictionStatus, Box<dyn std::error::Error>> {
        let handled = AccessFs::from_all(abi);
        let read_file = AccessFs::from_read(abi) & AccessFs::ReadFile;
        let read_only = toolchain_access();
        let read_execute = read_file | AccessFs::Execute;
        let mut ruleset = Ruleset::default()
            .set_compatibility(CompatLevel::HardRequirement)
            .handle_access(handled)?
            .create()?
            .add_rule(PathBeneath::new(PathFd::new("/usr")?, read_only))?
            .add_rule(PathBeneath::new(PathFd::new("/lib")?, read_only))?;
        for path in ["/lib64", "/usr/local"] {
            if Path::new(path).exists() {
                ruleset = ruleset.add_rule(PathBeneath::new(PathFd::new(path)?, read_only))?;
            }
        }
        if Path::new("/etc/fonts").is_dir() {
            ruleset = ruleset.add_rule(PathBeneath::new(PathFd::new("/etc/fonts")?, read_only))?;
        }
        for (path, access) in [
            ("/etc/ld.so.cache", read_file),
            ("/dev/null", read_file | AccessFs::WriteFile),
            ("/dev/urandom", read_file),
        ] {
            if Path::new(path).exists() {
                ruleset = ruleset.add_rule(PathBeneath::new(PathFd::new(path)?, access))?;
            }
        }
        ruleset = ruleset
            .add_rule(PathBeneath::new(PathFd::new(&request.input)?, read_file))?
            .add_rule(PathBeneath::new(
                PathFd::new(&request.output_dir)?,
                output_access(),
            ))?;
        let executable = request.executable.canonicalize()?;
        if let Some(interpreter) = elf_interpreter(&executable)? {
            ruleset =
                ruleset.add_rule(PathBeneath::new(PathFd::new(interpreter)?, read_execute))?;
        }
        ruleset = ruleset.add_rule(PathBeneath::new(PathFd::new(executable)?, read_execute))?;
        let status = ruleset.restrict_self()?;
        Ok(status)
    })();
    matches!(result, Ok(status) if status.ruleset == RulesetStatus::FullyEnforced)
}

#[cfg(target_os = "linux")]
fn output_access() -> BitFlags<AccessFs> {
    AccessFs::ReadFile
        | AccessFs::ReadDir
        | AccessFs::WriteFile
        | AccessFs::MakeReg
        | AccessFs::RemoveFile
        | AccessFs::Truncate
}

#[cfg(target_os = "linux")]
fn toolchain_access() -> BitFlags<AccessFs> {
    AccessFs::ReadFile | AccessFs::ReadDir
}

/// Returns the ELF `PT_INTERP` path without invoking another program before confinement.
fn elf_interpreter(path: &Path) -> Result<Option<PathBuf>, Box<dyn std::error::Error>> {
    const ELF_LIMIT: u64 = 64 * 1024 * 1024;

    let metadata = fs::metadata(path)?;
    if metadata.len() > ELF_LIMIT {
        return Err("decoder executable is too large".into());
    }
    let bytes = fs::read(path)?;
    if bytes.get(..4) != Some(b"\x7fELF") {
        return Err("decoder executable is not ELF".into());
    }
    let class = *bytes.get(4).ok_or("truncated ELF header")?;
    let endian = *bytes.get(5).ok_or("truncated ELF header")?;
    let big_endian = match endian {
        1 => false,
        2 => true,
        _ => return Err("invalid ELF byte order".into()),
    };
    let (phoff, phentsize, phnum, offset_field, size_field, word_size) = match class {
        1 => (
            usize::try_from(read_elf_u32(&bytes, 28, big_endian)?)?,
            usize::from(read_elf_u16(&bytes, 42, big_endian)?),
            usize::from(read_elf_u16(&bytes, 44, big_endian)?),
            4,
            16,
            4,
        ),
        2 => (
            usize::try_from(read_elf_u64(&bytes, 32, big_endian)?)?,
            usize::from(read_elf_u16(&bytes, 54, big_endian)?),
            usize::from(read_elf_u16(&bytes, 56, big_endian)?),
            8,
            32,
            8,
        ),
        _ => return Err("invalid ELF class".into()),
    };
    if phentsize < if word_size == 8 { 56 } else { 32 } || phnum > 4096 {
        return Err("invalid ELF program header table".into());
    }
    for index in 0..phnum {
        let header = phoff
            .checked_add(index.checked_mul(phentsize).ok_or("ELF offset overflow")?)
            .ok_or("ELF offset overflow")?;
        if read_elf_u32(&bytes, header, big_endian)? != 3 {
            continue;
        }
        let (offset, size) = if word_size == 8 {
            (
                usize::try_from(read_elf_u64(
                    &bytes,
                    header
                        .checked_add(offset_field)
                        .ok_or("ELF offset overflow")?,
                    big_endian,
                )?)?,
                usize::try_from(read_elf_u64(
                    &bytes,
                    header
                        .checked_add(size_field)
                        .ok_or("ELF offset overflow")?,
                    big_endian,
                )?)?,
            )
        } else {
            (
                usize::try_from(read_elf_u32(
                    &bytes,
                    header
                        .checked_add(offset_field)
                        .ok_or("ELF offset overflow")?,
                    big_endian,
                )?)?,
                usize::try_from(read_elf_u32(
                    &bytes,
                    header
                        .checked_add(size_field)
                        .ok_or("ELF offset overflow")?,
                    big_endian,
                )?)?,
            )
        };
        let end = offset.checked_add(size).ok_or("ELF interpreter overflow")?;
        let interpreter = bytes.get(offset..end).ok_or("truncated ELF interpreter")?;
        let nul = interpreter
            .iter()
            .position(|byte| *byte == 0)
            .ok_or("unterminated ELF interpreter")?;
        let interpreter = std::str::from_utf8(&interpreter[..nul])?;
        let path = Path::new(interpreter);
        if !path.is_absolute() {
            return Err("ELF interpreter is not absolute".into());
        }
        return Ok(Some(path.canonicalize()?));
    }
    Ok(None)
}

fn read_elf_u16(bytes: &[u8], offset: usize, big_endian: bool) -> Result<u16, io::Error> {
    let end = offset
        .checked_add(2)
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
    let value: [u8; 2] = bytes
        .get(offset..end)
        .ok_or_else(|| io::Error::from(io::ErrorKind::UnexpectedEof))?
        .try_into()
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
    Ok(if big_endian {
        u16::from_be_bytes(value)
    } else {
        u16::from_le_bytes(value)
    })
}

fn read_elf_u32(bytes: &[u8], offset: usize, big_endian: bool) -> Result<u32, io::Error> {
    let end = offset
        .checked_add(4)
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
    let value: [u8; 4] = bytes
        .get(offset..end)
        .ok_or_else(|| io::Error::from(io::ErrorKind::UnexpectedEof))?
        .try_into()
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
    Ok(if big_endian {
        u32::from_be_bytes(value)
    } else {
        u32::from_le_bytes(value)
    })
}

fn read_elf_u64(bytes: &[u8], offset: usize, big_endian: bool) -> Result<u64, io::Error> {
    let end = offset
        .checked_add(8)
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
    let value: [u8; 8] = bytes
        .get(offset..end)
        .ok_or_else(|| io::Error::from(io::ErrorKind::UnexpectedEof))?
        .try_into()
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
    Ok(if big_endian {
        u64::from_be_bytes(value)
    } else {
        u64::from_le_bytes(value)
    })
}

#[cfg(target_os = "linux")]
fn install_seccomp() -> Result<(), Box<dyn std::error::Error>> {
    checkpoint("seccomp-rules-start");
    let mut syscalls = BTreeMap::new();
    let socket_rule = SeccompRule::new(vec![SeccompCondition::new(
        0,
        SeccompCmpArgLen::Dword,
        SeccompCmpOp::Ne,
        u64::try_from(nix::libc::AF_UNIX)?,
    )?])?;
    syscalls.insert(nix::libc::SYS_socket, vec![socket_rule]);
    for syscall in blocked_syscalls() {
        syscalls.insert(syscall, Vec::new());
    }
    checkpoint("seccomp-rules-built");
    checkpoint("seccomp-filter-construction-start");
    let filter = SeccompFilter::new(
        syscalls,
        SeccompAction::Allow,
        SeccompAction::Errno(u32::try_from(nix::libc::EPERM)?),
        env::consts::ARCH.try_into()?,
    )?;
    checkpoint("seccomp-filter-constructed");
    checkpoint("seccomp-bpf-conversion-start");
    let filter: BpfProgram = filter.try_into()?;
    checkpoint("seccomp-bpf-converted");
    checkpoint("seccomp-apply-start");
    seccompiler::apply_filter(&filter)?;
    checkpoint("seccomp-apply-returned");
    Ok(())
}

#[cfg(target_os = "linux")]
fn blocked_syscalls() -> Vec<i64> {
    let blocked = vec![
        nix::libc::SYS_kill,
        nix::libc::SYS_tkill,
        nix::libc::SYS_tgkill,
        nix::libc::SYS_ptrace,
        nix::libc::SYS_process_vm_readv,
        nix::libc::SYS_process_vm_writev,
        nix::libc::SYS_rt_sigqueueinfo,
        nix::libc::SYS_rt_tgsigqueueinfo,
        // Keep decoder descendants in the process group that cancellation kills.
        nix::libc::SYS_setsid,
        nix::libc::SYS_setpgid,
        nix::libc::SYS_pidfd_send_signal,
        // No decoder needs these.
        nix::libc::SYS_io_uring_setup,
        nix::libc::SYS_io_uring_enter,
        nix::libc::SYS_io_uring_register,
    ];
    blocked
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::env;

    use landlock::AccessFs;

    use super::{
        blocked_syscalls, elf_interpreter, output_access, read_bounded, read_bounded_tail,
        toolchain_access,
    };

    #[test]
    fn a_request_for_each_known_stage_is_valid_and_an_unknown_one_is_not()
    -> Result<(), Box<dyn std::error::Error>> {
        let input = env::current_exe()?;
        let request = |stage: &str| super::Request {
            executable: "/usr/bin/pdftotext".into(),
            stage: stage.to_owned(),
            arguments: Vec::new(),
            input: input.clone(),
            output_dir: env::temp_dir(),
            thumbhash_image: None,
            thumbhash_output: None,
            memory_bytes: 1 << 20,
            cpu_seconds: 1,
            output_bytes: 1 << 20,
            allow_weak_sandbox: false,
        };
        for stage in [
            "video-probe",
            "video-poster",
            "thumbnail",
            "preview",
            "pdf-text",
            "page-image",
            "first-page",
            "page-text",
            "document-text",
        ] {
            assert!(super::validate_request(&request(stage)).is_ok(), "{stage}");
        }
        assert!(super::validate_request(&request("ocr")).is_err());
        Ok(())
    }

    #[test]
    fn only_page_text_runs_on_one_thread() {
        assert_eq!(
            super::stage_environment("page-text"),
            [("OMP_THREAD_LIMIT", "1")]
        );
        for stage in super::STAGES {
            assert_eq!(
                super::stage_environment(stage).is_empty(),
                stage != "page-text",
                "{stage}"
            );
        }
    }

    #[test]
    fn thumbhash_storage_errors_are_retryable() {
        for errno in [nix::errno::Errno::EDQUOT, nix::errno::Errno::ENOSPC] {
            assert!(super::scratch_exhausted(&errno));
            assert!(super::scratch_exhausted(&std::io::Error::from(errno)));
        }
        assert!(!super::scratch_exhausted(&nix::errno::Errno::EACCES));
    }

    #[test]
    fn output_policy_handles_truncate_but_not_symlinks_or_cross_directory_reparenting() {
        let access = output_access();

        assert!(access.contains(AccessFs::Truncate));
        assert!(access.contains(AccessFs::MakeReg));
        assert!(access.contains(AccessFs::RemoveFile));
        assert!(!access.contains(AccessFs::MakeSym));
        assert!(!access.contains(AccessFs::Refer));
    }

    #[test]
    fn toolchain_ancestors_are_read_only() {
        let access = toolchain_access();

        assert!(access.contains(AccessFs::ReadFile));
        assert!(access.contains(AccessFs::ReadDir));
        assert!(!access.contains(AccessFs::Execute));
        assert!(!access.contains(AccessFs::WriteFile));
        assert!(!access.contains(AccessFs::Truncate));
    }

    #[test]
    fn decoder_cannot_signal_or_escape_the_cancellable_process_group() {
        let blocked = blocked_syscalls();

        assert!(blocked.contains(&nix::libc::SYS_kill));
        assert!(blocked.contains(&nix::libc::SYS_tgkill));
        assert!(blocked.contains(&nix::libc::SYS_setsid));
        assert!(blocked.contains(&nix::libc::SYS_setpgid));
    }

    #[test]
    fn child_capture_retains_only_bounded_bytes_and_stderr_tail() -> std::io::Result<()> {
        let (stdout, truncated) = read_bounded(&b"123456"[..], 3)?;
        let (stderr, stderr_truncated, storage_full) = read_bounded_tail(&b"123456"[..], 3)?;

        assert_eq!(stdout, b"123");
        assert!(truncated);
        assert_eq!(stderr, b"456");
        assert!(stderr_truncated);
        assert!(!storage_full);
        Ok(())
    }

    #[test]
    fn scratch_pressure_survives_split_reads_and_truncated_stderr() -> std::io::Result<()> {
        let mut bytes = vec![b'x'; 8190];
        bytes.extend_from_slice(b"No space left on device");
        bytes.extend_from_slice(&[b'y'; 1024]);
        let (tail, truncated, storage_full) = read_bounded_tail(bytes.as_slice(), 400)?;
        assert_eq!(tail, vec![b'y'; 400]);
        assert!(truncated && storage_full);
        Ok(())
    }

    #[test]
    fn resolves_the_elf_loader_for_exact_tool_execution() -> Result<(), Box<dyn std::error::Error>>
    {
        let executable = env::current_exe()?;
        let interpreter = elf_interpreter(&executable)?;

        assert!(interpreter.is_some_and(|path| path.is_absolute()));
        Ok(())
    }
}
