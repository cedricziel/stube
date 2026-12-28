---
description: Picture previews and reading notes.
slug: file-previews
---

# Picture previews in Files

A folder in the web app shows a small preview in place of the icon for your pictures (JPEG, PNG, WebP, GIF, AVIF and HEIC), in the list and in the grid.

![The folder Summer trip as a grid: four pictures show a small preview, a note and a PDF keep their icon](images/files/previews.png)

A preview is made when a picture first comes into view, so the icon stays for a moment on new pictures. Some keep their icon: files in mounted folders, pictures the server cannot read or that are too large, and videos and documents.

Only people who can view a file see its preview. Share links show icons.

## Read a note

Open a Markdown file of up to 1 MiB to read it in Files. It shows as plain text: headings, links and HTML in the note appear as typed, and nothing in it runs. A larger note offers **Download** only.

<!-- contributors -->

The picture uses synthetic data. To render it again, run this from the repository root:

```sh
make web
GUIDE_SHOTS="$PWD/docs/images" \
  pnpm exec vitest run --project module-host-page-e2e guide-pictures
```

<!-- /contributors -->
