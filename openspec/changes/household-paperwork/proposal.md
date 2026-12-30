# Proposal

## Why

A letter arrives on paper. Months later a member needs it and remembers the company, or a word on it, or roughly what it cost. Stube can already find a scanned PDF by its printed words. But a letter that was photographed with a phone is a picture with a number for a name, and nothing reads it. Nobody can say "this is from the water company, 84.20, November" and find it by that either ([#1831](https://github.com/cedricziel/stube/issues/1831), [#1613](https://github.com/cedricziel/stube/issues/1613)).

## What Changes

Who benefits: every member who keeps the household's bills, contracts and letters. The smallest usable outcome is group 1: photograph a letter, and find it by a word on it. The proof is one synthetic letter that is photographed, found, corrected and downloaded on the web and in Hub, and that another member cannot find.

- **Add paperwork:** a member photographs the pages of a letter, or picks pictures or a PDF. The pictures become one PDF in the folder they choose. The server reads it, as it reads every scan today.
- **What it is:** supplier, date and amount, written and corrected by hand, on any file. Search finds the file by them.
- **All paperwork in one place:** a list with those three, a filter by year, and a download of the list as a table.
- **Suggestions:** Stube proposes the three from the text it has already read. Nothing is saved until the person confirms.
- **Letters without details:** a filter in the list shows the letters that nobody described yet, so that they can be described one after the other.
- **Office documents:** word-processor files, spreadsheets and presentations are found by the words in them.

### What exists and stays

| Today | What it does | In this change |
| --- | --- | --- |
| Text of PDFs (`files-search-pdf-text`) | finds a PDF by its text layer | used as it is |
| Reading of scans (`files-search-scans`) | reads printed words on PDFs without text, on the server, and says whether it did. **Read scans** turns it off | used as it is |
| **Private bills** (`private-bill-scan`) | reads a picture on the device and stores it encrypted with a key that only the member has. The server never sees the words | stays as the choice for letters that not even the server may read. It is not merged and does not appear in the list |
| Pictures of letters | found by name only | become a PDF when they are added as paperwork |

## Core or module

Everything belongs to the Files module. The core gets no new part. One order changes in it: a search index that rebuilds itself lets the changes of people go first (`search-source-versions`).

## REST and MCP

| Method | Path | MCP |
| --- | --- | --- |
| GET | `/api/files/v1/nodes/{id}/paperwork` | `files_get_paperwork` |
| PUT | `/api/files/v1/nodes/{id}/paperwork` | `files_set_paperwork` |
| DELETE | `/api/files/v1/nodes/{id}/paperwork` | `files_remove_paperwork` |

The folder listing, `POST /nodes/stat` and `files_list` carry the saved values. The list of all paperwork is `GET /api/v1/search` and `core_search` with the facet `paperwork=yes`; `paperwork_details=none` keeps the letters without sender, date and amount. Adding a letter uses the uploads that exist, and an assistant adds a PDF with `files_write`. Making a PDF from pictures happens on the device and has no route.

Standards: PDF is ISO 32000, the date is ISO 8601, the currency ISO 4217, the table RFC 4180, and the routes follow RFC 9110 and RFC 9457. No standard exists for the three values of a bill that also fits a letter, so they are a small record of Files. Formats for electronic invoices are a non-goal.

## Non-goals

- Reading pictures that nobody added as paperwork, such as the camera roll.
- Any outside service, and any model. Suggestions are fixed rules on the server.
- Saving a suggestion without a person, and sorting letters into folders by themselves.
- Handwriting, categories, due dates, reminders, payments, sums and tax reports. Reminders are [#1616](https://github.com/cedricziel/stube/issues/1616).
- Reading electronic invoices, e-mail intake and finding duplicates.
- Straightening the perspective of a photo. A phone's own scanner does it, and its PDF can be added.
- Changing **Private bills**.

## Capabilities

### New Capabilities

- `household-paperwork`: adding, reading, describing, finding and taking out letters and bills.

### Modified Capabilities

None archived. The groups amend open changes in their pull request: `files-search-scans` (group 4: suggestions are derived from the stored text) and `files-search-pdf-text` (group 5 does its open task 3.1), and `search-source-versions` (group 6: a rebuild gives way).

## Impact

Files web and server (one migration), Hub's iOS project (the reason for the camera), and the guides. No new program in the server image: the reader for office documents comes from `files-open-known-types`.
