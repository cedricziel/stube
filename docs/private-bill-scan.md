# Find a bill by its printed words

Use a trusted Linux computer with Python 3.11 or newer, age, Tesseract and its English language data. On Debian, install `age` and the OCR packages `tesseract-ocr` and `tesseract-ocr-eng`. Run the commands from the Stube checkout. The terminal displays the scan text and matches, so use a private session.

Create a personal age key once, outside any synced or shared folder. Keep a second copy in a secure backup. **Losing the key makes the saved bills unreadable.** Use the same key for every scan and search.

```sh
umask 077
age-keygen -o ~/.stube-bills.key
```

1. Photograph one English bill upright in good light. Copy the JPEG or PNG (up to 20 MiB) to the computer. Keep it until you verify the download.
2. In Stube settings, create an app password for Files with read and write access. Use the displayed username and this password when prompted. Keep the password out of the command line.
3. Replace the server address and image path below. The server must have a trusted HTTPS certificate.

   ```sh
   python3 scripts/bill.py https://stube.example --key ~/.stube-bills.key --scan ~/Pictures/IMG_0142.jpg
   ```

4. Review the text recognized on the computer. Press Enter to accept the first line as supplier or type a correction. The printed text stays below the corrected supplier. If the words you need are missing, answer `no` and retake the photo. Confirm with `yes` and sign in to save both encrypted files to a new `Bill-…` folder in Home.
5. Find the bill later with the same account. Enter a printed phrase such as `meter service charge` at the prompt.

   ```sh
   python3 scripts/bill.py https://stube.example --key ~/.stube-bills.key --find
   ```

6. In Files → Home, open the matching folder and download `original.jpg.age` or `original.png.age`. In a private directory, use an unused output name to recover the exact original, including any location metadata. For PNG replace both `jpg` extensions with `png`. Repeat with `bill.txt.age` for the reviewed text.

   ```sh
   umask 077
   set -C
   age -d -i ~/.stube-bills.key ~/Downloads/original.jpg.age > recovered.jpg
   cmp ~/Pictures/IMG_0142.jpg recovered.jpg
   ```

   A successful `cmp` prints nothing. Discard partial output if decryption fails.

Search reads one transcript per bill over WebDAV and compares the words locally, ignoring case and line breaks. It skips missing transcripts. If a transcript cannot be decrypted, check the key and the named folder. Other readable matches still appear. Moving or renaming the folder or transcript takes it out of this search.

If a save is interrupted, check the last folder in Home before trying again. A retry creates a separate folder. Keep the local original and remove only incomplete copies you recognize.

The client encrypts both files before upload. Anyone who can already view Home can see folder and file names, sizes and times, and download ciphertext. Keep the key private. Files cannot index the printed words or preview the image. Revoke the app password in settings when finished.

## Find and export from the Files window

Open **Files → Upload → Private bills** in a folder. On a phone or a narrow window, every **Upload → Private bills** here is **More → Private bills**. Choose your dedicated, single-identity age key under **Bill key**. Use only a Stube installation you trust. Its page code can read the selected key. Never upload the key as a regular file.

Enter a printed phrase and choose **Find on this device**. Files reads encrypted transcripts in your Home and searches them locally. Choose **Export original** beside the supplier to download the decrypted photo, including any location metadata. Use a private download directory. Close the dialog when finished. A warning about incomplete results means a pair was missing or unreadable with that key.

## Import a scan from your device

In **Private bills**, choose your bill key and **Import scan**. Choose a clear, upright English JPEG or PNG and select **Recognize on this device**. The first run loads the bundled English reader from Stube. You can also enter the words yourself. Avoid a synced clipboard for sensitive text. Correct the words, choose **Review on this device**, and check the suggested supplier. **Confirm and save encrypted bill** sends the encrypted pair to a new folder in your private Home. A shared Home blocks filing. If a save stops partway through, inspect the reported folder before trying again. Each new save uses another folder.

## Start without a terminal

In a trusted browser, open **Files → Upload → Private bills → Create a bill key**. Check your download destination first. Use a private, unsynced directory, choose **Download new private key**, back it up separately and select it under **Bill key**. This creates a hybrid age identity. Older age programs may require an upgrade to read it. Continue using the same key for later scans.

## Check the workflow on a phone

In Hub, open **Files → Upload → Private bills** and select the dedicated key through the system picker. Import a synthetic scan, recognize it on this device, correct the supplier, save and find a printed phrase. Choose **Save encrypted original** and a private location. Hub saves the encrypted file through the native dialog.

For a readable photo, choose **Export decrypted original** where available. In the Apple share sheet choose **Save to Files**, select a private folder under **On My iPhone** or **On My iPad**, then save. The photo includes its original metadata, which may reveal your location. Other destinations may send it to an app or cloud service. Cancel to leave without saving. If the share sheet cannot open, retry. Hub reads the encrypted original again on each attempt. Devices without file sharing still offer encrypted save.

The Chromium touch-host test runs the built Files module, local recognition, supplier review and cancellation with a synthetic session. Reproduce with `make web` and `pnpm exec vitest run private-bills.test.ts`. Check the system picker and save dialog separately on Android and iOS, including cancellation, revoked access, an account switch and a byte comparison after decryption. Real-device verification of the decrypted share sheet remains open in [#1831](https://github.com/cedricziel/stube/issues/1831).

## API and MCP boundaries

Files uses `GET /api/files/v1/spaces`, guarded node lookup, `POST /api/files/v1/folders`, resumable `/api/v1/uploads`, `POST /api/files/v1/files`, folder children and file content reads. The corresponding `files_create_folder`, `files_write` (up to 3 MiB) and `files_list` operations can work with opaque names and encrypted data. Use `private_home_only` on creates and reuse an idempotency key only for the same operation. Local recognition, decryption and phrase matching require a trusted client. Do not send identities, photos, transcripts or search phrases to a model. Full cross-client proof remains open in [#1831](https://github.com/cedricziel/stube/issues/1831).

## Check an encrypted download through MCP

Keep your age key on your computer. Use a trusted local MCP client with Files read access to retrieve the encrypted copy. Never paste the key into a conversation or send it to an MCP tool.

1. Approve **Read file** for the client. Use `files_list` on the bill folder and keep the original’s global file ID and `blake3` value.
2. Up to 1 MiB, call `files_read` with that ID as `id`. Save the decoded `content_base64` or the exact UTF-8 bytes of `content`. Up to 4 MiB, use `resources/read` with the same ID as `uri` and decode the returned `blob` or save `text` as UTF-8. Preserve line endings. For larger files, download through Files.
3. On your computer, compare the output of `b3sum original.jpg.age` with the listed hash. This checks the encrypted copy. If the hashes differ, get a fresh listing and download again. Only decrypt locally after the hashes agree, then compare the recovered image with your original as above.
