# Design

## Context

`astral_async_zip`'s stream writer writes each entry's central record from its own bookkeeping: sizes and offset as 0xFFFFFFFF with a ZIP64 extra field, always. A reader that checks the central directory strictly (`ditto`, Archive Utility) refuses it, one that only follows the local headers (`unzip`) does not. The mode bits are not exposed at all for streamed entries.

## Decisions

**Write the format ourselves, stored only.** About 300 lines: local header, data descriptor, central directory, end records. The crate already knows its entries are stored, its names are UTF-8 and its sizes before the first byte (the callers read a range of known length). CRC-32 comes from `crc32fast`, built optimised even in dev profiles because tests stream gigabytes.

**The caller's size decides the descriptor width.** A streamed entry's local header cannot hold its CRC, so a data descriptor follows the data. Its width (16 bytes with 32-bit sizes, 24 bytes with 64-bit sizes) must be chosen before the data, so `write_body` takes the size. A declared size of 4 GiB - 1 or more writes a wide entry (local sizes 0xFFFFFFFF, ZIP64 extra, version 45, 64-bit descriptor). A declared small size ends the stream with an error only when the body reaches 4 GiB - 1 bytes or more, the point where the 32-bit descriptor cannot hold it; a smaller excess is written with its real size, so the descriptor and central entry stay true. A declared wide size that turns out small is written as it is: the descriptor is 64-bit, the central entry has the real 32-bit sizes.

**ZIP64 per field.** The central entry sets a 32-bit field to 0xFFFFFFFF only if the value does not fit, and the ZIP64 extra field holds exactly those values in the order of the format. The end records follow the same rule: the ZIP64 end record and locator are written when the entry count reaches 0xFFFF or the directory size or offset reaches 0xFFFFFFFF, and the end of central directory record sets only the overflowing fields to their sentinel. The threshold is the specification's (a value equal to the sentinel needs ZIP64), not a conservative 2 GiB.

**Known content has no descriptor.** Folders, empty files and text (the skipped report) put CRC and size in the local header.

**Test by parsing.** An independent reader in `tests/support` parses the raw bytes (32-bit fields, extra fields, end records), and a sink that counts bytes and keeps only the first 8 KiB and last 16 KiB lets the boundary tests (4 GiB sizes, offsets past 4 GiB, 65,535 entries) run without disk. Real `unzip` and, on macOS, `ditto -x -k` extract an album-style and a folder-style archive and the bytes and permissions are compared.
