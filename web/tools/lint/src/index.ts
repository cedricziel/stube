import css from "@eslint/css";
import type { ESLint, Linter } from "eslint";
import { generatedClient } from "./generated-client.ts";
import { GLOW_ALLOW_LIST, glowAllowList } from "./glow-allow-list.ts";
import { noLiteralColour } from "./no-literal-colour.ts";
import { noLiteralText } from "./no-literal-text.ts";

/** Every web UI tree: the shell, packages and module UIs. */
const WEB = ["web/**", "server/crates/*/web/**"];
/** Directories whose styles must use tokens (design D19, D20). */
const STYLED = ["web/shell/**", "web/packages/ui/**"];
/** What takes its texts from a catalogue; a package joins once it is translated. */
const TRANSLATED = [
  "web/shell/src/**",
  "web/packages/ui/src/**",
  "web/system/src",
  "web/system/src/settings",
  "web/system/src/settings/security",
  "web/system/src/admin",
  "server/crates/stube-calendar/web/src",
  "server/crates/stube-contacts/web/src",
  "server/crates/stube-music/web/src",
  "server/crates/stube-tables/web/src",
  "server/crates/stube-tasks/web/src",
].flatMap((dir) => [`${dir}/*.svelte`, `${dir}/*.ts`]);
/** The files of a module UI that is being translated; it moves to the list above once all are. */
const TRANSLATED_FILES = [
  "AssetLink.svelte",
  "Lazy.svelte",
  "Albums.svelte",
  "SharedAlbums.svelte",
  "NewAlbumDialog.svelte",
  "LeftBehindAlbums.svelte",
  "AlbumMenu.svelte",
  "album-actions.ts",
  "album-text.ts",
  "left-behind.ts",
  "AlbumDetail.svelte",
  "AlbumCover.svelte",
  "EditAlbumDialog.svelte",
  "LeaveAlbum.svelte",
  "ShareAlbum.svelte",
  "leave.ts",
  "album-page-text.ts",
  "AlbumPhotos.svelte",
  "PhoneBackups.svelte",
  "ImportLibrary.svelte",
  "Uploads.svelte",
  "Mounted.svelte",
  "SharedLinks.svelte",
  "PhotoLink.svelte",
  "PhotoLinkBody.svelte",
  "upload-queue.ts",
  "upload-destination.ts",
  "library-import.ts",
  "library-export.ts",
  "library-source.ts",
  "library-receipt.ts",
  "AddToAlbum.svelte",
  "AlbumPicker.svelte",
  "AddPhotos.svelte",
  "AudienceNote.svelte",
  "AlbumReview.svelte",
  "add-text.ts",
  "album-photo-text.ts",
  "Viewer.svelte",
  "asset.ts",
  "download.ts",
  "selection.ts",
  "timeline.ts",
  "bulk.ts",
  "download.ts",
  "item-actions.ts",
  "timeline.ts",
  "PhotoTile.svelte",
  "DownloadButton.svelte",
  "SelectionBar.svelte",
  "Root.svelte",
  "MorePhotos.svelte",
  "NewCount.svelte",
  "PhotosNav.svelte",
  "PhotosSidebar.svelte",
  "empty-state.ts",
].map((file) => `server/crates/stube-photos/web/src/${file}`);
/** The same for Files and Notes, whose windows are translated one after the other. */
const TRANSLATED_IN_FILES = [
  "ActionSheet.svelte",
  "AddPaperwork.svelte",
  "App.svelte",
  "asking.svelte.ts",
  "AttachMount.svelte",
  "Bills.svelte",
  "CopyLink.svelte",
  "Details.svelte",
  "DescribeLetters.svelte",
  "document-text.ts",
  "DraftCopy.svelte",
  "export.ts",
  "file-actions.ts",
  "file-at.ts",
  "FolderDownload.svelte",
  "FolderExport.svelte",
  "FolderPicker.svelte",
  "format.ts",
  "ImportBill.svelte",
  "Items.svelte",
  "LeaveQuestion.svelte",
  "LetterView.svelte",
  "LinkView.svelte",
  "MountBanner.svelte",
  "Mounts.svelte",
  "mounts.ts",
  "MoveDialog.svelte",
  "moves.ts",
  "NameDialog.svelte",
  "note-follow.ts",
  "nextcloud-archive.ts",
  "NextcloudPreview.svelte",
  "NoteEditor.svelte",
  "note-save.ts",
  "note-tick.ts",
  "notes/**",
  "NoteTools.svelte",
  "NoteView.svelte",
  "Paperwork.svelte",
  "paperwork.ts",
  "paperwork-list.ts",
  "PaperworkFields.svelte",
  "PaperworkList.svelte",
  "PdfPage.svelte",
  "PdfView.svelte",
  "PlaceList.svelte",
  "places.ts",
  "private-copy.ts",
  "ReadScans.svelte",
  "RecentActivity.svelte",
  "Requests.svelte",
  "SavedText.svelte",
  "SaveToFiles.svelte",
  "SaveHistory.svelte",
  "search.ts",
  "SearchHeader.svelte",
  "SearchPane.svelte",
  "shared-column.ts",
  "SharedCell.svelte",
  "Sidebar.svelte",
  "SyncPairings.svelte",
  "SyncReport.svelte",
  "trash-restore.ts",
  "upload.ts",
  "Viewer.svelte",
  "write/coming.ts",
  "write/ComingLine.svelte",
  "write/live.ts",
  "write/menu.ts",
  "write/Writer.svelte",
].map((file) => `server/crates/stube-files/web/src/${file}`);
/**
 * The catalogues, the pages that open before the desktop or without an account, and what only
 * apps use, which is translated with the first of them.
 */
