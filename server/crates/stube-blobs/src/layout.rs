//! The object layout under the backend root (design decision 2).

/// The layout version segment.
pub const VERSION: &str = "v1";

/// The README's key.
pub const README: &str = "v1/README.txt";

/// The README explaining the layout; the recovery recipe follows with the manifest.
pub const README_TEXT: &str = "\
Stube blob store, layout v1

Every file Stube stores is kept here unmodified: no compression, encryption or
framing. Each object is named by the BLAKE3 hash of its content.

  v1/README.txt                                this file
  v1/<household_id>/household.json             the household's id and name
  v1/<household_id>/manifest.jsonl             one JSON line per blob, with the
                                               paths that refer to it
  v1/<household_id>/<aa>/<bb>/<blake3>         the bytes; aa and bb are the first
                                               two byte pairs of the hash

Check an object with `b3sum <file>`: the printed hash equals its file name.
";

