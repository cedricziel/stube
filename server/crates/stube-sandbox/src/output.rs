//! Reading what a decoder wrote, without trusting what it left in its output directory.

use std::io::{self, Read as _};
use std::os::fd::OwnedFd;
use std::path::Path;
use std::sync::Arc;

use nix::fcntl::{OFlag, open, openat};
use nix::sys::stat::{Mode, SFlag, fstat};

/// Keeps a trusted output directory descriptor for all decoder output reads.
#[derive(Debug, Clone)]
pub struct OutputDirectory {
    descriptor: Arc<OwnedFd>,
}

impl OutputDirectory {
    /// Opens `path`, which must be a directory and not a link.
    ///
    /// # Errors
    ///
    /// The directory cannot be opened.
    pub fn open(path: &Path) -> io::Result<Self> {
        let descriptor = open(
            path,
            OFlag::O_RDONLY | OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
            Mode::empty(),
        )
        .map_err(io::Error::from)?;
        Ok(Self {
            descriptor: Arc::new(descriptor),
        })
    }

    /// Reads one output relative to the retained descriptor, without following links.
    ///
    /// # Errors
    ///
    /// `name` is not a single regular file of 1 to `limit` bytes, or cannot be read.
    pub async fn read_regular_file(&self, name: &str, limit: u64) -> io::Result<Vec<u8>> {
        let directory = Arc::clone(&self.descriptor);
        let name = name.to_owned();
        tokio::task::spawn_blocking(move || read_at(&directory, &name, limit))
            .await
            .map_err(io::Error::other)?
    }
}

fn read_at(directory: &OwnedFd, name: &str, limit: u64) -> io::Result<Vec<u8>> {
    if name.is_empty() || name.contains('/') || name == "." || name == ".." {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a single output filename",
        ));
    }
    let file = openat(
        directory,
        name,
        OFlag::O_RDONLY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC | OFlag::O_NONBLOCK,
        Mode::empty(),
    )
    .map_err(io::Error::from)?;
    let metadata = fstat(&file).map_err(io::Error::from)?;
    if (SFlag::from_bits_truncate(metadata.st_mode) & SFlag::S_IFMT) != SFlag::S_IFREG {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "decoder output is not a regular file",
        ));
    }
    let size = u64::try_from(metadata.st_size)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "negative output size"))?;
    if size == 0 || size > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "decoder output size is outside the permitted range",
        ));
    }
    let file = std::fs::File::from(file);
    let mut bytes = Vec::with_capacity(usize::try_from(size).unwrap_or(usize::MAX));
    file.take(limit.saturating_add(1)).read_to_end(&mut bytes)?;
    if bytes.is_empty() || u64::try_from(bytes.len()).ok() != Some(size) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "decoder output changed while being read",
        ));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::tempdir;

    use super::OutputDirectory;

    #[cfg(unix)]
    #[tokio::test]
    async fn refuses_symlink_outputs_without_reading_the_target()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempdir()?;
        let output = root.path().join("output");
        fs::create_dir(&output)?;
        let trusted = OutputDirectory::open(&output)?;
        let secret = root.path().join("private");
        fs::write(&secret, b"benign sentinel outside output directory")?;
        std::os::unix::fs::symlink(&secret, output.join("thumb.webp"))?;

        assert!(trusted.read_regular_file("thumb.webp", 1024).await.is_err());
        assert_eq!(
            fs::read(secret)?,
            b"benign sentinel outside output directory"
        );
        Ok(())
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn output_reads_remain_anchored_after_directory_path_replacement()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempdir()?;
        let output = root.path().join("output");
        let replacement = root.path().join("replacement");
        fs::create_dir(&output)?;
        fs::create_dir(&replacement)?;
        fs::write(output.join("thumb.webp"), b"trusted decoder output")?;
        fs::write(replacement.join("thumb.webp"), b"untrusted replacement")?;
        let trusted = OutputDirectory::open(&output)?;
        fs::rename(&output, root.path().join("retained-output"))?;
        std::os::unix::fs::symlink(&replacement, &output)?;

        assert_eq!(
            trusted.read_regular_file("thumb.webp", 1024).await?,
            b"trusted decoder output"
        );
        Ok(())
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn refuses_fifo_outputs_without_blocking() -> Result<(), Box<dyn std::error::Error>> {
        use nix::sys::stat::Mode;
        use nix::unistd::mkfifo;

        let root = tempdir()?;
        let trusted = OutputDirectory::open(root.path())?;
        mkfifo(
            root.path().join("thumb.webp").as_path(),
            Mode::S_IRUSR | Mode::S_IWUSR,
        )?;

        assert!(trusted.read_regular_file("thumb.webp", 64).await.is_err());
        Ok(())
    }

    #[tokio::test]
    async fn accepts_bounded_regular_outputs_and_rejects_directories()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempdir()?;
        let trusted = OutputDirectory::open(root.path())?;
        fs::write(root.path().join("thumb.webp"), b"benign image bytes")?;
        fs::create_dir(root.path().join("preview.jpg"))?;

        assert_eq!(
            trusted.read_regular_file("thumb.webp", 64).await?,
            b"benign image bytes"
        );
        assert!(trusted.read_regular_file("thumb.webp", 4).await.is_err());
        assert!(trusted.read_regular_file("preview.jpg", 64).await.is_err());
        Ok(())
    }
}
