//! Which files may shape an album or an artist (music design D6): those of its leading origin.
//!
//! An origin is an upload link, or `None` for a file that came through no link and for one
//! whose writer Files does not know.

use uuid::Uuid;

/// The origin that decides what a group of files shows: `None` once any file has no link, else
/// the oldest link.
pub(crate) fn leading(links: impl IntoIterator<Item = Option<Uuid>>) -> Option<Uuid> {
    links.into_iter().min().flatten()
}

/// Whether an image counts for a group that `leading` decides. One without a link always does.
pub(crate) fn image_counts(image: Option<Uuid>, leading: Option<Uuid>) -> bool {
    image.is_none() || image == leading
}
