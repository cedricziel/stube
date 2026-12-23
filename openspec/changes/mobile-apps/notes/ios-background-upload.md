# iPhone background upload: spike note (task 13.1, amendment A34)

Status of this note: written with slice A, before the transfer slice. It answers three questions: does our own background `URLSession` do what D8 needs, what happens to an expired token, and is PhotoKit's own background upload the better road.

## 1. What ran

`ios/Runner/BackgroundUploader.swift` is a background `URLSession` of our own: one chunk file per task, a `PATCH` with the headers the Dart uploader gives it, a journal of one small file per chunk and per result, and nothing that decides what a result means. `ios/RunnerTests/BackgroundUploaderTests.swift` (7 tests; the snake_case names of task 13.1 are these Swift tests: `background_patch_upload_sends_upload_offset`, `a_401_keeps_the_chunk_and_the_same_chunk_goes_again_with_a_fresh_token`, `a_relaunch_reads_the_journal_before_anything_else`, `session_flags_mirror_the_policy`) runs it against a loopback HTTP server on the simulator, through a real `URLSessionConfiguration.background`:

| Test | Shows |
| --- | --- |
| `backgroundPatchUploadSendsUploadOffset` | method `PATCH`, `Upload-Offset: 8388608`, `Upload-Complete`, `Content-Type`, `Authorization` and the exact chunk bytes arrive; the result is `accepted(offset:)` |
| `a401KeepsTheChunkAndTheSameChunkGoesAgainWithAFreshToken` | a `401` is recorded as `authStale`; the chunk file and the journal entry are still there; `resubmit` sends the same bytes with a new header and ends `accepted`; `acknowledge` deletes the file |
| `theJournalNeverHoldsTheToken` | no journal file contains the `Authorization` value, even when the chunk given to `submit` carried one |
| `aRelaunchReadsTheJournalBeforeAnythingElse` | a new uploader over the same folder lists the earlier result with no network |
| `sessionFlagsMirrorThePolicy` | `allowsCellularAccess`, `allowsExpensiveNetworkAccess`, `allowsConstrainedNetworkAccess`, `isDiscretionary`, `sessionSendsLaunchEvents` follow the policy |
| `anAnswerIsReadAsTheAppDecidesByIt` | `2xx` accepted (with the offset), `401` stale, other `4xx` refused, `408`/`429`/`5xx` retry later with `Retry-After`, `URLError` network or cancelled |

Run: `xcodebuild test -project Runner.xcodeproj -scheme Runner -destination 'platform=iOS Simulator,name=iPhone 18 Pro' -only-testing:RunnerTests CODE_SIGNING_ALLOWED=NO` from `clients/apps/photos/ios`.

**Not shown.** Only iOS 27.2 simulator runtimes exist on the machine, so 17.4 and 26.x were not run (task 13.1 asks for both). A simulator's `nsurlsessiond` ran the tasks, but nothing here shows what a phone does with a task while the app is terminated, in Low Power Mode, or after hours (design D8's "the queue drains over hours"). That needs a device.

## 2. The token after hours

The access token lives ten minutes (D3). A task the system starts late carries the `Authorization` header it was made with, and a background session cannot run our code to change a header before a request leaves. Three facts follow:

