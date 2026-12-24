# Try one Nextcloud folder in Files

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

If interrupted, keep the originals and inspect the partial folder before
starting another trial. This version requires a fresh destination each time.

## Rehearse without household data

From this directory run
`uv run --with defusedxml --with blake3 python -m unittest`.
