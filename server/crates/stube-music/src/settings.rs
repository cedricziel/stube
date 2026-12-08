//! Music's account settings schema (music task 4.2, design D17).

use serde_json::json;
use stube_sdk::settings::{CompiledSettings, SettingsSchema};

/// The bitrates the transcode profiles offer, in kbps (design D8), plus `0` for
/// unlimited.
///
/// The union of the MP3 (96 to 320), opus (64 to 256) and AAC (96 to 256) profile
/// bitrates.
pub const BITRATES: [u16; 8] = [0, 64, 96, 128, 160, 192, 256, 320];

/// Music's settings: three account keys and, for now, no household keys (design D17).
#[must_use]
pub fn schema() -> SettingsSchema {
    SettingsSchema::new(
        json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false,
        }),
        json!({
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "stream_format": {
                    "type": "string",
                    "enum": ["auto", "raw", "opus", "aac", "mp3"],
                    "default": "auto",
                },
                "max_bitrate_kbps": {
                    "type": "integer",
                    "enum": BITRATES,
                    "default": 0,
                },
                "share_now_playing": {
                    "type": "boolean",
                    "default": false,
                },
            },
        }),
    )
}

/// [`schema`] compiled, as startup does it.
///
/// # Errors
///
/// [`stube_sdk::settings::SettingsSchemaError`] when the document or a default is
/// invalid.
pub fn compiled() -> Result<CompiledSettings, stube_sdk::settings::SettingsSchemaError> {
    CompiledSettings::compile(crate::MODULE_ID, &schema())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(value: &serde_json::Value) -> Result<(), Vec<stube_sdk::FieldError>> {
        compiled().unwrap().account().validate(value)
    }

    #[test]
    fn defaults_validate() {
        let compiled = compiled().unwrap();

        assert_eq!(
            compiled.account().merged(None),
            json!({
                "stream_format": "auto",
                "max_bitrate_kbps": 0,
                "share_now_playing": false,
            })
        );
        assert_eq!(compiled.household().merged(None), json!({}));
    }

    #[test]
    fn max_bitrate_must_be_profile_bitrate() {
        // Every bitrate of the D8 profiles is accepted, and only those.
        for bitrate in BITRATES {
            assert_eq!(
                account(&json!({ "max_bitrate_kbps": bitrate })),
                Ok(()),
                "{bitrate} kbps is offered by a profile"
            );
        }

        for bitrate in [32, 100, 224] {
            let errors = account(&json!({ "max_bitrate_kbps": bitrate }))
                .expect_err("a bitrate no profile offers was accepted");
            assert!(
                errors
                    .iter()
                    .any(|error| error.pointer == "/max_bitrate_kbps"),
                "{errors:?}"
            );
        }
    }

    #[test]
    fn an_unknown_stream_format_is_refused() {
        let errors = account(&json!({ "stream_format": "flac" }))
            .expect_err("an unknown format was accepted");

        assert!(
            errors.iter().any(|error| error.pointer == "/stream_format"),
            "{errors:?}"
        );
    }

    #[test]
    fn an_unknown_key_is_refused() {
        assert!(account(&json!({ "bitrate": 192 })).is_err());
    }
}
