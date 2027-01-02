//! The ground under a picture with transparent parts: JPEG has no transparency, and the
//! screens that show a photo are light or dark.

/// The colour put under the transparent parts of every size and format of one photo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Ground {
    White,
    Black,
}

impl Ground {
    /// The ground a photo needs, by the placeholder made from its thumbnail: white under a mostly
    /// dark drawing, black under a mostly light one, and none for an opaque photo.
    ///
    /// The colour of a placeholder counts only what is drawn, so thin lines decide as well as
    /// large areas do. The web client weighs the original by the same rule.
    pub(super) fn under(placeholder: &[u8]) -> Option<Self> {
        let transparent = placeholder.get(2)? & 0x80 != 0;
        if !transparent {
            return None;
        }
        let (red, green, blue, _) = thumbhash::thumb_hash_to_average_rgba(placeholder).ok()?;
        let light = 0.2126 * red + 0.7152 * green + 0.0722 * blue;
        Some(if light <= 0.5 {
            Self::White
        } else {
            Self::Black
        })
    }

    /// The value of each colour channel.
    pub(super) fn level(self) -> &'static str {
        match self {
            Self::White => "255",
            Self::Black => "0",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Ground;

    /// The placeholder of a 100 × 75 picture with one line, two pixels high, on `behind`.
    fn placeholder(line: [u8; 4], behind: [u8; 4]) -> Vec<u8> {
        let pixels: Vec<u8> = (0..75)
            .flat_map(|y| [if y / 2 == 20 { line } else { behind }; 100])
            .flatten()
            .collect();
        thumbhash::rgba_to_thumb_hash(100, 75, &pixels)
    }

    #[test]
    fn a_thin_drawing_gets_the_ground_it_stands_out_from() {
        for (line, ground) in [
            ([0, 0, 0, 255], Ground::White),
            ([40, 60, 220, 255], Ground::White),
            ([110, 110, 110, 255], Ground::White),
            ([255, 255, 255, 255], Ground::Black),
            ([255, 220, 0, 255], Ground::Black),
            ([0, 200, 0, 255], Ground::Black),
        ] {
            for behind in [[0, 0, 0, 0], [255, 255, 255, 0]] {
                assert_eq!(
                    Ground::under(&placeholder(line, behind)),
                    Some(ground),
                    "{line:?} on {behind:?}"
                );
            }
        }
    }

    #[test]
    fn a_picture_with_nothing_drawn_still_gets_a_ground() {
        let empty = placeholder([0; 4], [0; 4]);
        assert_eq!(Ground::under(&empty), Some(Ground::White));
    }

    #[test]
    fn an_opaque_photo_gets_no_ground() {
        let opaque = placeholder([0, 0, 0, 255], [255, 255, 255, 255]);
        assert_eq!(Ground::under(&opaque), None);
        assert_eq!(Ground::under(&[]), None);
    }
}
