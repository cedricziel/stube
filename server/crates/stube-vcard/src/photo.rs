//! The picture inside a card. One that is only an address is never fetched.
use crate::{Card, MAX_PHOTO_BYTES};
use base64::{Engine as _, alphabet, engine::general_purpose};
use stube_content_lines::Line;

/// The bytes of a picture that a browser can show, named by what they are.
#[derive(Clone, PartialEq, Eq)]
pub struct Photo {
    /// The decoded picture.
    pub bytes: Vec<u8>,
    /// The media type of those bytes.
    pub media_type: &'static str,
}

impl std::fmt::Debug for Photo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Photo").finish_non_exhaustive()
    }
}

/// Programs leave out the padding, and cut a line where it has bits to spare.
const BASE64: general_purpose::GeneralPurpose = general_purpose::GeneralPurpose::new(
    &alphabet::STANDARD,
    general_purpose::GeneralPurposeConfig::new()
        .with_decode_padding_mode(base64::engine::DecodePaddingMode::Indifferent)
        .with_decode_allow_trailing_bits(true),
);

/// The type by the first bytes. What the card says about it does not count.
pub(crate) fn media_type(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', ..] => Some("image/png"),
        [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => Some("image/gif"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("image/webp"),
        _ => None,
    }
}

/// The base64 text of a photo that is in the card itself.
fn inline<'l>(line: &'l Line<'_>) -> Option<&'l str> {
    let value = line.value()?;
    let encoded = line.params().any(|(name, value)| {
        let is = |text: &str, wanted: &[&str]| wanted.iter().any(|w| w.eq_ignore_ascii_case(text));
        (is(name, &["ENCODING"]) && is(value, &["b", "base64"]))
            || (value.is_empty() && is(name, &["base64"]))
    });
    if encoded {
        return Some(value);
    }
    let (kind, data) = value.split_once(',')?;
    let kind = kind.to_ascii_lowercase();
    (kind.starts_with("data:") && kind.ends_with(";base64")).then_some(data)
}

/// Why a picture was not taken.
pub(crate) enum Unusable {
    TooLarge,
    /// Not base64, or not a picture that a browser can show.
    Unknown,
}

impl Photo {
    pub(crate) fn read(text: &str) -> Result<Self, Unusable> {
        // Before any work: base64 takes four characters for three bytes.
        if text.len() > MAX_PHOTO_BYTES / 3 * 4 + 4 {
            return Err(Unusable::TooLarge);
        }
        let bytes = BASE64.decode(text).map_err(|_| Unusable::Unknown)?;
        if bytes.len() > MAX_PHOTO_BYTES {
            return Err(Unusable::TooLarge);
        }
        let media_type = media_type(&bytes).ok_or(Unusable::Unknown)?;
        Ok(Self { bytes, media_type })
    }

    /// What phones put behind `TYPE=` and the base64 text.
    pub(crate) fn written(&self) -> (String, String) {
        let kind = self.media_type.trim_start_matches("image/");
        (
            format!("TYPE={}", kind.to_ascii_uppercase()),
            general_purpose::STANDARD.encode(&self.bytes),
        )
    }
}

impl Card<'_> {
    /// The first picture in the card that a browser can show.
    #[must_use]
    pub fn photo(&self) -> Option<Photo> {
        self.named(&["PHOTO"]).find_map(|line| {
            let data: String = inline(line)?
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect();
            let bytes = BASE64.decode(data).ok()?;
            let media_type = media_type(&bytes)?;
            Some(Photo { bytes, media_type })
        })
    }

    /// Whether there is one, without decoding all of it.
    pub(crate) fn has_photo(&self) -> bool {
        self.named(&["PHOTO"]).any(|line| {
            let Some(data) = inline(line) else {
                return false;
            };
            let start: String = data
                .chars()
                .filter(|c| !c.is_whitespace())
                .take(24)
                .collect();
            BASE64
                .decode(start)
                .is_ok_and(|bytes| media_type(&bytes).is_some())
        })
    }
}
