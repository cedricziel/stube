//! Whether a folder on the server's disks overlaps the folders the server keeps its own
//! data in: what `ctx.overlaps_server_folders` answers.
//!
//! One folder can have several names: a disk mounted twice, or a folder bound to a second
//! place. So two folders are compared by where they are in their filesystem, which the
//! kernel's mount table tells, and not only by name. Whatever cannot be told counts as an
//! overlap.
//!
//! Known limit: a network share that is mounted twice as two separate connections looks
//! like two filesystems.

use std::fs::File;
use std::os::fd::{AsFd, OwnedFd};
use std::path::{Path, PathBuf};

use rustix::fs::{Mode, OFlags};
use rustix::io::Errno;

/// The server's own folders and files.
#[derive(Debug, Clone)]
pub(crate) struct ServerFolders {
    paths: Vec<PathBuf>,
}

impl ServerFolders {
    /// `paths` as the settings give them: folders, and files whose folder must not be
    /// offered. Relative ones start at the working directory.
    pub(crate) fn new(paths: impl IntoIterator<Item = PathBuf>) -> std::io::Result<Self> {
        Ok(Self {
            paths: paths
                .into_iter()
                .map(std::path::absolute)
                .collect::<Result<_, _>>()?,
        })
    }

    /// `None` when it cannot be told.
    fn check(&self, folder: &File) -> Option<bool> {
        // Opened before the table is read, so the table knows their mounts.
        let own = self
            .paths
            .iter()
            .map(|path| nearest(path))
            .collect::<Option<Vec<_>>>()?;
        let mounts = Mounts::read()?;
        let asked = mounts.reach(mounts.locate(folder)?);
        for (opened, missing) in &own {
            let own = mounts.reach(mounts.locate(opened)?.join(missing));
            if own
                .iter()
                .any(|own| asked.iter().any(|asked| asked.overlaps(own)))
            {
                return Some(true);
            }
        }
        Some(false)
    }
}

impl stube_sdk::ServerFolders for ServerFolders {
    fn overlap(&self, folder: &File) -> bool {
        self.check(folder).unwrap_or_else(|| {
            tracing::warn!("cannot tell whether a folder overlaps the server's own; refusing it");
            true
        })
    }
}

/// Opens `path`, or the nearest folder above it that exists, with the part that is missing:
/// the server may create it later.
fn nearest(path: &Path) -> Option<(OwnedFd, PathBuf)> {
    #[cfg(target_os = "linux")]
    const LOOK: OFlags = OFlags::PATH.union(OFlags::CLOEXEC);
    #[cfg(not(target_os = "linux"))]
    const LOOK: OFlags = OFlags::RDONLY.union(OFlags::CLOEXEC);
    for above in path.ancestors() {
        match rustix::fs::open(above, LOOK, Mode::empty()) {
            Ok(opened) => return Some((opened, path.strip_prefix(above).ok()?.to_owned())),
            Err(Errno::NOENT) => {}
            Err(_) => return None,
        }
    }
    None
}

/// Where a folder is: its name, and its position in the filesystem that holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Place {
    path: PathBuf,
    device: String,
    inside: PathBuf,
}

impl Place {
    fn join(self, below: &Path) -> Self {
        Self {
            path: self.path.join(below),
            device: self.device,
            inside: self.inside.join(below),
        }
    }

    /// Whether one is the other, or lies in it, by name or in the filesystem.
    fn overlaps(&self, other: &Self) -> bool {
        let near = |a: &Path, b: &Path| a.starts_with(b) || b.starts_with(a);
        near(&self.path, &other.path)
            || (self.device == other.device && near(&self.inside, &other.inside))
    }
}

/// One line of the mount table.
#[derive(Debug)]
struct Mount {
    id: u64,
    device: String,
    /// The folder of the filesystem that is mounted.
    root: PathBuf,
    /// Where it is mounted.
    point: PathBuf,
}

/// The mount table.
#[derive(Debug, Default)]
struct Mounts(Vec<Mount>);

impl Mounts {
    #[cfg(target_os = "linux")]
    fn read() -> Option<Self> {
        Self::parse(&std::fs::read("/proc/self/mountinfo").ok()?)
    }

    /// Developer machines: folders are compared by name only.
    #[cfg(not(target_os = "linux"))]
    fn read() -> Option<Self> {
        Some(Self::default())
    }

