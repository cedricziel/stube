//! The chunks of a WebP file.

/// `bytes` without its EXIF and XMP chunks, or `None` when it is not a whole WebP file.
///
/// An encoder asked to strip metadata may still write it, so a preview is rebuilt from its
/// chunks before it is stored.
#[must_use]
pub fn without_metadata(bytes: &[u8]) -> Option<Vec<u8>> {
    let (length, rest) = bytes.strip_prefix(b"RIFF")?.split_first_chunk::<4>()?;
    let length = usize::try_from(u32::from_le_bytes(*length)).ok()?;
    let mut chunks = rest.get(..length)?.strip_prefix(b"WEBP")?;
    let mut kept = b"WEBP".to_vec();
    while !chunks.is_empty() {
        let (header, after) = chunks.split_first_chunk::<8>()?;
        let (name, size) = header.split_first_chunk::<4>()?;
        let size = usize::try_from(u32::from_le_bytes(size.try_into().ok()?)).ok()?;
        // A chunk of odd length is followed by a padding byte.
        let (data, next) = after.split_at_checked(size.checked_add(size % 2)?)?;
        chunks = next;
        if matches!(name, b"EXIF" | b"XMP ") {
            continue;
        }
        let start = kept.len();
        kept.extend_from_slice(header);
        kept.extend_from_slice(data);
        if name == b"VP8X" {
            // The flags that announce the two chunks dropped above.
            *kept.get_mut(start + 8)? &= !0x0c;
        }
    }
    let length = u32::try_from(kept.len()).ok()?;
    Some([&b"RIFF"[..], &length.to_le_bytes(), &kept].concat())
}

#[cfg(test)]
mod tests {
    use super::without_metadata;

    fn file(chunks: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
        let mut body = b"WEBP".to_vec();
        for (name, data) in chunks {
            body.extend_from_slice(*name);
            body.extend_from_slice(&u32::try_from(data.len()).unwrap_or_default().to_le_bytes());
            body.extend_from_slice(data);
            body.resize(body.len() + data.len() % 2, 0);
        }
        let length = u32::try_from(body.len()).unwrap_or_default();
        [&b"RIFF"[..], &length.to_le_bytes(), &body].concat()
    }

    /// A canvas header with `flags`, 4 by 3.
    fn canvas(flags: u8) -> [u8; 10] {
        [flags, 0, 0, 0, 3, 0, 0, 2, 0, 0]
    }

    #[test]
    fn exif_and_xmp_are_dropped_and_no_longer_announced() {
        // ICC (0x20), alpha (0x10), EXIF (0x08) and XMP (0x04).
        let (before, after) = (canvas(0x3c), canvas(0x30));
        let tagged = file(&[
            (b"VP8X", &before),
            (b"ICCP", b"icc"),
            (b"VP8 ", b"picture"),
            (b"EXIF", b"where it was taken"),
            (b"XMP ", b"<x/>!"),
        ]);
        let plain = file(&[(b"VP8X", &after), (b"ICCP", b"icc"), (b"VP8 ", b"picture")]);
        assert_eq!(without_metadata(&tagged), Some(plain.clone()));
        assert_eq!(without_metadata(&plain), Some(plain));
    }

    #[test]
    fn bytes_after_the_file_are_dropped() {
        let plain = file(&[(b"VP8 ", b"picture!")]);
        let trailed = [&plain[..], b"where it was taken"].concat();
        assert_eq!(without_metadata(&trailed), Some(plain));
    }

    #[test]
    fn anything_but_a_whole_webp_is_refused() {
        let whole = file(&[(b"VP8 ", b"picture!")]);
        assert_eq!(without_metadata(&whole[..whole.len() - 1]), None);
        assert_eq!(without_metadata(b"GIF89a"), None);
        let mut overrun = whole;
        overrun[16] = 200;
        assert_eq!(without_metadata(&overrun), None);
    }
}
