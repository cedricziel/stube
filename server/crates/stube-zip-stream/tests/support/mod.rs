//! A reader of ZIP structure written for these tests alone: it parses the bytes the way a strict
//! unpacker does and keeps the raw fields, so a test can say what is in the central directory
//! and not only what a tolerant library makes of it.

use std::collections::HashMap;

pub(crate) const CENTRAL: u32 = 0x0201_4b50;
pub(crate) const LOCAL: u32 = 0x0403_4b50;
pub(crate) const END: u32 = 0x0605_4b50;
pub(crate) const END64: u32 = 0x0606_4b50;
pub(crate) const LOCATOR64: u32 = 0x0706_4b50;
pub(crate) const DESCRIPTOR: u32 = 0x0807_4b50;

/// Bytes of an archive, possibly only its head and its tail when the middle is too big to keep.
pub(crate) struct Kept {
    pub(crate) length: u64,
    head: Vec<u8>,
    tail: Vec<u8>,
}

impl Kept {
    pub(crate) fn whole(bytes: Vec<u8>) -> Self {
        Self {
            length: bytes.len() as u64,
            head: bytes,
            tail: Vec::new(),
        }
    }

    pub(crate) fn ends(length: u64, head: Vec<u8>, tail: Vec<u8>) -> Self {
        Self { length, head, tail }
    }

    pub(crate) fn at(&self, offset: u64, count: usize) -> &[u8] {
        let end = offset + count as u64;
        assert!(end <= self.length, "read past the end of the archive");
        if end <= self.head.len() as u64 {
            return &self.head[offset as usize..end as usize];
        }
        let tail_start = self.length - self.tail.len() as u64;
        assert!(
            offset >= tail_start,
            "{offset}..{end} is in the part that was not kept"
        );
        &self.tail[(offset - tail_start) as usize..(end - tail_start) as usize]
    }

    pub(crate) fn u16(&self, offset: u64) -> u16 {
        u16::from_le_bytes(self.at(offset, 2).try_into().unwrap())
    }

    pub(crate) fn u32(&self, offset: u64) -> u32 {
        u32::from_le_bytes(self.at(offset, 4).try_into().unwrap())
    }

    pub(crate) fn u64(&self, offset: u64) -> u64 {
        u64::from_le_bytes(self.at(offset, 8).try_into().unwrap())
    }
}

/// One entry of the central directory, with the fields as they stand in the file.
#[derive(Debug)]
pub(crate) struct Entry {
    pub(crate) made_by: u16,
    pub(crate) needed: u16,
    pub(crate) flags: u16,
    pub(crate) method: u16,
    pub(crate) time: u16,
    pub(crate) date: u16,
    pub(crate) crc: u32,
    pub(crate) compressed32: u32,
    pub(crate) size32: u32,
    pub(crate) name: String,
    pub(crate) extra: Vec<u8>,
    pub(crate) external: u32,
    pub(crate) offset32: u32,
    /// The ZIP64 extra field's values, in the order the format gives them.
    pub(crate) zip64: Option<Vec<u64>>,
    /// The sizes and the offset after the ZIP64 field has been applied.
    pub(crate) compressed: u64,
    pub(crate) size: u64,
    pub(crate) offset: u64,
}

impl Entry {
    pub(crate) fn mode(&self) -> u32 {
        self.external >> 16
    }

    pub(crate) fn dos(&self) -> u32 {
        self.external & 0xFFFF
    }

    pub(crate) fn is_unix(&self) -> bool {
        self.made_by >> 8 == 3
    }
}

#[derive(Debug)]
pub(crate) struct End {
    pub(crate) total16: u16,
    pub(crate) size32: u32,
    pub(crate) offset32: u32,
    /// What the ZIP64 end record says, when there is one.
    pub(crate) zip64: Option<End64>,
    pub(crate) entries: u64,
    pub(crate) directory_size: u64,
    pub(crate) directory_offset: u64,
}

#[derive(Debug)]
pub(crate) struct End64 {
    pub(crate) made_by: u16,
    pub(crate) needed: u16,
    pub(crate) entries: u64,
    pub(crate) total: u64,
    pub(crate) size: u64,
    pub(crate) offset: u64,
}

#[derive(Debug)]
pub(crate) struct Parsed {
    pub(crate) end: End,
    pub(crate) entries: Vec<Entry>,
}

