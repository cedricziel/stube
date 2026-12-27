//! What the core's preview service takes from this program (change `shared-thumbnails`,
//! design D5): the decoder's paths and limits, read from Photos' section so that no new
//! setting is needed, and the core's own handles.

use std::sync::Arc;

use serde_json::Value;
use stube_thumbnails::{DecoderSettings, ThumbnailsHandle};

/// Photos' decoder values, or the built-in defaults when Photos is off, not built in or
/// does not set them.
fn decoder_settings(photos: Option<&Value>) -> DecoderSettings {
    #[cfg(feature = "photos")]
    if let Some(config) = photos.and_then(|section| {
        serde_json::from_value::<stube_photos::PhotosConfig>(section.clone()).ok()
    }) {
        return DecoderSettings {
            vips_path: config.vips_path,
            sandbox_runner_path: config.sandbox_runner_path,
            decode_timeout: config.decode_timeout,
            decode_memory: config.decode_memory,
            allow_weak_sandbox: config.allow_weak_sandbox,
            max_pixels: config.max_pixels,
        };
    }
    #[cfg(not(feature = "photos"))]
    let _ = photos;
    DecoderSettings::default()
}

/// Gives the render job its services. A worker that runs none of the core's queues has
/// no scratch directory for the core and is left without.
pub(crate) async fn start(
    handle: &ThumbnailsHandle,
    services: &crate::ctx::SharedServices,
    photos: Option<&Value>,
) {
    if let Some(scratch) = services.scratch.for_module(stube_sdk::CORE_ID) {
        handle.set(
            services.blobs.clone(),
            Arc::new(
                services
                    .blobs
                    .for_module(stube_sdk::CORE_ID, Arc::clone(&services.authz)),
            ),
            scratch,
            decoder_settings(photos),
        );
        if let Err(error) = handle.forget_outdated().await {
            tracing::warn!(%error, "forgetting refused previews failed");
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn missing_photos_values_fall_back_to_the_defaults() {
        assert_eq!(decoder_settings(None), DecoderSettings::default());
        assert_eq!(
            decoder_settings(Some(&json!({}))),
            DecoderSettings::default()
        );
    }

    #[cfg(feature = "photos")]
    #[test]
    fn photos_decoder_values_are_passed_on() {
        let section = json!({ "vips_path": "/opt/vips", "max_pixels": 5, "decode_memory": "2GiB" });

        let settings = decoder_settings(Some(&section));

        assert_eq!(settings.vips_path, Some("/opt/vips".into()));
        assert_eq!(settings.max_pixels, 5);
        assert_eq!(settings.decode_memory, 2 << 30);
    }
}