const UNTRANSLATED = [
  "web/shell/src/texts/**",
  "web/packages/ui/src/texts/**",
  "web/packages/ui/src/Collection.svelte",
  "web/shell/src/share/**",
  "web/shell/src/BootFailed.svelte",
  "web/shell/src/GuestPage.svelte",
  "web/shell/src/Submission.svelte",
];
const styleFiles = (dirs: string[]) =>
  dirs.flatMap((dir) => [`${dir}/*.svelte`, `${dir}/*.css`]);

const plugin: ESLint.Plugin = {
  meta: { name: "@stube/eslint-plugin" },
  rules: {
    "generated-client": generatedClient,
    "no-literal-colour": noLiteralColour,
    "no-literal-text": noLiteralText,
    "glow-allow-list": glowAllowList,
  },
};

/**
 * Token rules: no literal colours in shell and `@stube/ui` styles, and `--glow*` only in the
 * allow-listed directories of any web UI, in Svelte components and `.css` files. Texts of
 * translated packages come from their catalogue. API paths go through the generated client.
 */
const styles: Linter.Config[] = [
  {
    files: WEB.map((dir) => `${dir}/*.css`),
    plugins: { css },
    language: "css/css",
  },
  {
    files: styleFiles(WEB),
    plugins: { stube: plugin },
    rules: { "stube/glow-allow-list": "error" },
  },
  {
    files: styleFiles(STYLED),
    rules: { "stube/no-literal-colour": "error" },
  },
  {
    files: [...TRANSLATED, ...TRANSLATED_FILES, ...TRANSLATED_IN_FILES],
    ignores: UNTRANSLATED,
    plugins: { stube: plugin },
    rules: { "stube/no-literal-text": "error" },
  },
  {
    files: WEB.flatMap((dir) => [
      `${dir}/src/**/*.ts`,
      `${dir}/src/**/*.svelte`,
    ]),
    // Written by `make api-client`.
    ignores: ["web/packages/sdk/src/generated/**"],
    plugins: { stube: plugin },
    rules: { "stube/generated-client": "error" },
  },
  { files: GLOW_ALLOW_LIST, rules: { "stube/glow-allow-list": "off" } },
];

export default { ...plugin, configs: { styles } };
