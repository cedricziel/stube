//! The display size of a HEIF or AVIF image, read from its container without decoding it.
//!
//! A file without EXIF pixel-size tags (an export or edit by another tool, or one whose
//! metadata was removed) still says how big its primary item is: `ispe` gives the stored size,
//! and `clap` and `irot`, applied in the order the primary item lists them, give the size a
//! viewer shows. Only the `meta` box is read, from bytes the caller already holds, so nothing is
//! decoded and a hostile file costs no more than its own length.

/// The brands a `ftyp` box may name for an image this parser reads.
const BRANDS: [&[u8; 4]; 10] = [
    b"heic", b"heix", b"hevc", b"hevx", b"heim", b"heis", b"mif1", b"msf1", b"avif", b"avis",
];

/// The brands that say a file is a HEIF photo, and the ones that only add to that. A brand of
/// a video, an image sequence or AVIF is in neither.
const PHOTO: [&[u8; 4]; 6] = [b"heic", b"heix", b"heim", b"heis", b"mif1", b"mif2"];
const PHOTO_PROFILES: [&[u8; 4]; 8] = [
    b"miaf", b"MiHB", b"MiHA", b"MiHE", b"MiPr", b"tmap", b"unif", b"1pic",
];

/// Most properties read from one `ipco` box; real files hold a few dozen.
const MAX_PROPERTIES: usize = 4096;