pub(crate) fn parse(kept: &Kept) -> Parsed {
    // The end record is the last 22 bytes, as no comment is written.
    let end_at = kept.length - 22;
    assert_eq!(kept.u32(end_at), END, "no end of central directory record");
    assert_eq!(kept.u16(end_at + 4), 0, "disk number");
    assert_eq!(kept.u16(end_at + 6), 0, "disk of the directory");
    assert_eq!(
        kept.u16(end_at + 8),
        kept.u16(end_at + 10),
        "entries on this disk and in total"
    );
    assert_eq!(kept.u16(end_at + 20), 0, "comment length");
    let mut end = End {
        total16: kept.u16(end_at + 10),
        size32: kept.u32(end_at + 12),
        offset32: kept.u32(end_at + 16),
        zip64: None,
        entries: 0,
        directory_size: 0,
        directory_offset: 0,
    };
    end.entries = u64::from(end.total16);
    end.directory_size = u64::from(end.size32);
    end.directory_offset = u64::from(end.offset32);
    if end_at >= 20 && kept.u32(end_at - 20) == LOCATOR64 {
        let at = kept.u64(end_at - 20 + 8);
        assert_eq!(
            kept.u32(at),
            END64,
            "the locator points at no ZIP64 end record"
        );
        assert_eq!(kept.u64(at + 4), 44, "size of the ZIP64 end record");
        let record = End64 {
            made_by: kept.u16(at + 12),
            needed: kept.u16(at + 14),
            entries: kept.u64(at + 24),
            total: kept.u64(at + 32),
            size: kept.u64(at + 40),
            offset: kept.u64(at + 48),
        };
        assert_eq!(kept.u32(end_at - 20 + 4), 0, "disk of the ZIP64 end record");
        assert_eq!(kept.u32(end_at - 20 + 16), 1, "number of disks");
        if end.total16 == 0xFFFF {
            end.entries = record.total;
        }
        if end.size32 == 0xFFFF_FFFF {
            end.directory_size = record.size;
        }
        if end.offset32 == 0xFFFF_FFFF {
            end.directory_offset = record.offset;
        }
        end.zip64 = Some(record);
    }
    let mut entries = Vec::new();
    let mut at = end.directory_offset;
    for _ in 0..end.entries {
        assert_eq!(kept.u32(at), CENTRAL, "central directory entry at {at}");
        let name_length = usize::from(kept.u16(at + 28));
        let extra_length = usize::from(kept.u16(at + 30));
        let comment_length = usize::from(kept.u16(at + 32));
        let mut entry = Entry {
            made_by: kept.u16(at + 4),
            needed: kept.u16(at + 6),
            flags: kept.u16(at + 8),
            method: kept.u16(at + 10),
            time: kept.u16(at + 12),
            date: kept.u16(at + 14),
            crc: kept.u32(at + 16),
            compressed32: kept.u32(at + 20),
            size32: kept.u32(at + 24),
            external: kept.u32(at + 38),
            offset32: kept.u32(at + 42),
            name: String::from_utf8(kept.at(at + 46, name_length).to_vec()).unwrap(),
            extra: kept.at(at + 46 + name_length as u64, extra_length).to_vec(),
            zip64: None,
            compressed: 0,
            size: 0,
            offset: 0,
        };
        entry.size = u64::from(entry.size32);
        entry.compressed = u64::from(entry.compressed32);
        entry.offset = u64::from(entry.offset32);
        let fields = extra_fields(&entry.extra);
        if let Some(data) = fields.get(&1) {
            let (chunks, rest) = data.as_chunks::<8>();
            assert_eq!(rest, [], "ZIP64 field ends in a part of a value");
            let mut values = chunks.iter().map(|chunk| u64::from_le_bytes(*chunk));
            let mut all = Vec::new();
            // In the order of the format: size, compressed size, offset, only where the 32-bit
            // field says to look.
            if entry.size32 == 0xFFFF_FFFF {
                entry.size = values.next().expect("ZIP64 size");
                all.push(entry.size);
            }
            if entry.compressed32 == 0xFFFF_FFFF {
                entry.compressed = values.next().expect("ZIP64 compressed size");
                all.push(entry.compressed);
            }
            if entry.offset32 == 0xFFFF_FFFF {
                entry.offset = values.next().expect("ZIP64 offset");
                all.push(entry.offset);
            }
            assert!(
                values.next().is_none(),
                "ZIP64 field holds more than it was asked for"
            );
            entry.zip64 = Some(all);
        }
        at += 46 + name_length as u64 + extra_length as u64 + comment_length as u64;
        entries.push(entry);
    }
    assert_eq!(
        at,
        end.directory_offset + end.directory_size,
        "the directory size says where the entries end"
    );
    Parsed { end, entries }
}

/// The extra fields by header id.
pub(crate) fn extra_fields(extra: &[u8]) -> HashMap<u16, Vec<u8>> {
    let mut fields = HashMap::new();
    let mut at = 0;
    while at < extra.len() {
        let id = u16::from_le_bytes(extra[at..at + 2].try_into().unwrap());
        let length = usize::from(u16::from_le_bytes(
            extra[at + 2..at + 4].try_into().unwrap(),
        ));
        fields.insert(id, extra[at + 4..at + 4 + length].to_vec());
        at += 4 + length;
    }
    assert_eq!(at, extra.len(), "an extra field runs past its end");
    fields
}

/// What the local header at `offset` says.
#[derive(Debug)]
pub(crate) struct Local {
    pub(crate) needed: u16,
    pub(crate) flags: u16,
    pub(crate) crc: u32,
    pub(crate) compressed32: u32,
    pub(crate) size32: u32,
    pub(crate) name: String,
    pub(crate) extra: Vec<u8>,
    /// Where the entry's data starts.
    pub(crate) data: u64,
}

pub(crate) fn local(kept: &Kept, offset: u64) -> Local {
    assert_eq!(kept.u32(offset), LOCAL, "local header at {offset}");
    let name_length = usize::from(kept.u16(offset + 26));
    let extra_length = usize::from(kept.u16(offset + 28));
    Local {
        needed: kept.u16(offset + 4),
        flags: kept.u16(offset + 6),
        crc: kept.u32(offset + 14),
        compressed32: kept.u32(offset + 18),
        size32: kept.u32(offset + 22),
        name: String::from_utf8(kept.at(offset + 30, name_length).to_vec()).unwrap(),
        extra: kept
            .at(offset + 30 + name_length as u64, extra_length)
            .to_vec(),
        data: offset + 30 + name_length as u64 + extra_length as u64,
    }
}
