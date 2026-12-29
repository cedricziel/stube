//! The thumbnail contract: one small preview per file and content, made by the core when a
//! person looks at the file (change `shared-thumbnails`, design D1 and D2).
//!
//! A module declares the `thumbnails` capability and gets its handle from
//! [`ModuleCtx::thumbnails`](crate::ModuleCtx::thumbnails). The handle is bound to the
//! module's id: it answers only for content that one of the module's own objects
//! references. The module checks the caller's `view` on that object first.
//!
//! # WIT
//!
//! `wit/thumbnails.wit` maps [`Thumbnails`] to the host interface `thumbnails`.

use bytes::Bytes;

use crate::scope::TxScope;
use crate::{BlobError, BlobHash, BoxFuture, ContentGrant, GlobalId};

/// The answer to a request for a preview.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Thumbnail {
    /// The preview, a WebP image of at most 512 pixels on its longer side.
    Ready {
        /// The hash of `data`, for an entity tag.
        hash: BlobHash,
        /// Its width in pixels.
        width: u32,
        /// Its height in pixels.
        height: u32,
        /// The image.
        data: Bytes,
    },
    /// It is being made, or waits its turn; ask again.
    Pending,
    /// There is no preview of this content.
    Unavailable,
}

/// Previews of a module's files.
pub trait Thumbnails: Send + Sync {
    /// The preview of the content `hash` of `media_type` that `owner` references: the
    /// picture made small, or the first page of a PDF.
    ///
    /// # Errors
    ///
    /// [`BlobError::ForeignOwner`] when `owner` belongs to another module;
    /// [`BlobError::NotFound`] when `owner` does not reference `hash`;
    /// [`BlobError::InsufficientStorage`] when a preview would have to be made and the
    /// disk is full.
    fn request<'a>(
        &'a self,
        scope: &'a TxScope,
        owner: &'a GlobalId,
        hash: &'a BlobHash,
        media_type: &'a str,
    ) -> BoxFuture<'a, Result<Thumbnail, BlobError>>;

    /// Hands over a preview the module made of the content `grant` proves it read, for
    /// that one object, in a job or event scope. It is stored without metadata, and only
    /// when the object still holds the content and has no preview of it, made, waiting
    /// or failed.
    ///
    /// The caller's job must not fail for it, so what cannot be kept is skipped: a full
    /// disk, a failing store, or an image that is not a WebP of at most 512 pixels and
    /// 1 MiB.
    ///
    /// # Errors
    ///
    /// Only for a grant the caller may not use: [`BlobError::ForeignOwner`] when it is
    /// another module's, [`BlobError::NotFound`] in a request scope or for another
    /// household's. The default refuses every offer.
    fn offer<'a>(
        &'a self,
        scope: &'a TxScope,
        grant: &'a ContentGrant,
        preview: Bytes,
    ) -> BoxFuture<'a, Result<(), BlobError>> {
        let _ = (scope, grant, preview);
        Box::pin(async { Err(BlobError::NotFound) })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_wit_document_names_the_service() {
        let wit = include_str!("../wit/thumbnails.wit");
        let package = format!("package stube:core@{};", crate::MODULE_CONTRACT_VERSION);
        assert!(wit.lines().any(|line| line == package), "not `{package}`");
        assert!(wit.contains("request: func(owner: string, hash: blob-hash, media-type: string)"));
        assert!(wit.contains("offer: func(grant: borrow<content-grant>, preview: list<u8>)"));
    }
}
