//! The display size and the EXIF of a HEIF or AVIF image, read from its container without
//! decoding it.
//!
//! A file without EXIF pixel-size tags (an export or edit by another tool, or one whose
//! metadata was removed) still says how big its primary item is: `ispe` gives the stored size,
//! and `clap` and `irot`, applied in the order the primary item lists them, give the size a
//! viewer shows. Only the `meta` box is read, from bytes the caller already holds, so nothing is
//! decoded and a hostile file costs no more than its own length.

use std::ops::Range;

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
    let children = meta(bytes)?;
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

/// The EXIF of `bytes`, from its TIFF header on, or `None` when the bytes are not a HEIF image
/// this parser understands, name no EXIF, or end before it does. What is returned always lies
/// inside the EXIF item; whether it is a TIFF is for its reader to say.
#[must_use]
pub fn exif(bytes: &[u8]) -> Option<&[u8]> {
    let Range { start, end } = exif_place(bytes)?;
    exif_in(bytes.get(usize::try_from(start).ok()?..usize::try_from(end).ok()?)?)
}

/// Where in its file the EXIF item of a HEIF image is, from the file's first `bytes`, which may
/// end before it. The file says so itself: nothing promises that it is that long.
#[must_use]
pub fn exif_place(bytes: &[u8]) -> Option<Range<u64>> {
    let children = || Some(Boxes::new(meta(bytes)?));
    let (_, items) = children()?.find(|(kind, _)| kind == b"iinf")?;
    let (_, places) = children()?.find(|(kind, _)| kind == b"iloc")?;
    let (start, length) = item_place(places, exif_item(items)?)?;
    Some(start..start.checked_add(length)?)
}

/// The EXIF in the bytes of an EXIF item, from its TIFF header on.
#[must_use]
pub fn exif_in(item: &[u8]) -> Option<&[u8]> {
    // ISO 23008-12 A.2.1: the distance from after these four bytes to the TIFF header.
    let (distance, data) = item.split_first_chunk::<4>()?;
    data.get(usize::try_from(u32::from_be_bytes(*distance)).ok()?..)
        .filter(|tiff| !tiff.is_empty())
}

/// The id of the first EXIF item an `iinf` box lists.
fn exif_item(body: &[u8]) -> Option<u32> {
    let entries = if *body.first()? == 0 { 6 } else { 8 };
    Boxes::new(body.get(entries..)?)
        .filter(|(kind, _)| kind == b"infe")
        .find_map(|(_, body)| {
            let (id, kind) = match body.first()? {
                2 => (
                    u32::from(u16::from_be_bytes(body.get(4..6)?.try_into().ok()?)),
                    body.get(8..12)?,
                ),
                3 => (be32(body, 4)?, body.get(10..14)?),
                _ => return None,
            };
            (kind == b"Exif").then_some(id)
        })
}

/// Where the `iloc` box says `item` starts in the file and how long it is. Only an item in one
/// piece and placed by file offset, which is how EXIF is written.
fn item_place(body: &[u8], item: u32) -> Option<(u64, u64)> {
    let version = *body.first()?;
    let wide = version >= 2;
    let mut rest = Fields(body.get(4..)?);
    let sizes = rest.number(2)?;
    let width = |shift: u32| usize::try_from((sizes >> shift) & 0xf).ok();
    let (offset_size, length_size, base_size) = (width(12)?, width(8)?, width(4)?);
    let index_size = if version == 0 { 0 } else { width(0)? };
    let id_size = if wide { 4 } else { 2 };
    for _ in 0..rest.number(id_size)? {
        let id = rest.number(id_size)?;
        let method = if version == 0 {
            0
        } else {
            rest.number(2)? & 0xf
        };
        let source = rest.number(2)?;
        let base = rest.number(base_size)?;
        let pieces = rest.number(2)?;
        if id == u64::from(item) {
            if (method, source, pieces) != (0, 0, 1) {
                return None;
            }
            rest.number(index_size)?;
            let start = base.checked_add(rest.number(offset_size)?)?;
            return Some((start, rest.number(length_size)?));
        }
        // In one step: pieces may take no bytes, and a file can claim 65 535 of them per item.
        let pieces = usize::try_from(pieces).ok()?;
        rest.skip(pieces.checked_mul(index_size + offset_size + length_size)?)?;
    }
    None
}

