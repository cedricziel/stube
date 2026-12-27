# Proposal

## Why

A ZIP downloaded from Stube does not unpack properly on a Mac. Two flaws in the shared ZIP writer (`stube-zip-stream`) cause it, for album downloads in Photos and folder archives in Files alike:

1. Every entry is marked as made by Unix with mode 0, so `unzip` creates `----------` files and folders nobody can open without `chmod`.
2. Every central directory entry carries 0xFFFFFFFF sizes and a ZIP64 extra field, even for a 40 KB photo. `ditto -x -k` (Finder's Archive Utility) reads that as an unknown format, reports "Couldn't read pkzip signature" and extracts nothing.

Streaming itself is fine (a 2.25 GB album downloads in 31 s with flat memory and matching checksums); the bytes are right, the description of them is not.

## What Changes

- Regular files are 0644 and folders 0755 (with the DOS directory bit), set in the central directory.
- ZIP64 is used per field and only where a value needs it: a size of 4 GiB - 1 or more, an offset of 4 GiB - 1 or more, 65,535 entries or more. The version needed to extract is 45 where ZIP64 is used and 20 elsewhere.
- The writer is a small stored-only writer inside `stube-zip-stream` instead of the `astral_async_zip` stream writer, which always writes ZIP64 central entries. The dependency is not forked.
- `write_body` takes the size the caller knows (the length of the range it reads) and the writer chooses the data descriptor width from it. A body whose real length does not fit the width chosen fails the stream, which the client sees as a failed download, never as a wrong archive.

## Capabilities

### New Capabilities

- `zip-archives`: what every ZIP that Stube streams says about its entries.

## Impact

- **Who benefits:** everyone who downloads an album or a folder on a Mac, and anyone who unpacks with `unzip` on Linux.
- **Smallest outcome:** the downloaded ZIP double-clicks open in Finder and `unzip` leaves files the person can read.
- **Owner:** the `stube-zip-stream` helper crate; its two callers (`stube-photos`, `stube-files`) pass one more argument. No REST, MCP, SDK, migration or job change.
- **Not changed:** entry names, numbering, the skipped report, ordering, authorization, ranges and the stored (uncompressed) method.

## Non-goals

- Compression. Photos and videos do not compress, and a stored entry streams without buffering.
- Extracting archives larger than 4 GiB on a Mac as part of the checks (see tasks 3.2).