    /// `proc_pid_mountinfo(5)`: `id parent major:minor root point …`.
    #[cfg(any(target_os = "linux", test))]
    fn parse(table: &[u8]) -> Option<Self> {
        table
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| {
                let mut fields = line.split(|byte| *byte == b' ');
                let id = std::str::from_utf8(fields.next()?).ok()?.parse().ok()?;
                let device = String::from_utf8(fields.nth(1)?.to_vec()).ok()?;
                let root = unescape(fields.next()?)?;
                let point = unescape(fields.next()?)?;
                Some(Mount {
                    id,
                    device,
                    root,
                    point,
                })
            })
            .collect::<Option<_>>()
            .map(Self)
    }

    /// The place of the opened `folder`.
    #[cfg(target_os = "linux")]
    fn locate(&self, folder: impl AsFd) -> Option<Place> {
        use std::os::fd::AsRawFd as _;

        let fd = folder.as_fd();
        // A removed folder keeps an invented name.
        if rustix::fs::fstat(fd).ok()?.st_nlink == 0 {
            return None;
        }
        let number = fd.as_raw_fd();
        let path = std::fs::read_link(format!("/proc/self/fd/{number}")).ok()?;
        let info = std::fs::read_to_string(format!("/proc/self/fdinfo/{number}")).ok()?;
        let mount = info
            .lines()
            .find_map(|line| line.strip_prefix("mnt_id:"))?
            .trim()
            .parse()
            .ok()?;
        self.place(path, mount)
    }

    #[cfg(target_vendor = "apple")]
    fn locate(&self, folder: impl AsFd) -> Option<Place> {
        use std::os::unix::ffi::OsStringExt as _;

        let path = rustix::fs::getpath(folder).ok()?.into_bytes();
        let path = PathBuf::from(std::ffi::OsString::from_vec(path));
        Some(Place {
            device: String::new(),
            inside: path.clone(),
            path,
        })
    }

    #[cfg(not(any(target_os = "linux", target_vendor = "apple")))]
    fn locate(&self, _folder: impl AsFd) -> Option<Place> {
        None
    }

    /// The place of `path`, which is on the mount `id`.
    #[cfg(any(target_os = "linux", test))]
    fn place(&self, path: PathBuf, id: u64) -> Option<Place> {
        let mount = self.0.iter().find(|mount| mount.id == id)?;
        // Fails for a folder outside the server's view, whose name starts elsewhere.
        let below = path.strip_prefix(&mount.point).ok()?;
        Some(Place {
            device: mount.device.clone(),
            inside: mount.root.join(below),
            path,
        })
    }

    /// `place` and whatever is mounted below it.
    fn reach(&self, place: Place) -> Vec<Place> {
        let below: Vec<Place> = self
            .0
            .iter()
            .filter(|mount| mount.point.starts_with(&place.path))
            .map(|mount| Place {
                path: mount.point.clone(),
                device: mount.device.clone(),
                inside: mount.root.clone(),
            })
            .collect();
        std::iter::once(place).chain(below).collect()
    }
}