1. **Make tasks late.** One chunk is one task and the next is submitted only after the previous result is recorded, in the relaunch the completion causes, with a token fetched just then. A task is only stale if the system itself waits more than ten minutes between creating and sending it (`waitsForConnectivity`, discretionary scheduling, no Wi-Fi).
2. **A `401` is an expected result, not a failure.** The journal records `authStale`; the chunk file stays. The app (Dart, in the relaunch's engine) refreshes through `TokenManager` under its existing lock, asks the server where the upload stands (`HEAD`), and calls `resubmit` with the new header. Nothing asks the person. A refresh that ends `invalid_grant` is the existing `auth` pause (D3), and the chunk file stays until the person signs in again or the item is discarded.
3. **The cost of a stale chunk** is at most one chunk sent for nothing (the chunk size is the server's `max-append-size`, 8 MiB by default). Whether `stube-blobs` answers `401` before it reads the body is not checked here.

The Keychain item is `AfterFirstUnlockThisDeviceOnly` (D3), so the refresh works with the phone locked after the first unlock.

## 3. PhotoKit's own background upload (iOS 26.1 and later) against ours

Sources: the SDK headers `Photos.framework/Headers/PHAssetResourceUploadJob*.h`, `PHPhotoLibrary.h` and the module interface of Xcode 27.3, and Apple's guide [Uploading asset resources in the background](https://developer.apple.com/documentation/photokit/uploading-asset-resources-in-the-background). I could not read the two forum threads the orchestrator named (815316, 822256: the fetch was refused with `429`), so the remark that scheduling is uncertain rests on the guide's own wording ("the system waits for ideal conditions") and not on those threads.

How it works: the app ships an app extension (extension point `com.apple.photos.background-upload`, Info key `BackgroundUploadURLBase`). The host app enables it (`setUploadJobExtensionEnabled` on 26.1 to 26.x; deprecated on 27 for `enableUploadJobExtensionWithOptions` and `PHBackgroundResourceUploadJobExtension`, `processJobs()`/`willTerminate()`). The system calls the extension when conditions allow; the extension creates one `PHAssetResourceUploadJob` per `PHAssetResource` with a destination `URLRequest`; the system downloads iCloud originals itself, uploads, and records `succeeded` or `failed` (26.4: response headers and an error; sanitised). The app must hold full library access; there is a `jobLimit` of unacknowledged jobs.

| Question | PhotoKit upload job | Our background `URLSession` |
| --- | --- | --- |
| Does a new photo go up without the app being opened? | The system runs the extension itself, with its own scheduling and no app launch. | The system relaunches the app for `BGAppRefreshTask`/`BGProcessingTask` (it may not, for an app that is rarely opened), which scans, then hands chunks to the session. |
| iCloud originals | The system downloads them before upload, and a download-only job exists (26.4). | `photo_manager` downloads into a staging file before a chunk exists; the network rule is only checked before it starts (12.1b gap). |
| Wi-Fi-only control | `preventsExpensiveNetworkAccess` exists **only from iOS 27**; 26.1 to 26.x has no switch in the headers. | `allowsCellularAccess`, `allowsExpensiveNetworkAccess`, `allowsConstrainedNetworkAccess` from 17.4 on. |
| Token expiry | The destination `URLRequest`, header included, is fixed when the job is made; `retry(destination:)` lets a failed job carry a refreshed header once. The guide does not say what a `401` does. | A `401` is recorded and the same chunk is resent after a refresh (section 2), without a retry cap of one. |
| What the server needs | The whole resource in one request and the resumable-upload draft: an `OPTIONS` preflight (the server answers it) and a `104` informational response carrying `Location`. A `104` from `stube-blobs` is **not confirmed** (it implements draft interop version 11 and optional digests); it would be a server change. No hash is known before the upload (Stube's check-before-upload is lost), so a duplicate is uploaded and then stored once by the server. Linking in Files needs a second step the extension cannot do without our ledger. | Check, create, `PATCH` chunks, link, exactly as today, with the hash known first, so a duplicate never uploads. |
| Live Photo halves | One job per `PHAssetResource`: two jobs, matched back to one item by our own bookkeeping, in the extension. | Two ledger items today (12.1b), unchanged. |
| iOS 17.4 to 26.0 | Nothing. | Everything. |
| iOS 26.1 and later | Works only with **full** library access; limited access is out. | Works with limited access (selected items). |
| Cost to build | A second app target with its own signing and an extension that reads and writes our ledger from another process. | One Swift class and a Dart seam. |

**Recommendation: our own uploader, now.** It covers every iOS we support, keeps the hash-first flow and the existing ledger and token handling, and needs no server change. PhotoKit's upload is worth a second transport behind the same Dart uploader seam later, when three things hold: iOS 27 is common enough for the Wi-Fi switch, the server owner approves the `104`/whole-resource creation, and a device run shows that its scheduling beats `BGProcessingTask` for a rarely opened app. No server change is made for it without approval.
