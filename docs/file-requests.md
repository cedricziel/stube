# Request files from guests

In Files, open a folder you can edit and share. Choose **Upload → File requests** (on a phone or a narrow window, **More → File requests**).
Choose how long the request stays open, then select **Create upload link**.
Copy the link before closing the dialog. Stube cannot show it again.

Anyone who has the link can send files until it expires or you revoke it.
Send it only to the intended guests. People who already have access to the
destination folder can see submissions, so choose a private folder for forms.

## Send a file

Open the link in a browser. Choose one file up to 1 MiB and select **Send file**.
Wait for **File received**. To send another, choose **Send another file**.
The link does not let you browse the folder or download a submission.

Each link takes up to 500 files and 500 MiB in total, at up to 60 files a minute.
When a link is full, create a new one.

If the connection drops, retry in the same page with the same file selected.
If the request is unavailable, reopen the original link or ask the sender for a new one.

## Stop accepting files

Open **Upload → File requests** in any folder. Under **My active requests**,
find the destination, request reference and expiry. Choose **Revoke** beside that entry.
Revocation stops new submissions from that link, including from an open page.
It leaves received files in the destination folder.

An approved MCP app can also stop a request. Give it write access to Files and
the core account tools only if you trust it to make changes. Ask it to list
your active links with `core_list_my_links`, then use the matching link ID
with `core_revoke_share_link`. Check the ID before confirming. Revoking a link always
asks for confirmation, even when you allow unattended changes.
Keep the upload URL private. The app only needs the ID.