/// Big-endian numbers laid end to end.
struct Fields<'a>(&'a [u8]);

impl Fields<'_> {
    /// Steps over `size` bytes.
    fn skip(&mut self, size: usize) -> Option<()> {
        self.0 = self.0.get(size..)?;
        Some(())
    }

    /// The next number of `size` bytes, at most eight; one of no bytes is zero.
    fn number(&mut self, size: usize) -> Option<u64> {
        let (number, rest) = self.0.split_at_checked(size).filter(|_| size <= 8)?;
        self.0 = rest;
        Some(
            number
                .iter()
                .fold(0, |sum, byte| sum << 8 | u64::from(*byte)),
        )
    }
}

/// The boxes inside the `meta` box of a HEIF or AVIF image.
fn meta(bytes: &[u8]) -> Option<&[u8]> {
    let mut brand_ok = false;
    let mut meta = None;
    for (kind, body) in Boxes::new(bytes) {
        match &kind {
            b"ftyp" => brand_ok = brand_ok || has_brand(body),
            b"meta" if meta.is_none() => meta = Some(body),
            _ => {}
        }
    }
    // `meta` is a full box: four bytes of version and flags come before its children.
    meta.filter(|_| brand_ok)?.get(4..)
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

    /// An `iloc` of `version` that places item 7 at `place`, after an item in two pieces.
    fn iloc(version: u8, method: u16, place: (u64, u64)) -> Vec<u8> {
        let mut body = vec![0x88, if version == 0 { 0x40 } else { 0x44 }];
        let id = |id: u32| match version {
            0 | 1 => u16::try_from(id).unwrap().to_be_bytes().to_vec(),
            _ => id.to_be_bytes().to_vec(),
        };
        body.extend(id(2));
        for (item, pieces) in [(3, vec![(1, 1), (2, 2)]), (7, vec![place])] {
            body.extend(id(item));
            if version > 0 {
                body.extend(method.to_be_bytes());
            }
            body.extend([0, 0]);
            // The base offset, which counts towards each piece.
            body.extend(16_u32.to_be_bytes());
            body.extend(u16::try_from(pieces.len()).unwrap().to_be_bytes());
            for (offset, length) in pieces {
                if version > 0 {
                    body.extend([0; 4]);
                }
                body.extend(u64::to_be_bytes(offset));
                body.extend(u64::to_be_bytes(length));
            }
        }
        full(*b"iloc", version, 0, &body)
    }

    /// Offset and length for an item that is really at the first and as long as the second.
    type Place = fn(u64, u64) -> (u64, u64);

    /// A HEIF file whose item 7 is EXIF and holds `item`, with its `iloc` from `place`.
    fn with_exif(version: u8, item: &[u8], place: Place, method: u16) -> Vec<u8> {
        let infe = |id: u8, kind: &[u8; 4]| match version {
            0 | 1 => full(*b"infe", 2, 0, &[&[0, id, 0, 0], &kind[..], &[0]].concat()),
            _ => full(
                *b"infe",
                3,
                0,
                &[&[0, 0, 0, id, 0, 0], &kind[..], &[0]].concat(),
            ),
        };
        let entries = [infe(3, b"hvc1"), infe(7, b"Exif")].concat();
        let iinf = match version {
            0 | 1 => full(*b"iinf", 0, 0, &[&[0, 2], &entries[..]].concat()),
            _ => full(*b"iinf", 1, 0, &[&[0, 0, 0, 2], &entries[..]].concat()),
        };
        let build = |at: u64| {
            let iloc = iloc(
                version,
                method,
                place(at, u64::try_from(item.len()).unwrap()),
            );
            [
                boxed(*b"ftyp", b"heic\0\0\0\0mif1"),
                full(*b"meta", 0, 0, &[iinf.clone(), iloc].concat()),
                boxed(*b"mdat", item),
            ]
            .concat()
        };
        let at = build(0).len() - item.len();
        build(u64::try_from(at).unwrap() - 16)
    }

    #[test]
    fn exif_starts_where_its_item_says() {
        for version in 0..=2 {
            let found = |item: &[u8]| {
                let file = with_exif(version, item, |at, length| (at, length), 0);
                exif(&file).map(<[u8]>::to_vec)
            };
            assert_eq!(found(b"\0\0\0\x06Exif\0\0II*\0").unwrap(), b"II*\0");
            assert_eq!(found(b"\0\0\0\0II*\0").unwrap(), b"II*\0");
            for bad in [
                &b""[..],
                b"\0\0\0",
                b"\0\0\0\0",
                b"\0\0\0\x04II*\0",
                b"\xff\xff\xff\xffII*\0",
            ] {
                assert_eq!(found(bad), None, "{version} {bad:?}");
            }
        }
    }

    #[test]
    fn exif_that_is_not_in_the_file_is_none() {
        let item = b"\0\0\0\0II*\0";
        let places: [Place; 5] = [
            |at, length| (at, length + 1),
            |at, _| (at, 0),
            |at, _| (at, u64::MAX),
            |_, length| (u64::MAX, length),
            |_, length| (u64::MAX - 16, length),
        ];
        for version in 0..=2 {
            for place in places {
                assert_eq!(exif(&with_exif(version, item, place, 0)), None);
            }
        }
        // Placed inside another box or another item, which this does not follow.
        for method in [1, 2] {
            let file = with_exif(1, item, |at, length| (at, length), method);
            assert_eq!(exif(&file), None);
        }
        assert_eq!(exif(&heif(*b"heic", 1, &[], &[])), None);
    }

    #[test]
    fn broken_exif_boxes_never_panic() {
        for version in 0..=2 {
            let file = with_exif(version, b"\0\0\0\0II*\0", |at, length| (at, length), 0);
            for length in 0..file.len() {
                assert_eq!(exif(&file[..length]), None);
            }
            for at in 0..file.len() {
                for byte in [0x00, 0x01, 0x7f, 0xff] {
                    let mut damaged = file.clone();
                    damaged[at] = byte;
                    let _ = exif(&damaged);
                }
            }
        }
    }

    /// Without the bound this goes around 65 535 times for each of 400 000 items: for minutes.
    #[test]
    fn pieces_that_take_no_bytes_are_not_counted_out() {
        let item = [0, 0, 0, 3, 0, 0, 0, 0, 0xff, 0xff];
        let items: u32 = 400_000;
        let mut body = vec![0, 0];
        body.extend(items.to_be_bytes());
        body.extend(item.repeat(items as usize));
        let infe = full(*b"infe", 2, 0, b"\0\x07\0\0Exif\0");
        let meta = [
            full(*b"iinf", 0, 0, &[&[0, 1], &infe[..]].concat()),
            full(*b"iloc", 2, 0, &body),
        ]
        .concat();
        let file = [
            boxed(*b"ftyp", b"heic\0\0\0\0mif1"),
            full(*b"meta", 0, 0, &meta),
        ]
        .concat();
        let started = std::time::Instant::now();

        assert_eq!(exif(&file), None);

        assert!(started.elapsed() < std::time::Duration::from_secs(10));
    }

    #[test]
    fn a_sample_written_by_another_tool_has_its_size() {
        let sample = include_bytes!("../testdata/no-exif-size.heic");

        assert_eq!(display_size(sample), Some((640, 480)));
    }
}
