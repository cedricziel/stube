## 1. Edit exported directions in a loaded Files window

- [ ] 1.1 Fail `edits_local_directions` and `keeps_denied_draft` in upload-window.test.ts. Open a local note and map offline, preserve the draft and upload only the edit on request. Document web and General steps.

## 2. Open a managed note directly

- [ ] 2.1 Fail `opens_managed_note` including denied reads. Load the selected note into the editor without leaving Files.

## 3. Preserve concurrent edits through MCP

- [ ] 3.1 Fail `write_renames_on_request` for MCP and REST collision, retry and denial. Keep fail as default and private writes protected.
- [ ] 3.2 Run focused checks, verify and applicable required CI. Record cross-client and device evidence and gaps.
