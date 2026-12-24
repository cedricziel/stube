# Find a bill by its printed words

Use a trusted Linux computer with Python 3.11 or newer, Tesseract and its English language data. On Debian, the OCR packages are `tesseract-ocr` and `tesseract-ocr-eng`. Run the commands from the Stube checkout. The terminal displays the scan text and matches, so use a private session.

1. Photograph one English bill upright in good light. Copy the JPEG or PNG (up to 20 MiB) to the computer. Keep it until you verify the download.
2. In Stube settings, create an app password for Files with read and write access. Use the displayed username and this password when prompted. Keep the password out of the command line.
3. Replace the server address and image path below. The server must have a trusted HTTPS certificate.

   ```sh
   python3 scripts/bill.py https://stube.example --scan ~/Pictures/IMG_0142.jpg
   ```

4. Review the text recognized on the computer. Press Enter to accept the first line as supplier or type a correction. The printed text stays below the corrected supplier. If the words you need are missing, answer `no` and retake the photo. Confirm with `yes` and sign in to save both files to a new `Bill-…` folder in Home.
5. Find the bill later with the same account. Enter a printed phrase such as `meter service charge` at the prompt.

   ```sh
   python3 scripts/bill.py https://stube.example --find
   ```

6. In Files → Home, open the matching folder and download `original.jpg` or `original.png`. The image retains its original bytes, including any location metadata. Download `bill.txt` for the reviewed text.

Search reads one transcript per bill over WebDAV and compares the words locally, ignoring case and line breaks. It skips missing transcripts. Moving or renaming the folder or transcript takes it out of this search.

If a save is interrupted, check the last folder in Home before trying again. A retry creates a separate folder. Keep the local original and remove only incomplete copies you recognize.

The folder starts private under normal Home permissions. Sharing it exposes both files. Ordinary Files indexing, Photos processing, household exports and Home handover on leaving a household still apply. Revoke the app password in settings when finished.