/// The size of the primary image of `bytes` as it is displayed, in pixels, or `None` when the
/// bytes are not a HEIF image this parser understands, or the boxes are broken or cut short.
#[must_use]
pub fn display_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut brand_ok = false;
    let mut meta = None;
    for (kind, body) in Boxes::new(bytes) {
        match &kind {
            b"ftyp" => brand_ok = brand_ok || has_brand(body),
            b"meta" if meta.is_none() => meta = Some(body),
            _ => {}
        }
    }
    if !brand_ok {
        return None;
    }
    // `meta` is a full box: four bytes of version and flags come before its children.
    let children = meta?.get(4..)?;
    let mut primary = None;
    let mut properties: Option<&[u8]> = None;
    let mut associations = Vec::new();
    for (kind, body) in Boxes::new(children) {
        match &kind {
            b"pitm" => primary = Some(primary_item(body)?),
            b"iprp" => {
                for (kind, body) in Boxes::new(body) {
                    match &kind {
                        b"ipco" if properties.is_none() => properties = Some(body),
                        b"ipma" => associations.push(body),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    let primary = primary?;
    let properties: Vec<([u8; 4], &[u8])> = Boxes::new(properties?).take(MAX_PROPERTIES).collect();
    let mut size = None;
    for body in associations {
        for index in associated(body, primary)? {
            // Property indices count from one; zero names no property.
            let Some((kind, body)) = index.checked_sub(1).and_then(|at| properties.get(at)) else {
                continue;
            };
            match kind {
                b"ispe" => size = Some((be32(body, 4)?, be32(body, 8)?)),
                b"clap" => size = clean_aperture(body).or(size),
                b"irot" if body.first()? & 1 == 1 => size = size.map(|(w, h)| (h, w)),
                _ => {}
            }
        }
    }
    size.filter(|(width, height)| *width > 0 && *height > 0)
}

/// Whether `bytes` begin as a HEIC or HEIF photo and as nothing else: every brand the file names
/// is one of a still photo. A file that also names a brand this does not know is none.
#[must_use]
pub fn is_only_photo(bytes: &[u8]) -> bool {
    let Some((kind, body)) = Boxes::new(bytes).next() else {
        return false;
    };
    let (brands, rest) = body.as_chunks::<4>();
    // The second is the minor version.
    let named = || {
        let brands = brands.iter().enumerate();
        brands.filter(|(at, _)| *at != 1).map(|(_, brand)| brand)
    };
    kind == *b"ftyp"
        && rest.is_empty()
        && named().any(|brand| PHOTO.contains(&brand))
        && named().all(|brand| PHOTO.contains(&brand) || PHOTO_PROFILES.contains(&brand))
}

fn has_brand(body: &[u8]) -> bool {
    // Major brand, minor version, then the compatible brands.
    let (brands, _) = body.as_chunks::<4>();
    brands
        .iter()
        .enumerate()
        .any(|(at, brand)| at != 1 && BRANDS.contains(&brand))
}

fn primary_item(body: &[u8]) -> Option<u32> {
    match body.first()? {
        0 => Some(u32::from(u16::from_be_bytes(
            body.get(4..6)?.try_into().ok()?,
        ))),
        _ => be32(body, 4),
    }
}

/// The property indices an `ipma` box associates with `item`, in the order it lists them.
fn associated(body: &[u8], item: u32) -> Option<Vec<usize>> {
    let version = *body.first()?;
    let wide = body.get(3)? & 1 == 1;
    let count = be32(body, 4)?;
    let mut at = 8;
    let mut found = Vec::new();
    for _ in 0..count {
        let id = if version == 0 {
            let id = u32::from(u16::from_be_bytes(body.get(at..at + 2)?.try_into().ok()?));
            at += 2;
            id
        } else {
            let id = be32(body, at)?;
            at += 4;
            id
        };
        let listed = *body.get(at)?;
        at += 1;
        for _ in 0..listed {
            let index = if wide {
                let raw = u16::from_be_bytes(body.get(at..at + 2)?.try_into().ok()?);
                at += 2;
                usize::from(raw & 0x7fff)
            } else {
                let raw = *body.get(at)?;
                at += 1;
                usize::from(raw & 0x7f)
            };
            if id == item {
                found.push(index);
            }
        }
    }
    Some(found)
}

/// The size of a `clap` (clean aperture) box: its width and height as fractions.
fn clean_aperture(body: &[u8]) -> Option<(u32, u32)> {
    let width = fraction(be32(body, 0)?, be32(body, 4)?)?;
    let height = fraction(be32(body, 8)?, be32(body, 12)?)?;
    Some((width, height))
}

fn fraction(numerator: u32, denominator: u32) -> Option<u32> {
    numerator
        .checked_div(denominator)
        .filter(|value| *value > 0)
}

fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        bytes.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

/// The boxes laid end to end in a slice, as `(type, body)`. A box that is cut short or claims
/// less than its own header ends the walk, so a broken file yields what came before the break.
struct Boxes<'a> {
    rest: &'a [u8],
}

impl<'a> Boxes<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { rest: bytes }
    }
}

impl<'a> Iterator for Boxes<'a> {
    type Item = ([u8; 4], &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        let header = self.rest.get(..8)?;
        let size = u32::from_be_bytes(header[..4].try_into().ok()?);
        let kind: [u8; 4] = header[4..8].try_into().ok()?;
        let (start, end) = match size {
            0 => (8, self.rest.len()),
            1 => {
                let large = u64::from_be_bytes(self.rest.get(8..16)?.try_into().ok()?);
                (16, usize::try_from(large).ok()?)
            }
            _ => (8, usize::try_from(size).ok()?),
        };
        if end < start || end > self.rest.len() {
            self.rest = &[];
            return None;
        }
        let body = &self.rest[start..end];
        self.rest = &self.rest[end..];
        Some((kind, body))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed(kind: [u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = u32::try_from(body.len() + 8)
            .unwrap()
            .to_be_bytes()
            .to_vec();
        out.extend_from_slice(&kind);
        out.extend_from_slice(body);
        out
    }

    fn full(kind: [u8; 4], version: u8, flags: u32, body: &[u8]) -> Vec<u8> {
        let mut inner = vec![version];
        inner.extend_from_slice(&flags.to_be_bytes()[1..]);
        inner.extend_from_slice(body);
        boxed(kind, &inner)
    }

    fn ispe(width: u32, height: u32) -> Vec<u8> {
        let mut body = width.to_be_bytes().to_vec();
        body.extend_from_slice(&height.to_be_bytes());
        full(*b"ispe", 0, 0, &body)
    }

    fn irot(quarter_turns: u8) -> Vec<u8> {
        boxed(*b"irot", &[quarter_turns])
    }

    fn clap(width: u32, height: u32) -> Vec<u8> {
        let mut body = Vec::new();
        for (numerator, denominator) in [(width, 1_u32), (height, 1), (0, 1), (0, 1)] {
            body.extend_from_slice(&numerator.to_be_bytes());
            body.extend_from_slice(&denominator.to_be_bytes());
        }
        boxed(*b"clap", &body)
    }

    /// An image whose `ipco` holds `properties` and whose `ipma` is `(item, [indices])`.
    fn heif(
        brand: [u8; 4],
        primary: u16,
        properties: &[Vec<u8>],
        links: &[(u16, &[u8])],
    ) -> Vec<u8> {
        let mut file = boxed(*b"ftyp", &[brand.as_slice(), &[0; 4], b"mif1"].concat());
        let ipco = boxed(*b"ipco", &properties.concat());
        let mut ipma_body = u32::try_from(links.len()).unwrap().to_be_bytes().to_vec();
        for (item, indices) in links {
            ipma_body.extend_from_slice(&item.to_be_bytes());
            ipma_body.push(u8::try_from(indices.len()).unwrap());
            ipma_body.extend_from_slice(indices);
        }
        let iprp = boxed(*b"iprp", &[ipco, full(*b"ipma", 0, 0, &ipma_body)].concat());
        let pitm = full(*b"pitm", 0, 0, &primary.to_be_bytes());
        file.extend(full(*b"meta", 0, 0, &[pitm, iprp].concat()));
        file.extend(boxed(*b"mdat", &[0; 32]));
        file
    }

    #[test]
    fn the_stored_size_of_the_primary_item_is_its_display_size() {
        let file = heif(*b"heic", 1, &[ispe(640, 480)], &[(1, &[1])]);

        assert_eq!(display_size(&file), Some((640, 480)));
    }

    #[test]
    fn a_quarter_turn_swaps_the_sides_and_a_half_turn_does_not() {
        for (turns, expected) in [
            (0, (640, 480)),
            (1, (480, 640)),
            (2, (640, 480)),
            (3, (480, 640)),
        ] {
            let file = heif(*b"heic", 1, &[ispe(640, 480), irot(turns)], &[(1, &[1, 2])]);

            assert_eq!(display_size(&file), Some(expected), "{turns} turns");
        }
    }

    #[test]
    fn a_clean_aperture_crops_before_the_rotation_turns() {
        let file = heif(
            *b"heic",
            1,
            &[ispe(4032, 3024), clap(4000, 3000), irot(1)],
            &[(1, &[1, 2, 3])],
        );

        assert_eq!(display_size(&file), Some((3000, 4000)));
    }

    #[test]
    fn a_grid_takes_the_size_of_the_grid_not_of_a_tile() {
        // An iPhone photo: item 1 is a grid of 512 px tiles (items 2 to 5), and the sizes of
        // the tiles come first in the property box.
        let file = heif(
            *b"heic",
            1,
            &[ispe(512, 512), ispe(1024, 1024), irot(1)],
            &[(2, &[1]), (3, &[1]), (4, &[1]), (5, &[1]), (1, &[2, 3])],
        );

        assert_eq!(display_size(&file), Some((1024, 1024)));
        let wide = heif(
            *b"heic",
            1,
            &[ispe(512, 512), ispe(4032, 3024), irot(1)],
            &[(2, &[1]), (1, &[2, 3])],
        );
        assert_eq!(display_size(&wide), Some((3024, 4032)));
    }

    #[test]
    fn a_second_item_with_another_size_does_not_decide() {
        let file = heif(
            *b"heic",
            2,
            &[ispe(100, 100), ispe(640, 480)],
            &[(1, &[1]), (2, &[2])],
        );

        assert_eq!(display_size(&file), Some((640, 480)));
    }

    #[test]
    fn avif_is_read_too() {
        let file = heif(*b"avif", 1, &[ispe(320, 200)], &[(1, &[1])]);

        assert_eq!(display_size(&file), Some((320, 200)));
    }

    #[test]
    fn a_file_that_is_not_an_image_container_has_no_size() {
        let mut movie = heif(*b"qt  ", 1, &[ispe(640, 480)], &[(1, &[1])]);
        movie[8..12].copy_from_slice(b"qt  ");
        movie[20..24].copy_from_slice(b"qt  ");
        for bytes in [
            movie.as_slice(),
            b"\xff\xd8\xff\xe0jpeg".as_slice(),
            b"".as_slice(),
        ] {
            assert_eq!(display_size(bytes), None);
        }
    }

    #[test]
    fn only_a_file_with_brands_of_a_photo_alone_is_only_a_photo() {
        let named = |brands: &[u8]| boxed(*b"ftyp", brands);
        for photo in [
            &b"heic\0\0\0\0mif1MiPrmiafMiHBheic"[..],
            b"heix\0\0\0\0mif1heixmiaf",
            b"heic\0\0\0\0mif1MiHBMiHEMiPrmiafheictmap",
            b"mif1\0\0\0\0heic",
        ] {
            assert!(is_only_photo(&named(photo)), "{photo:?}");
        }
        for other in [
            &b"heic\0\0\0\0mif1isom"[..],
            b"isom\0\0\0\0mif1heic",
            b"qt  \0\0\0\0heic",
            b"heic\0\0\0\0msf1hevc",
            b"avif\0\0\0\0mif1miaf",
            b"heic\0\0\0\0else",
            b"heic\0\0\0\0mif1he",
            b"miaf\0\0\0\0miaf",
            // A minor version is no brand.
            b"miafheicmiaf",
            b"",
        ] {
            assert!(!is_only_photo(&named(other)), "{other:?}");
        }
        assert!(!is_only_photo(b"%PDF-1.7"));
        // Not the first box, and one cut short.
        let photo = named(b"heic\0\0\0\0mif1");
        assert!(!is_only_photo(
            &[boxed(*b"free", b""), photo.clone()].concat()
        ));
        assert!(!is_only_photo(&photo[..photo.len() - 4]));
    }

    #[test]
    fn broken_boxes_have_no_size_and_never_panic() {
        let file = heif(*b"heic", 1, &[ispe(640, 480), irot(1)], &[(1, &[1, 2])]);
        // Every prefix of a good file, as a download cut short or a damaged one.
        for length in 0..file.len() {
            let _ = display_size(&file[..length]);
        }
        // Every single byte of it replaced, as flipped bits and hostile sizes.
        for at in 0..file.len() {
            for byte in [0x00, 0x01, 0x7f, 0xff] {
                let mut damaged = file.clone();
                damaged[at] = byte;
                let _ = display_size(&damaged);
            }
        }
        assert_eq!(display_size(&file[..file.len() / 2]), None);
    }

    #[test]
    fn a_property_index_past_the_box_or_zero_is_ignored() {
        let file = heif(*b"heic", 1, &[ispe(640, 480)], &[(1, &[0, 1, 9])]);

        assert_eq!(display_size(&file), Some((640, 480)));
    }

    #[test]
    fn an_empty_size_is_no_size() {
        let file = heif(*b"heic", 1, &[ispe(0, 480)], &[(1, &[1])]);

        assert_eq!(display_size(&file), None);
    }

    #[test]
    fn a_missing_primary_item_has_no_size() {
        let file = heif(*b"heic", 7, &[ispe(640, 480)], &[(1, &[1])]);

        assert_eq!(display_size(&file), None);
    }

    #[test]
    fn a_sample_written_by_another_tool_has_its_size() {
        let sample = include_bytes!("../testdata/no-exif-size.heic");

        assert_eq!(display_size(sample), Some((640, 480)));
    }
}
