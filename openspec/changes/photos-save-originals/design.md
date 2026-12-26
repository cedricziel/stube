## Context

Hub and Photos share album contents. The existing single-item copy and device library actions serve other tasks. An album ZIP may be much larger than memory.

## Decisions

1. Add an authenticated album stream to OwnerAlbumContentsClient. Reuse generated PhotosApi and the cancellable transport. Accept only the issued relative path and a URL-safe token. Bind both requests to the current session, prevent redirects and reject any non-ZIP success. Ask for a fresh plan after expiry. The server rechecks visibility while streaming.
2. Keep the system picker behind the host's SaveDialog capability. Offer it in standalone Photos on iOS first. Confirm before transfer, keep original location data, show progress, and honor cancellation and changes of album or account. Use a private, uniquely scoped cache directory and a safe ZIP filename. Never offer an incomplete transfer. Clean up after the picker returns or the operation fails. A successful export means the picker accepted an archive. The archive can contain _stube-skipped.txt.
3. No schema, migrations, CloudEvents or changes to Module or ModuleCtx. Dart additions are additive. Originals stay readable outside Stube. No secrets in telemetry or UI.

## Risks / Trade-offs

The OS may need space for both scratch and destination. Treat write errors as failures. Once the system has accepted a copy, revocation cannot recall it. No device claim from a host test. Physical iPhone and iPad proof remains in #1833.

Group 3 snapshots the accepted Library selection. Submit only the explicit global IDs. If the server omits unreadable items at planning time, stop before fetching the ZIP so the person can refresh. The existing ZIP note covers omissions during streaming. A single item continues through the viewer.

## Hub on iPhone and iPad

Pass Hub’s existing system SaveDialog through PhotosSendCopyService on iOS only. Embedded Photos owns confirmation, staging, cancellation and session checks just as in standalone Photos. Android keeps Send copy. Keep the web bridge separate and never open a browser to save.

## Mac save panel

Hub on macOS keeps App Sandbox enabled. Both DebugProfile and Release add the app-wide entitlement `com.apple.security.files.user-selected.read-write`. It allows access to user-selected files throughout the app. Only the Photos export uses it here, for the single ZIP file explicitly confirmed in NSSavePanel. No directory grants, bookmarks, persistent destination paths or changes to offline sync, reconnect or Files.

Keep the chosen URL native. Stage a complete archive privately, reject unsafe destinations and recheck that the session and view remain current before publishing the file. Use an exclusive atomic rename to a new ZIP filename. A cancelled panel or failed write must leave existing files intact and release staging. An export already delivered to the user cannot be recalled.

Ship the release check in the same group as the panel. The existing installer verifier checks the signed app inside the exported package before upload. Require Boolean true for user-selected file read/write access there. Earlier revisions keep their existing verifier. No changes to signing assets or upload.
