//! The folders the server keeps its own data in, which no module may offer to people.

use std::fs::File;

/// Tells whether a folder on the server's disks overlaps the server's own: its data, blobs,
/// staging and scratch folders, its key and its settings file.
///
/// The WIT mapping is `server-folders` in `wit/server-folders.wit`.
pub trait ServerFolders: Send + Sync {
    /// Whether the opened `folder` is one of the server's folders, contains one or lies in
    /// one, also when it is the same folder under another name. `true` when that cannot be
    /// told, so a caller refuses the folder.
    ///
    /// It takes the opened folder and not a path, because a path may lead elsewhere a moment
    /// later. It answers for now: ask again for each use.
    ///
    /// It reads from the disk, so call it off the async threads.
    fn overlap(&self, folder: &File) -> bool;
}
