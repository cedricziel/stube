//! Photos hands its `thumb`s to the core's preview service, so that Files can show a picture
//! without decoding it again (change `shared-thumbnails`, design D8).

use bytes::Bytes;
use stube_sdk::scope::TxScope;
use stube_sdk::{ContentGrant, ModuleCtx};

/// Hands `thumb` over for the file `grant` was read from. A preview that cannot be offered
/// never fails the caller: the core makes one itself when a person looks at the file.
pub(crate) async fn offer(ctx: &ModuleCtx, scope: &TxScope, grant: &ContentGrant, thumb: Bytes) {
    let offered = match ctx.thumbnails() {
        Ok(thumbnails) => thumbnails.offer(scope, grant, thumb).await.is_ok(),
        Err(_) => false,
    };
    if !offered {
        tracing::warn!("a picture's preview was not handed over");
    }
}
