# Preview one Nextcloud folder

On a computer with uv, run `uv run tools/nextcloud/trial.py` from the repository.
Enter the full HTTPS WebDAV URL of a folder, for example
`https://cloud.example/remote.php/dav/files/alex/Holiday/`, the account name and a
Nextcloud app password. Enter the Stube HTTPS origin and a personal access token
for the intended household. Secrets are prompted locally with echo off.

Review the two accounts, household ID, new Home folder name and every listed path.
The size is an estimate. A missing household quota leaves capacity uncertain.
Skipped folders include their entire subtree. This preview makes no changes.
Keep the originals in Nextcloud.

Run the synthetic tests from this directory with
`uv run --with defusedxml python -m unittest`.
