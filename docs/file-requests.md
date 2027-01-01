---
description: Collect files without showing the folder.
slug: file-requests
---

# Request files from guests

In Files, open a folder you can edit and share. Choose **Upload → File requests** (on a phone or a narrow window, **More → File requests**).
Choose how long the request stays open, then select **Create upload link**.
Copy the link before closing the dialog. Stube cannot show it again.

Anyone who has the link can send files until it expires or you revoke it.
Send it only to the intended guests. People who already have access to the
destination folder can see submissions, so choose a private folder for forms.

## Send a file

### In Hub on iPhone, iPad or Mac

Copy the HTTPS link. In signed-out Hub, go to **Find your Stube → Send a file as a guest → Paste request link**.
Check the full server address with the sender before choosing **Confirm server**.
Hub sends the private link to that server only after you confirm.

Check the folder ID with the sender if unsure. Tap **Choose file**, select one file up to 100 MB,
review its name and destination, then tap **Send file**. **Cancel** leaves without sending.
Wait for **File received**. If the receipt is missing, use **Retry send** before leaving
so Hub can reuse the same submission. If the request is unavailable, ask the sender for a fresh link.
Hub accepts requests without a password. Clear the private link from your clipboard when finished.

### In a browser

Open the link in a browser. Select **Choose photos or files**, pick one or several of up to
100 MB each (photos and short videos), then select **Send**. Keep the page open until
**Done, thank you** appears; leaving while it sends asks you first. To send more, choose **Add more**.
The link does not let you browse the folder or download a submission.
The page is in German when the browser is set to German, and in English otherwise.

![The upload page on a phone](guest-pages/upload-phone.png)

The picture shows a throwaway server with made-up data. To take it again, run the server as
the `verify` skill does, create an upload link and capture it in a headless browser at 390 × 844.

Each link takes up to 500 files and 500 MiB in total, at up to 60 files a minute and three
at once. When the link is busy, the page says **Continuing in a moment…** and carries on by
itself. When a link is full, create a new one.

If the connection drops, select **Send** again in the same page.
If the link does not work, open it again from the message or ask the sender for a new one.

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

## Photos from guests

An `.xmp` file from a guest gives its caption, date and place only to a photo sent through
the same link. It does not change your other photos. Create a link for each guest when
they should not change each other's details either.

## Music from guests

A song from a guest joins the album that its tags name, also when your own songs of that
album are in another folder. It adds itself to the list and changes nothing else about your
album or its artist.

A cover or an artist picture from a guest counts only for music sent through the same link.
Your own albums and artists keep their pictures. To use a cover that a guest sent, upload it
yourself in its place.
