//! The ranged adapter (music task 6.2, design D3): `std::io::Read + Seek` over the content
//! service, so a tag parser reads the head and tail of a file instead of the whole file.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use std::io::{Read as _, Seek as _, SeekFrom};

use common::{Files, grant, household, member, migrated, world};
use stube_music::ranged::{BLOCK_SIZE, RangedSource};
use stube_sdk::scope::TxScope;

/// A synthetic FLAC file: the stream info, a padding block of `padding` bytes, a picture
/// block, then the audio bytes a real file would carry.
fn flac(padding: usize) -> Vec<u8> {
    let picture = b"PICTURE-BLOCK";
    let mut file = b"fLaC".to_vec();
    file.extend([0x00, 0x00, 0x00, 34]);
    file.extend([0_u8; 34]);
    let length = u32::try_from(padding).unwrap();
    file.extend([
        0x01,
        u8::try_from((length >> 16) & 0xff).unwrap(),
        u8::try_from((length >> 8) & 0xff).unwrap(),
        u8::try_from(length & 0xff).unwrap(),
    ]);
    file.extend(std::iter::repeat_n(0_u8, padding));
    file.extend([0x86, 0x00, 0x00, u8::try_from(picture.len()).unwrap()]);
    file.extend(picture);
    file.extend([0_u8; 1024]);
    file
}

/// Walks FLAC's metadata blocks, reading block headers and skipping padding by seeking.
fn walk(mut source: RangedSource) -> (Vec<u8>, u32) {
    let mut magic = [0_u8; 4];
    source.read_exact(&mut magic).unwrap();
    assert_eq!(&magic, b"fLaC");
    let mut picture = Vec::new();
    loop {
        let mut header = [0_u8; 4];
        source.read_exact(&mut header).unwrap();
        let last = header[0] & 0x80 != 0;
        let kind = header[0] & 0x7f;
        let length = u32::from_be_bytes([0, header[1], header[2], header[3]]) as usize;
        if kind == 1 {
            source
                .seek(SeekFrom::Current(i64::try_from(length).unwrap()))
                .unwrap();
        } else {
            let mut data = vec![0_u8; length];
            source.read_exact(&mut data).unwrap();
            if kind == 6 {
                picture = data;
            }
        }
        if last {
            break;
        }
    }
    (picture, source.range_reads())
}

#[tokio::test(flavor = "multi_thread")]
async fn tag_parse_of_large_flac_reads_under_5_mib() {
    let test_db = migrated().await;
    let db = test_db.db();
    let h = household(db, "A").await;
    let alice = member(db, h, "owner").await;
    let files = Files::default();
    let file = files.managed(h, &flac(15 * 1024 * 1024));
    let world = world(db, &files);
    grant(db, h, &alice, &file).await;
    let scope = TxScope::from_principal(&alice).unwrap();
    let source = RangedSource::open(world.music.clone(), scope, file)
        .await
        .unwrap();

    let (picture, reads) = tokio::task::spawn_blocking(move || walk(source))
        .await
        .unwrap();

    assert_eq!(picture, b"PICTURE-BLOCK");
    assert!(reads <= 4, "the parse made {reads} range reads");
    assert!(
        files.served() < 5 * 1024 * 1024,
        "the parse fetched {} bytes",
        files.served()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn read_cap_exceeded_is_error() {
    let test_db = migrated().await;
    let db = test_db.db();
    let h = household(db, "A").await;
    let alice = member(db, h, "owner").await;
    let files = Files::default();
    // 80 blocks: more uncached blocks than one source may fetch.
    let blocks = usize::try_from(BLOCK_SIZE).unwrap();
    let file = files.managed(h, &vec![0_u8; 80 * blocks]);
    let world = world(db, &files);
    grant(db, h, &alice, &file).await;
    let scope = TxScope::from_principal(&alice).unwrap();
    let source = RangedSource::open(world.music.clone(), scope, file)
        .await
        .unwrap();

    let error = tokio::task::spawn_blocking(move || {
        let mut source = source;
        // The probe counted as the first read, so blocks 1 to 63 finish the budget and
        // block 64 is the first one refused.
        for block in 1..=63_u64 {
            source.seek(SeekFrom::Start(block * BLOCK_SIZE)).unwrap();
            let mut byte = [0_u8; 1];
            source.read_exact(&mut byte).unwrap();
        }
        assert_eq!(source.range_reads(), 64);
        source.seek(SeekFrom::Start(64 * BLOCK_SIZE)).unwrap();
        let mut byte = [0_u8; 1];
        source.read_exact(&mut byte)
    })
    .await
    .unwrap()
    .unwrap_err();

    assert_eq!(error.to_string(), "too many range reads");
}

#[tokio::test(flavor = "multi_thread")]
async fn large_read_crosses_block_boundaries() {
    let test_db = migrated().await;
    let db = test_db.db();
    let h = household(db, "A").await;
    let alice = member(db, h, "owner").await;
    let files = Files::default();
    let bytes: Vec<u8> = (0..20 * 1024 * 1024)
        .map(|i| u8::try_from(i % 251).unwrap())
        .collect();
    let file = files.managed(h, &bytes);
    let world = world(db, &files);
    grant(db, h, &alice, &file).await;
    let scope = TxScope::from_principal(&alice).unwrap();
    let source = RangedSource::open(world.music.clone(), scope, file)
        .await
        .unwrap();
    let start = BLOCK_SIZE - 10;

    let read = tokio::task::spawn_blocking(move || {
        let mut source = source;
        source.seek(SeekFrom::Start(start)).unwrap();
        let mut buf = vec![0_u8; 5 * 1024 * 1024];
        source.read_exact(&mut buf).unwrap();
        buf
    })
    .await
    .unwrap();

    let start = usize::try_from(start).unwrap();
    assert_eq!(read, bytes[start..start + read.len()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn etag_change_mid_read_is_rejected() {
    let test_db = migrated().await;
    let db = test_db.db();
    let h = household(db, "A").await;
    let alice = member(db, h, "owner").await;
    let files = Files::default();
    let bytes = vec![0_u8; usize::try_from(BLOCK_SIZE).unwrap() * 18];
    let file = files.versioned(h, &bytes, "first");
    let world = world(db, &files);
    grant(db, h, &alice, &file).await;
    let scope = TxScope::from_principal(&alice).unwrap();
    let mut source = RangedSource::open(world.music.clone(), scope, file.clone())
        .await
        .unwrap();

    files.replace_versioned(h, file.uuid(), &bytes, "second");
    let error = tokio::task::spawn_blocking(move || {
        source.seek(SeekFrom::Start(BLOCK_SIZE * 17)).unwrap();
        let mut byte = [0_u8; 1];
        source.read_exact(&mut byte)
    })
    .await
    .unwrap()
    .unwrap_err();

    assert_eq!(error.kind(), std::io::ErrorKind::Other);
    assert!(error.to_string().contains("changed during ranged read"));
}