/// A path of the table, where a space, tab, line break and backslash are written `\040`.
#[cfg(any(target_os = "linux", test))]
fn unescape(field: &[u8]) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt as _;

    let mut path = Vec::with_capacity(field.len());
    let mut rest = field;
    while let Some((byte, after)) = rest.split_first() {
        rest = after;
        if *byte == b'\\' {
            let (digits, after) = rest.split_at_checked(3)?;
            path.push(u8::from_str_radix(std::str::from_utf8(digits).ok()?, 8).ok()?);
            rest = after;
        } else {
            path.push(*byte);
        }
    }
    Some(std::ffi::OsString::from_vec(path).into())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use stube_sdk::ServerFolders as _;

    use super::*;

    /// `data` with `data/blobs`, and `media/films` beside it.
    fn disk() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path().canonicalize().unwrap();
        std::fs::create_dir_all(top.join("data/blobs")).unwrap();
        std::fs::create_dir_all(top.join("media/films")).unwrap();
        (dir, top)
    }

    fn own(paths: &[PathBuf]) -> ServerFolders {
        ServerFolders::new(paths.iter().cloned()).unwrap()
    }

    fn overlap(own: &ServerFolders, folder: &Path) -> bool {
        own.overlap(&File::open(folder).unwrap())
    }

    #[test]
    fn the_folder_itself_one_above_and_one_inside_overlap() {
        let (_dir, top) = disk();
        let own = own(&[top.join("data")]);
        assert!(overlap(&own, &top.join("data")));
        assert!(overlap(&own, &top));
        assert!(overlap(&own, Path::new("/")));
        assert!(overlap(&own, &top.join("data/blobs")));
        assert!(!overlap(&own, &top.join("media")));
        assert!(!overlap(&own, &top.join("media/films")));
    }

    /// A bound folder has the same content under a second name.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_folder_bound_to_a_second_place_overlaps() {
        use stube_testkit::own_mounts::{bind, in_own_mounts};

        if !in_own_mounts("server_folders::tests::a_folder_bound_to_a_second_place_overlaps") {
            return;
        }
        let (_dir, top) = disk();
        for folder in ["media/films/bound", "media/music", "media/books"] {
            std::fs::create_dir(top.join(folder)).unwrap();
        }
        let own = own(&[top.join("data")]);
        assert!(!overlap(&own, &top.join("media")));

        bind(&top.join("data"), &top.join("media/films/bound"));
        bind(&top.join("data/blobs"), &top.join("media/music"));

        assert!(overlap(&own, &top.join("media/films/bound")));
        assert!(overlap(&own, &top.join("media/films/bound/blobs")));
        assert!(overlap(&own, &top.join("media/films")));
        assert!(overlap(&own, &top.join("media/music")));
        assert!(overlap(&own, &top.join("media")));
        assert!(!overlap(&own, &top.join("media/books")));
    }

    #[test]
    fn a_name_that_only_starts_the_same_is_no_overlap() {
        let (_dir, top) = disk();
        std::fs::create_dir(top.join("data-films")).unwrap();
        assert!(!overlap(&own(&[top.join("data")]), &top.join("data-films")));
    }

    #[test]
    fn the_folder_that_holds_a_file_of_the_server_overlaps() {
        let (_dir, top) = disk();
        std::fs::write(top.join("media/master.key"), b"key").unwrap();
        let own = own(&[top.join("media/master.key")]);
        assert!(overlap(&own, &top.join("media")));
        assert!(!overlap(&own, &top.join("media/films")));
        assert!(!overlap(&own, &top.join("data")));
    }

    /// Everything `load` reads settings from is protected, whatever the setting is called.
    #[test]
    fn the_files_the_settings_were_read_from_are_the_servers_own() {
        let (_dir, top) = disk();
        for folder in ["secrets", "settings", "keys", "keys/below"] {
            std::fs::create_dir(top.join(folder)).unwrap();
        }
        std::fs::write(top.join("secrets/db"), "postgres://u:p@db/stube\n").unwrap();
        std::fs::write(top.join("settings/stube.toml"), "").unwrap();
        let at = |path: &str| top.join(path).to_str().unwrap().to_owned();
        let env = [
            ("STUBE_SERVER__DATA_DIR", at("data")),
            ("STUBE_SERVER__MASTER_KEY_FILE", at("keys/master.key")),
            // A relative one starts at the working directory.
            ("STUBE_DATABASE__URL_FILE", "secrets/db".to_owned()),
        ];
        let sources = crate::config::Sources {
            config_arg: Some("settings/stube.toml".into()),
            env: env.map(|(k, v)| (k.to_owned(), v)).into(),
            cwd: top.clone(),
        };

        let loaded = crate::server::load(&sources, Vec::new()).unwrap();

        let own = &loaded.server_folders;
        for folder in ["secrets", "settings", "keys", "data"] {
            assert!(overlap(own, &top.join(folder)), "{folder}");
        }
        for folder in ["media", "keys/below"] {
            assert!(!overlap(own, &top.join(folder)), "{folder}");
        }
    }

    #[test]
    fn a_setting_that_is_a_link_protects_where_it_leads() {
        let (_dir, top) = disk();
        symlink(top.join("media"), top.join("link")).unwrap();
        let own = own(&[top.join("link")]);
        assert!(overlap(&own, &top.join("media")));
        assert!(!overlap(&own, &top.join("data")));
    }

    #[test]
    fn a_folder_the_server_has_not_made_yet_is_protected() {
        let (_dir, top) = disk();
        let own = own(&[top.join("media/staging/new")]);
        assert!(overlap(&own, &top.join("media")));
        assert!(!overlap(&own, &top.join("media/films")));
        std::fs::create_dir(top.join("media/staging")).unwrap();
        assert!(overlap(&own, &top.join("media/staging")));
    }

    /// The opened folder decides, whatever its name leads to by then.
    #[test]
    fn a_folder_swapped_after_it_was_opened_is_judged_as_what_was_opened() {
        let (_dir, top) = disk();
        let own = own(&[top.join("data")]);
        let films = File::open(top.join("media/films")).unwrap();
        let blobs = File::open(top.join("data/blobs")).unwrap();
        std::fs::rename(top.join("media/films"), top.join("media/old")).unwrap();
        symlink(top.join("data/blobs"), top.join("media/films")).unwrap();
        assert!(!own.overlap(&films));
        assert!(own.overlap(&blobs));
        assert!(overlap(&own, &top.join("media/films")));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn what_cannot_be_told_overlaps() {
        let (_dir, top) = disk();
        let films = File::open(top.join("media/films")).unwrap();
        std::fs::remove_dir(top.join("media/films")).unwrap();
        assert!(own(&[top.join("data")]).overlap(&films));
        // The server's own folder cannot be looked at: a file is in its way.
        std::fs::write(top.join("file"), b"").unwrap();
        assert!(overlap(&own(&[top.join("file/data")]), &top.join("media")));
    }

    /// `/data` is the folder `stube` of the disk 8:1, whose folder `films` is `/media`. The
    /// same `stube` is bound to `/media/server` as well, `/copy` shows the whole disk, and
    /// 8:2 is another disk that has a folder `stube` too.
    const TABLE: &[u8] = b"\
1 0 0:1 / / rw - overlay overlay rw
2 1 8:1 /stube /data rw,noatime shared:1 - ext4 /dev/sda1 rw
3 1 8:1 /films /media rw - ext4 /dev/sda1 rw
4 3 8:1 /stube /media/server rw - ext4 /dev/sda1 rw
5 1 8:1 / /copy rw - ext4 /dev/sda1 rw
6 1 8:2 /stube /other rw - ext4 /dev/sdb1 rw
7 1 8:2 /my\\040films /my\\040films rw - ext4 /dev/sdb1 rw
";

    /// Whether the folder at `path` on the mount `id` overlaps `/data`.
    fn overlaps_data(path: &str, id: u64) -> bool {
        let mounts = Mounts::parse(TABLE).unwrap();
        let data = mounts.reach(mounts.place("/data".into(), 2).unwrap());
        let asked = mounts.reach(mounts.place(path.into(), id).unwrap());
        asked.iter().any(|a| data.iter().any(|d| a.overlaps(d)))
    }

    #[test]
    fn a_protected_folder_bound_to_a_second_place_overlaps() {
        assert!(overlaps_data("/media/server", 4));
        assert!(overlaps_data("/media/server/blobs", 4));
        assert!(overlaps_data("/copy/stube", 5));
        assert!(overlaps_data("/copy/stube/blobs", 5));
        assert!(overlaps_data("/copy", 5));
    }

    #[test]
    fn a_folder_with_a_protected_one_mounted_below_overlaps() {
        assert!(overlaps_data("/media", 3));
        assert!(!overlaps_data("/media/action", 3));
    }

    #[test]
    fn another_disk_and_another_folder_of_the_disk_do_not_overlap() {
        assert!(!overlaps_data("/other", 6));
        assert!(!overlaps_data("/copy/films", 5));
        assert!(!overlaps_data("/my films", 7));
    }

    #[test]
    fn a_table_that_cannot_be_read_tells_nothing() {
        assert!(Mounts::parse(b"1 0 8:1 /\n").is_none());
        assert!(Mounts::parse(b"x 0 8:1 / / rw\n").is_none());
        assert!(Mounts::parse(b"1 0 8:1 /a\\04 / rw\n").is_none());
        let mounts = Mounts::parse(TABLE).unwrap();
        assert_eq!(mounts.place("/data".into(), 99), None);
        assert_eq!(mounts.place("(unreachable)/data".into(), 2), None);
    }
}
