## Why

Modules that copy large trees in a job must preserve references to already stored blobs without reading and staging every byte again. The current scoped reference API accepts only a `PutReceipt`, so a module has to re-ingest existing content to obtain one.

## What Changes

- Add a scoped API to attach a blob to a same-module target by proving that a same-module source object already references it.
- Permit the operation only in the source household's job or event transaction; the household remains responsible for the reference.
- Add the equivalent WIT method and bump the Rust module contract's minor version.

## Capabilities

### New Capabilities

- `blob-reference-transfer`: transfers an existing blob reference between objects owned by the same module without reading or writing blob bytes.

### Modified Capabilities

None.

## Impact

This is a core and SDK addition for the cross-cutting job and event concern of copying module-owned objects while preserving blob references. Files is the immediate consumer; the contract is available to every module. It changes `stube-sdk`, its WIT contract, and `stube-blobs`; there are no database migrations, REST endpoints or MCP tools. No external storage compatibility layer is added.

No IETF, W3C or other protocol standard fits this internal module contract operation.
