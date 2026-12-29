---
description: Picture previews and opening files in place.
slug: file-previews
---

# Pictures and previews in Files

A folder in the web app shows a small preview in place of the icon for your pictures (JPEG, PNG, WebP, GIF, AVIF and HEIC), in the list and in the grid.

![The folder Summer trip as a grid: four pictures, one of them from an iPhone, show a small preview, a note and a PDF keep their icon](images/files/previews.png)

A preview is made when a picture first comes into view, so the icon stays for a moment on new pictures. Some keep their icon: files in mounted folders, pictures the server cannot read or that are too large, and videos and documents.

Only people who can view a file see its preview. Share links show icons.

## Open a file

Open a file to look at it without saving it first. **Download** saves the original.

![An iPhone photo open in Files, with its name, its size and Download above it](images/files/open-photo.png)

| File | What you see |
| --- | --- |
| Photos and pictures, also HEIC from an iPhone | The picture. A HEIC photo opens in the size of its preview, up to 512 pixels; the first time it can take a moment. |
| CSV, JSON, YAML, code, logs, settings, calendar (ICS) and contact (VCF) files up to 1 MiB | The text as it is stored. Nothing in it runs. |
| Audio and video | A player. If the browser can't play the format, Files says so and offers the download. |
| PDF | The document in browsers that show PDFs. Stube Hub offers the download. |
| SVG, HTML, office documents, archives and other files | **Download** only. |

People who open a share link see common pictures, plain text, notes and recordings. They download everything else, HEIC photos included.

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
