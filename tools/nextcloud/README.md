# Try one Nextcloud folder in Files

## Choose a ZIP in the General app

Download one Nextcloud folder as a ZIP and save it on your device. In
General, open **Files → Upload → Preview Nextcloud folder → Choose ZIP**.
Select the saved ZIP in the document picker. Stay in Files for the preview,
copy and verification. Browsers without a folder picker also use this route.
Browsers with one offer **Choose ZIP** beside **Choose folder**.

Choose one top-level folder without links or encryption. The ZIP and its
unpacked contents each have a 64 MiB limit. The limit of 1,000 items includes
the root and implied folders. Check the snapshot against Nextcloud yourself.
Later remote edits are outside the preview. Use the ZIP that Nextcloud makes.
It records times in UTC, and Files reads them that way. To resume, choose the same ZIP
in the same app profile and follow the confirmation steps below. Clearing
app storage loses the progress record.

## Choose a synced folder in Files web

Make one Nextcloud folder available offline and let sync finish. In Files,
choose **Upload → Preview Nextcloud folder → Choose folder** and grant read
access. This action appears in browsers with a directory picker, such as
desktop Chromium over HTTPS. Review the counts and excluded paths. A skipped
folder excludes its contents. Hidden local files may be included. The
Nextcloud client's own journal and log files are excluded. The browser leaves
some names out without listing them, such as `desktop.ini`, `Thumbs.db` and
names with `:` or `?`. If the folder holds any, use a ZIP. Stube cannot see
what Nextcloud left out of the local folder or confirm available space.
Close the preview to discard it. Preview sends no data and needs no password.

## Confirm and verify either source

Check **Included items** and **Account and household**. Enter a fresh name
and select **Copy to private Home**. Files checks the local listing again,
creates a new folder and compares each uploaded file with its BLAKE3 digest
in Files. The receipt covers the entries observed during this copy. It cannot
certify hidden remote entries or later changes. Keep both versions.

Open **Progress by item** to see where each file stands, and **Excluded** for
what was left out. Choose **Stop** to pause. Use **Retry copy** after a disconnection. To resume
after closing Files, use the same private browser profile, Stube account and
household. Pick the original folder, enter the same destination, select
**Copy to private Home**, then **Resume copy**. Files compares the listing and
all file hashes before continuing. Leave the source unchanged. An unfinished
file may restart. If a create reply was lost, retry within 23 hours.

The browser stores a fingerprint, operation keys, creation times, hashes and
Stube item IDs until verification finishes. It saves no names, source handles,
file contents or passwords. **Forget progress** removes only this local record.
Clearing site data also loses recovery. Use a private browser profile with
site storage and Web Locks available. Allow time to read the whole folder
before copying.
If a folder was shared, stop and check its readers before starting again.
Earlier copies may be visible to them. Use a fresh name for a new trial.
Choose **Open in Files** after verification. Review exclusions separately.
To read directly from Nextcloud, use WebDAV below.

### Reproduce the app host trial

From the repository root, run `make web` and then
`pnpm exec vitest run clients/packages/stube_module/web/e2e/nextcloud.test.ts`.
This exercises the built Files module in the General host page in Chromium
with a synthetic ZIP and simulated API interruption. It covers reload,
reselection and verification. Native picker behavior and storage persistence
still need a device trial. Repeat the steps above with a disposable account,
close and reopen the app during the copy, then check the receipt and folder
contents. Keep the original ZIP.

## Copy from WebDAV

Use a private Linux account with Python 3.11 or newer and uv. Start with a
small folder that you can check yourself. Keep the originals in Nextcloud.
From this checkout, run `uv run tools/nextcloud/trial.py`.

1. Enter the full HTTPS WebDAV folder URL, for example
   `https://cloud.example/remote.php/dav/files/alex/Holiday/`. Enter your
   Nextcloud username and an app password. This trial uses only PROPFIND and GET.
2. Enter the Stube HTTPS origin and a personal access token for the intended
   household with `core:read`, `core:write`, `files:read` and `files:write`.
   Choose a new name such as **Holiday trial** in Home. The terminal hides both
   credentials. Never enter a password in the URL.
3. Check both accounts, the household ID, destination, entries and known bytes.
   Hidden entries cannot be counted. An unknown household limit means the
   account figure alone cannot tell you what fits. Press Enter to cancel.
4. Type **COPY** to start. An older server without the private creation guard
   cannot receive this trial. Existing names are never reused or replaced.
   Shares, links, ownership, previous saves and trash stay behind.
5. Read the receipt. Open the printed folder URL in Files. Check a picture,
   its modification time and an empty folder. Open the original in Nextcloud
   too. Missing dates, sizes or unreadable folders leave a partial result.
   A skipped folder excludes its whole subtree. Verification covers the
   observed source and Files listing at transfer time. Later changes are
   independent.

## Resume or forget

Run the same command with the same accounts, household, source URL and
destination name. Review the preview again and type **COPY**. The client
rechecks saved paths and content. If connectivity failed midway through a
file, it restarts that file. Verified files are read again for comparison
without reuploading. This can cost another download.

After a quota error, free space before retrying. If access changes, check
both sign-ins and sharing in Files. Earlier copies may now be visible.
If a creation reply was lost, use the same token. A replacement token may
have a different client ID, so Stube cannot reliably replay the operation.
Use a fresh private destination if the original destination was shared, the
source changed, or a creation reply remains uncertain after 23 hours.
Never remove other people's shares as part of this trial.

To discard progress, type **FORGET** at confirmation. That removes only the
local record. The private directory `~/.stube-trials` stores operation keys,
a preview digest, client and node IDs and hashes. Anyone using the same Linux account
can read these records. It stores neither credentials nor file contents.

## Rehearse without household data

From this directory run
`uv run --with defusedxml --with blake3 python -m unittest`.
The synthetic Holiday fixture disconnects partway through the second picture,
restarts from disk and verifies that the first picture was uploaded once.
It also exercises a lost reply, an inaccessible subtree and a newly shared
destination. No household servers or credentials are required.

For the same interruption with a disposable Stube database, run
`cargo test -p stube --test private_import resume_against_running_files -- --ignored --nocapture`
from the repository root with the usual test database setup and uv installed.
This fixture uses loopback HTTP only inside the test, reads synthetic DAV
responses and checks the resulting names and counts through MCP.
