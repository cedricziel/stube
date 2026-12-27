## Why

A member can ask an assistant to find a shared holiday album, yet must search again in Photos before saving it. Matching by title can open the wrong album. A member should be able to confirm the exact album in their own account, review it and save the originals without giving the assistant a download address.

## What Changes

- Propose a short-lived, private album suggestion in the Photos module. An approved assistant can suggest one accessible album. It cannot navigate, confirm or save.
- In web Photos or Hub on iPhone, iPad and Mac, the member chooses **Albums → Review from assistant**, checks the account, household and album, then chooses **Open album** or **Cancel**. Opening leaves the existing download action untouched.
- Prove with two same-named albums and synthetic originals. Only the confirmed album opens. Only a separate save produces the expected files. Denial, revocation and cancellation produce no unintended transfer.

## Capabilities

### New Capabilities
- `photos-album-handoff` covers requesting, reviewing and confirming one album across signed-in clients.

### Modified Capabilities

## Impact

Proposed REST operations are PUT and GET on `/api/photos/v1/album-handoff` (HTTP RFC 9110, RFC 9457 problems), paired with `photos_suggest_album` and `photos_get_album_suggestion`. Use existing MCP tools for discovery and existing REST downloads for ZIPs. No new share, public URL, automatic app launch, arbitrary selection transfer, background delivery, standalone Photos intent, generic host service or new scope. Existing MCP grants do not automatically approve new tools. This PR is planning only. Track implementation and cross-client evidence in #1833.
