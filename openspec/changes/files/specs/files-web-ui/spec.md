# Spec Delta: files-web-ui

## Purpose

Defines how the Files window behaves in the web desktop and in the mobile collapse: what it shows, how uploads by drag and drop work, how it is driven entirely by keyboard, how it opens files in other modules and how it shows a share link to a visitor. It relies on the client-architecture module UI contract and calls only the REST API defined by this change and the core.

## ADDED Requirements

### Requirement: Module bundle

Files SHALL ship one web UI bundle, embedded in the crate and served under `/ui/modules/files/<hash>.js`, that implements the client-architecture module UI contract (`mount(el, ctx) -> { unmount() }`), imports shared runtime only through the import map, never imports the shell, reads every visual value from design tokens, and reaches the server only through the context's API fetch.

#### Scenario: Two Files windows

- **WHEN** a user opens two Files windows on different folders
- **THEN** each window keeps its own folder, selection and history, and unmounting one leaves the other working

#### Scenario: Module disabled

- **WHEN** the household turned Files off
- **THEN** the shell's manifest lists no Files bundle and the bundle URL answers 404

### Requirement: Views

The Files window SHALL show a sidebar (Home, shared spaces, Shared with me, Trash, and Mounts for household admins), a breadcrumb bar, folder contents as a sortable list (name, modified, size) or a grid, a details panel (metadata, sharing, recent activity) and an upload queue, and SHALL render empty, loading, error and populated states. Errors SHALL be shown from the problem's `title` and `detail`, keyed by its `type`.

#### Scenario: Shared with me

- **WHEN** a user opens "Shared with me"
- **THEN** the view lists files and folders shared with the user, with the sharer's name when the recipient may see it and the sharer is a member, else "Shared with you", and opening one shows its contents

#### Scenario: The whole space of somebody else

- **WHEN** Robin shares their whole space and the recipient opens it, a folder in it, a search result from it or "Shared with me"
- **THEN** the space is called `Robin's files`, and a path starts with `Robin`; when the recipient may not see that name, both say `Shared files`

#### Scenario: Place list fails to load

- **WHEN** the Files window opens a place whose list module or data fails to load
- **THEN** it shows the error state with **Try again**, and retrying loads the place list once both are ready

#### Scenario: Navigation focuses a place list

- **WHEN** focus is in a folder list and the person navigates to Trash
- **THEN** once the Trash place list mounts, focus moves to its listbox

#### Scenario: Unavailable mount

- **WHEN** an attached mount is unavailable
- **THEN** its folder shows its last known contents with an "unavailable" banner, and admins see the held removals or root change with a confirm action

#### Scenario: Forbidden action

- **WHEN** a viewer tries to rename a file and the server answers `urn:stube:problem:forbidden`
- **THEN** the window shows the problem's title and keeps the old name

### Requirement: Restore items from the trash

The Trash list SHALL let a member select one or several items and restore them from a visible control and the shared item menu. On a computer, Ctrl, Cmd or Shift selects several items; touch restores one item at a time. The server decides permission. Restore uses default `rename` and shows the returned name and only a known location. A failed parent folder SHALL skip its selected descendants and keep them selected.

#### Scenario: Restore selected items visibly

- **WHEN** a member selects one or several trashed items and activates the visible **Restore** action
- **THEN** the items leave the trash and the window shows each returned name and only its known destination, including a renamed item, a fallback to the main folder, and an item whose parent is unknown with no location claim; a single item keeps the single-item wording, and only a batch where every item kept its name and returned to its previous folder shows the count

#### Scenario: Restore a selection from the keyboard menu

- **WHEN** a member selects two trashed items and presses Shift+F10 and chooses **Restore**
- **THEN** both are restored, the menu is named for two items, and focus returns to the list, or its container when the list is empty

#### Scenario: Long press on a selected row

- **WHEN** a member presses and holds a selected trashed item on a touch screen
- **THEN** the whole selection stays selected and the menu acts on all of it with the same authorized **Restore** action as right click and keyboard

#### Scenario: On-demand menu target with a slow check

- **WHEN** a member asks for the menu of an unselected trashed item and its permission check is slow
- **THEN** only that target is checked, the menu opens immediately with a disabled `Checking…` item, and the selection stays as it was
- **AND** it becomes **Restore** on true, a disabled singular or plural denial on false, a disabled `Some selected items can’t be restored.` for a mixed answer, or **Try again** after a failed check

#### Scenario: Menu closes before a slow answer

- **WHEN** a member closes the trash menu with Escape, an outside click or scrolling before its slow permission answer arrives
- **THEN** the menu stays closed when the answer arrives, and Escape returns keyboard focus to the list

#### Scenario: Hover and touch scroll

- **WHEN** a pointer moves across trash rows or a finger scrolls them without asking for the menu
- **THEN** no permission check is sent

#### Scenario: Denied restore

- **WHEN** the server answers 403 `urn:stube:problem:forbidden`
- **THEN** the item stays in the trash and the window shows a clear refusal

#### Scenario: Read-only destination

- **WHEN** the server answers 403 `urn:stube:problem:files:read-only`
- **THEN** the item stays in the trash and the window says the destination is read-only

#### Scenario: Item gone

- **WHEN** the server answers 404 `urn:stube:problem:not-found` because the item was purged or restored elsewhere
- **THEN** its row leaves the trash list and the window says it is not in the trash any more

#### Scenario: Taken name

- **WHEN** the server returns a renamed item
- **THEN** the window shows the returned name and the previous item of that name is unchanged

#### Scenario: Previous folder unavailable

- **WHEN** the server restores the item to the space's main folder instead of its original folder
- **THEN** the window says it returned to the main folder, without naming a guessed path

#### Scenario: Parent unknown

- **WHEN** the trashed item has no visible original parent
- **THEN** the window makes no claim about its destination folder

#### Scenario: Partial batch failure

- **WHEN** one restore in a selection succeeds and another is refused
- **THEN** the restored row leaves the list, the refused row stays selected, and both outcomes are reported

#### Scenario: Selected parent fails

- **WHEN** a selected parent folder fails to restore, including with 404, while its selected direct or indirect child and an independent item are selected
- **THEN** children are not sent to the root fallback and stay selected, the independent item continues, and the window says how many children could not be restored because their parent folder failed

#### Scenario: Last item leaves an empty trash

- **WHEN** the restored item was the last row
- **THEN** focus moves to the focusable trash container and no stale row remains

### Requirement: Bounded restore messages

Restore toasts SHALL stay within 500 UTF-16 code units. They SHALL keep every item sentence when it fits; on overflow they SHALL prioritize renamed, main-folder and unknown-parent results with ellipsized names that never split Unicode, summarize ordinary items, and count remaining omitted results while keeping a lone item's known destination. Combined error toasts SHALL use a bounded summary with explicit omitted failure counts and leave failed and skipped rows selected to retry.

#### Scenario: Long mixed batch

- **WHEN** restored item sentences exceed 500 UTF-16 units
- **THEN** the toast keeps renamed, main-folder and unknown-parent items first with ellipsized names and known destinations, summarizes ordinary items, and counts remaining omitted results

#### Scenario: Long single rename

- **WHEN** a single renamed item's sentence exceeds 500 UTF-16 units, including Unicode names
- **THEN** the toast stays within 500 units, ellipsizes whole Unicode characters, and keeps its known destination

#### Scenario: Small remaining slot

- **WHEN** a full item sentence will not fit and fewer than 120 UTF-16 units remain
- **THEN** that item and remaining items are counted as omitted instead of squeezing in an ellipsis-only name, while short full sentences that fit still show

#### Scenario: Combined errors

- **WHEN** gone, failed and skipped messages together exceed 500 UTF-16 units
- **THEN** the error toast is a bounded summary with explicit omitted failure counts and the failed and skipped rows stay selected for retry

### Requirement: Restore permission checks

The window SHALL check `delete` only for selected rows and intentional menu targets, never all rows, hover or scroll. It SHALL offer **Restore** only on yes. A false answer SHALL show `You can’t restore this item.` for one, `You can’t restore these items.` for all denied, or `Some selected items can’t be restored.` for a mixed selection, keeping rows. A failed check SHALL immediately offer **Try again** and ignore late failures after retry/unmount; a 429 check waits and retries before failing.

#### Scenario: Permission pending or false

- **WHEN** the permission check for the selected item is pending or answers false
- **THEN** no **Restore** action is offered before a true answer, and after false the selection area shows the denial message

#### Scenario: Failed permission check

- **WHEN** the permission check fails without an answer
- **THEN** no **Restore** action is offered and **Try again** repeats the check

#### Scenario: Known denied menu target

- **WHEN** the selected item is already known to lack `delete` before its menu is asked for
- **THEN** no application menu opens and the system menu is not suppressed

#### Scenario: Failed check beside a waiting lookup

- **WHEN** one selected row's permission lookup fails terminally while another selected row's lookup is still waiting, including on a 429 pause
- **THEN** **Try again** appears immediately in the selection or asked menu, retrying sends only the failed row's lookup, and the waiting row's later answer does not overwrite the retry result

#### Scenario: Mixed denied selection

- **WHEN** a member selects an allowed item and a denied item
- **THEN** the selection area says `Some selected items can’t be restored.`, no **Restore** action is offered, and both rows stay selected

#### Scenario: All denied selection

- **WHEN** a member selects two denied items
- **THEN** the selection area says `You can’t restore these items.`, no **Restore** action is offered, and both rows stay selected

#### Scenario: Rate-limited permission check

- **WHEN** the permission lookup first answers 429 and then answers true after its pause
- **THEN** the window waits and retries the lookup before offering **Restore**

### Requirement: Restore requests stay safe and current

Restore requests SHALL NOT duplicate an item in flight, SHALL keep an item's key through 408, 429, generic 409 `urn:stube:problem:conflict` and other ambiguous failures, use a fresh key after a definite refusal, and ignore answers after leaving the trash.

#### Scenario: Retry after failure

- **WHEN** a restore fails with an ambiguous error, including 408, 429 or a generic 409 `urn:stube:problem:conflict`, and the member tries again
- **THEN** the same `Idempotency-Key` is sent; after a definite refusal the next attempt uses a fresh key, and files-specific conflicts remain definite

#### Scenario: Leaving the trash while restoring

- **WHEN** a member leaves the trash before a restore answer arrives
- **THEN** the new view is unchanged and no late result changes it

#### Scenario: Bound on concurrent restores

- **WHEN** a member restores many trashed files at once
- **THEN** at most four restore requests are in flight at a time

### Requirement: Restore folder order and descendant skipping

Restore requests SHALL process selected folders in stable shallowest-visible-depth order before files with at most four in flight: supplied `original_ancestor_ids` count, otherwise visible original-path components without `…/`. With those IDs, skip identity SHALL use only the supplied IDs, including an empty list or hidden subset, never paths. Without them, a known direct parent ID SHALL identify its children instead of a same-path failure, while path guards protect indirect or missing IDs.

#### Scenario: Reversed trash order

- **WHEN** the server lists a selected child folder before its selected direct or indirect ancestor folder, and the ancestor succeeds or fails with 403 or 404
- **THEN** the ancestor is sent first; if it succeeds the descendant follows, and if it fails or is gone the descendant is skipped and stays selected rather than sent to the root fallback

#### Scenario: Same-path folders

- **WHEN** two selected folders share the same visible original path and only one fails
- **THEN** a direct child folder with the successful folder's parent ID still restores, while an indirect descendant named by that folder's `original_ancestor_ids` restores only when its IDs do not include the failed folder; descendants whose IDs or conservative path guard name the failed folder are skipped

#### Scenario: Unselected intermediate under a failed ancestor

- **WHEN** a selected folder fails and a selected descendant folder has an unselected intermediate parent inside it
- **THEN** the descendant is skipped without a restore request and stays selected, including when the descendant was listed first and when the ancestor answers 404

#### Scenario: Authoritative ancestor IDs

- **WHEN** a trash item carries `original_ancestor_ids`, including an empty list or a hidden visible subset
- **THEN** ordering and descendant skipping use only those IDs and never the visible path string

#### Scenario: Legacy parent identity

- **WHEN** an older server omits `original_ancestor_ids`, a child has a known direct parent ID of a folder at the same visible path as a failed folder (selected or still live), or an indirect or missing parent ID falls under a failed path
- **THEN** the direct parent ID is trusted and the child restores, while a strict-prefix indirect path or missing parent ID is conservatively blocked by the visible path

#### Scenario: Stable visible depth

- **WHEN** selected folders share the same visible depth
- **THEN** they keep their server list order while every shallower ancestor still runs first

### Requirement: Large folders and live updates

The window SHALL keep folders with 10 000 or more items responsive by virtualising rows and loading pages by cursor, hide names starting with `.` unless the account setting `show_hidden` is on, and refresh the displayed folder from `/changes` when the shell reports a state change for its space.

Until event delivery is available, a visible tab SHALL also check the space ten seconds after each successful check and on return to the tab, stopping on folder exit.

#### Scenario: Temporary interruption while refreshing

- **WHEN** a shared upload triggers a listing and the server temporarily returns 503
- **THEN** the window retries and displays the upload when the server recovers

#### Scenario: Session ended while a folder is open

- **WHEN** the session ended or the server was restored and the next `/changes` request returns HTTP 401 `urn:stube:problem:unauthenticated`
- **THEN** the window lists the folder again and replaces the previous listing with the sign-in problem
- **AND** an unsaved local note stays available

#### Scenario: Private upload during a shared folder visit

- **WHEN** another member uploads to their private home while the caller views a shared space
- **THEN** the private file does not appear and the empty delta does not reload the folder

#### Scenario: Hidden files

- **WHEN** a folder contains `.DS_Store` and `notes.txt` and `show_hidden` is off
- **THEN** only `notes.txt` is listed

#### Scenario: Live update

- **WHEN** another member uploads into the folder a user is viewing
- **THEN** the new file appears without a reload

### Requirement: Drag-and-drop and resumable upload

The Files window SHALL accept files and whole folders dropped from the operating system, picked or pasted, create the folder structure, upload each file with blob storage's resumable upload protocol (at most three at a time), create it with `on_conflict: "rename"` unless the user chose otherwise, show per-file and total progress, and resume interrupted uploads from the server's offset.

#### Scenario: Drop a folder

- **WHEN** a user drops a folder with 3 subfolders and 200 photos onto the window
- **THEN** the same structure appears in the current folder and all 200 photos are uploaded

#### Scenario: Network drop during a large upload

- **WHEN** the connection drops at 60 % of a 4 GiB upload and returns
- **THEN** the upload continues from the server's reported offset, not from zero

#### Scenario: Drop into a read-only folder

- **WHEN** a user drops files onto a folder where they are only a viewer or onto an external mount
- **THEN** the drop is refused before any upload starts, with a message naming the reason

#### Scenario: Quota reached mid-queue

- **WHEN** the server answers `urn:stube:problem:insufficient-storage` for one file
- **THEN** that file shows the error, the remaining queue pauses, and the user can retry after freeing space

### Requirement: Upload queue outlives the window

The upload queue SHALL live in module scope, keep running when every Files window is closed, report progress through `ctx.progress` so the shell shows it in the notification tray, offer pause, resume, retry and cancel, and SHALL NOT use a background surface, so it never displaces the music mini-player.

#### Scenario: Window closed during upload

- **WHEN** the user closes the Files window while 50 uploads are queued
- **THEN** the uploads continue and finish, and the tray shows their progress

### Requirement: Drag between windows

Dragging selected nodes SHALL offer `application/x-stube-object` with their global IDs; dropping on a folder (in the same or another Files window, or on a breadcrumb or sidebar entry) SHALL move them, or copy them when Ctrl (Option on macOS) is held, after a permission check; dropping `stube:files:file:*` IDs from other modules' windows SHALL behave the same; other object types SHALL be refused with a hint.

#### Scenario: Move between two windows

- **WHEN** a user drags three files from one Files window onto a folder in another
- **THEN** the files are moved and both windows update

#### Scenario: Drop a photo from the Photos window

- **WHEN** a user drags a photo whose drag data includes its `stube:files:file:*` ID onto a folder with Ctrl held
- **THEN** a copy of the file is created in that folder

### Requirement: Move without dragging

Files SHALL offer a visible "Move to…" action while items are selected, in the toolbar and the phone action sheet, so a window that cannot drag (a touch screen, or the hosted page where `ctx.dnd.pointerDrag` is false) can still move them. It SHALL open a dialog that names the items, lets the person browse folders and shows the destination; "Move here" SHALL use the same `PATCH /api/files/v1/nodes/{id}` as a drop, and the server decides permission.

#### Scenario: The current folder stays visible with a selection

- **WHEN** a person selects a file on a narrow phone and Move to… appears
- **THEN** the current folder remains visible and the toolbar actions fit without horizontal page scrolling

#### Scenario: Choosing a space while moving

- **WHEN** a person chooses a space that cannot be opened
- **THEN** the dialog shows the failure, keeps the spaces available for another choice and sends no move
- **AND** if the person chooses a second space before the first opens, only the last choice can become the destination

#### Scenario: Move by touch or keyboard

- **WHEN** a user selects `a.pdf` and `b.pdf`, activates "Move to…", opens the folder `Archive` and activates "Move here"
- **THEN** both files are moved into `Archive`, leave the list and the selection, and the user is told "2 items moved to Archive."

#### Scenario: The destination stays fixed during a move

- **WHEN** a person chooses Move here in Archive and the server is still processing the move
- **THEN** the destination controls stay disabled until the reply and the confirmation names Archive

#### Scenario: Cancel keeps the selection

- **WHEN** a user closes the dialog with Cancel or Escape
- **THEN** nothing moved and the same items stay selected

#### Scenario: Refused destination

- **WHEN** the dialog shows the folder the items are in, a selected folder or one below it, or a folder on an external disk
- **THEN** "Move here" is unavailable and the dialog says why

#### Scenario: Denied move

- **WHEN** the caller lacks `delete` on an item or `edit` on the destination, so the server answers 403 `urn:stube:problem:forbidden`
- **THEN** the dialog shows the problem's title, the item stays in place and selected, and the user can choose another destination or cancel

#### Scenario: Retried move

- **WHEN** a move's response is lost, the user activates "Try again", even after the window changed size
- **THEN** only the items that did not move are sent again, each with its first `Idempotency-Key`, and every item moved once

#### Scenario: Stale items are dropped

- **WHEN** a selected item leaves the folder, or the user leaves the folder, while the dialog is open
- **THEN** that item is not moved and drops out of the selection, and the dialog closes when none is left

### Requirement: Keyboard model

The Files window SHALL be fully operable by keyboard, following the WAI-ARIA grid pattern for the item area and the tree pattern for the sidebar, with every interactive element having an accessible name and focus staying visible and inside the window.

#### Scenario: Screen reader

- **WHEN** a screen reader user moves through the list
- **THEN** each row announces name, kind, size and modification date

### Requirement: Clipboard

Copy and cut SHALL keep the selected items and delete nothing; paste SHALL copy them into the shown folder, or move them there for a cut, with the requests and permission checks of a drop. The clipboard SHALL carry only a token for what the window kept, never item ids. While a preview covers the folder, clipboard commands SHALL leave the folder and its selection untouched. Text fields and dialogs SHALL keep the browser's own copy, cut and paste, and files copied outside Stube SHALL still upload.

#### Scenario: Cut and paste between folders

- **WHEN** a user selects `a.pdf` and `b.pdf`, presses Ctrl or Cmd+X, opens the folder `Archive` and presses Ctrl or Cmd+V
- **THEN** nothing changes after the cut, both files are moved into `Archive` after the paste, and the user is told "2 items moved to Archive."

#### Scenario: Copy and paste

- **WHEN** a user copies `a.pdf` with Ctrl or Cmd+C and pastes in another folder, in the same or another Files window, twice
- **THEN** a copy is made on each paste and the original stays where it was

#### Scenario: Paste refused

- **WHEN** the server refuses a moved item, such as with a 403, or the item no longer exists
- **THEN** the user is told which item could not be moved and why, the other items are still moved, and a refused cut stays available for another paste while an item that is gone is forgotten

#### Scenario: Paste where nothing can land

- **WHEN** a user pastes into the folder the items are already in, or into a folder on an external disk
- **THEN** nothing is sent and the user is told why

#### Scenario: Other clipboard data is not trusted

- **WHEN** a user pastes text, ids or a token that this window did not keep, or a copy made by another account or household
- **THEN** nothing is moved or copied

#### Scenario: Text editing is left alone

- **WHEN** a user presses Ctrl or Cmd+X, C or V in the rename field
- **THEN** the field cuts, copies or pastes text and no item is cut or pasted

### Requirement: Key bindings

Arrow keys SHALL move focus, Home and End jump, Shift extend and Ctrl or Cmd toggle selection, Ctrl or Cmd+A select all, Enter open, Backspace or Alt+Up go to the parent, F2 rename (Enter commits, Escape cancels), Delete trash, Ctrl or Cmd+C, X and V copy, cut and paste, Space on a selected file toggle its preview, typed letters jump to a matching name, Ctrl or Cmd+Shift+N create a folder, Escape clear, and F6 cycle sidebar, breadcrumbs, items and details.

#### Scenario: Rename by keyboard

- **WHEN** a user focuses a file, presses F2, types a new name and presses Enter
- **THEN** the file is renamed and keeps focus

#### Scenario: Type-ahead

- **WHEN** a user types `inv` quickly in a folder with `invoice.pdf`
- **THEN** focus moves to `invoice.pdf`

#### Scenario: Space toggles the preview

- **WHEN** a user has `notes.txt` selected and focused in a scrolled folder and presses Space, then presses Space again, or Escape
- **THEN** the first press shows the file's preview over the window, and the second returns to the same folder with the same selection, scroll position and focused item, without listing the folder again

#### Scenario: Space keeps its other jobs

- **WHEN** Space is pressed on an item that is not selected, on a selected folder, together with Ctrl, Cmd or Shift, or in the middle of type-ahead
- **THEN** it toggles that item's selection or continues the typed name, and no preview opens
- **AND** a name field, a dialog or a media control in the preview keeps its own Space

#### Scenario: Preview of a file the caller cannot read

- **WHEN** the caller presses Space on a selected file and the server answers 403 `urn:stube:problem:forbidden`
- **THEN** the preview shows the problem's title instead of the content, Space closes it, and the file stays selected in place

### Requirement: Open with

Files SHALL navigate into opened folders and send a file's global ID to shell dispatch. The shell SHALL select a session-authorized module with a built web bundle that accepts the file's media type, or fall back to Files. Files SHALL preview text, PDF, images, audio and video from inline downloads and offer downloads for other types. The "Open with" menu SHALL list every enabled, authorized module with a built web bundle that accepts the media type.

#### Scenario: Open a song

- **WHEN** a user opens `track.flac` and Music is enabled
- **THEN** Music opens or focuses its window and plays the track while the Files window stays open

#### Scenario: Open an unknown type

- **WHEN** a user opens `archive.7z`
- **THEN** Files' viewer offers a download and never renders the content inline

#### Scenario: Unlaunchable opener is omitted

- **WHEN** Music is enabled for audio but has no built web bundle
- **THEN** the "Open with" menu omits Music and still offers Files' audio preview

### Requirement: Further types for members

Files SHALL show a signed-in member HEIC and HEIF photos as the picture the server makes for lists, and CSV, code and other plain text formats, known by extension or type, as source text (`files-known-types`), and a Markdown note formatted (`files-notes`). A guest SHALL be offered their download, and SHALL see a note formatted too.

#### Scenario: Open an iPhone photo as a member and as a guest

- **WHEN** a signed-in member opens `IMG_4012.HEIC`
- **THEN** Files' viewer shows the picture the server made, and Download saves the original
- **AND** a guest who opens it through a view link is offered the download only

### Requirement: PDF preview

Files SHALL draw the pages of a PDF itself for a signed-in member, without a frame and without the browser's PDF viewer (`files-known-types`, "Read a PDF in place"). Where it cannot, it SHALL say why and offer the download. A guest SHALL be offered the download.

#### Scenario: A PDF that is not one

- **WHEN** a user opens a file of type `application/pdf` that holds HTML with a script
- **THEN** no script runs, and Files says that the file is damaged or not a PDF

#### Scenario: A browser without a PDF viewer

- **WHEN** the browser shows no PDFs itself
- **THEN** Files shows the pages all the same

### Requirement: Share and link modes

The details panel SHALL show a node's shares and links and let users with `share` create and revoke them through the core sharing endpoints. On the shell's public share page, the bundle SHALL run in link mode: read-only, rooted at the linked node, with listing, preview, download and folder download as ZIP only, and a way from one file of a folder to the one before or after it.

#### Scenario: Create a link

- **WHEN** a user with `share` on a folder creates a link with a 7-day expiry
- **THEN** the panel shows the URL once with a copy button and lists the link with its expiry

#### Scenario: Visitor opens a link

- **WHEN** a visitor opens a folder link on a phone
- **THEN** the visitor sees the folder's files, can download one or the whole folder, and sees no sidebar, upload or edit action

#### Scenario: Large text on a narrow phone

- **WHEN** the visitor's text is twice as large and they open a file in a window 320 px wide
- **THEN** the file's name shows, and Download goes below it

#### Scenario: One file after another

- **WHEN** a visitor opens a file of a shared folder and presses Next file, Previous file or an arrow key outside a player
- **THEN** the next or previous file of that folder opens in the order of the list, folders are left out, nothing comes before the first or after the last, and Back in the page and in the browser leads to the list in the same order

#### Scenario: Path on a narrow screen

- **WHEN** a visitor opens a subfolder of a link in a window narrower than 560 px
- **THEN** the path has a line of its own above the buttons and nothing covers it

#### Scenario: Nothing to download

- **WHEN** a visitor opens an empty folder of a link
- **THEN** no download is offered

#### Scenario: Share action hidden without permission

- **WHEN** a member without `share` opens the details of a file in a shared space
- **THEN** the panel shows existing shares read-only and offers no create action

### Requirement: Download a folder

Where the bundle offers a folder as a ZIP to a signed-in member, the browser's own download SHALL fetch it from `GET /folders/{id}/archive`, so the page holds none of the archive and the browser shows its progress. Before it starts that download, the bundle SHALL ask the route and drop the answer at its headers; a refusal SHALL be said in the window with its reason and start nothing. A link-mode window SHALL keep reading the ZIP through `ctx.api.fetch`, which carries its token.

#### Scenario: A large folder

- **WHEN** a member downloads a folder of 1 GB as a ZIP
- **THEN** the browser saves it itself and the page's memory does not grow with the folder

#### Scenario: Refused before it starts

- **WHEN** the folder was removed, access was revoked, the session ended or the request is rate limited
- **THEN** the window says the folder could not be downloaded and why, and no download starts

### Requirement: Copy a signed-in link

The details panel of a signed-in member's selected file or folder (the open folder when nothing is selected), also on a phone through the item's actions, SHALL offer "Copy link" for its canonical address, `<origin>/app/files/{folder|file}/<global id>`, built from the window's origin, `basePath` and the module's routes. The link SHALL carry no query, fragment or credential, and the panel says it shares nothing. A link-mode window SHALL offer none.

#### Scenario: Copy a folder's link

- **WHEN** a member opens the details of a folder and chooses "Copy link"
- **THEN** the clipboard holds exactly `<origin>/app/files/folder/stube:files:folder:<uuid>` and the panel says "Link copied."

#### Scenario: Copy a file's link on a phone

- **WHEN** a member on a phone holds a file's row, chooses Details in its actions and then "Copy link"
- **THEN** the clipboard holds that file's `<origin>/app/files/file/stube:files:file:<uuid>` link and nothing else changes in the folder

#### Scenario: A share link visitor

- **WHEN** a visitor opens a folder through a public share link
- **THEN** the window offers no "Copy link" and no signed-in address

### Requirement: Copying a link is the member's own act

Only the member's own activation of "Copy link" SHALL write to the clipboard, once, with the link and nothing else, and Files SHALL never read the clipboard for it or create a share. When the browser refuses the write, the panel SHALL say the link could not be copied and show it in a read-only, selectable field labelled with the item's name. Changing the selection or the folder, or closing the panel, SHALL drop any shown link and ignore a result that arrives late.

#### Scenario: Nothing is written or created until asked

- **WHEN** a member selects items, opens and closes details and browses folders without choosing "Copy link"
- **THEN** Files has written nothing to the clipboard, read nothing from it and sent no request that creates a share or a share link

#### Scenario: The browser refuses the clipboard

- **WHEN** the clipboard write is refused after the member chose "Copy link"
- **THEN** the panel says the link could not be copied and shows it in a read-only field that selects the whole link when focused, so the member can copy it by hand

#### Scenario: Selection changes before the answer

- **WHEN** the member selects another item while the clipboard write is pending or after a link was shown for manual copy
- **THEN** no message or link for the earlier item is shown, and the panel offers the new item's own "Copy link"

### Requirement: Save shared files

When Files opens at its share target `/save` with `ctx.intent = {kind: "share", files}`, it SHALL list the shared files by name and size, let the person browse the same spaces and folders as "Move to…" and save every file into the chosen folder through the upload queue (resumable upload, then `POST /api/files/v1/files` with `on_conflict: "rename"`). Without a share intent, or with no files in it, `/save` SHALL say there is nothing to save and offer to open Files.

#### Scenario: Save a shared PDF into a folder

- **WHEN** a member shares `scan.pdf` to Files, opens the folder `Documents` and chooses "Save here"
- **THEN** `scan.pdf` is uploaded, created in `Documents`, shown as saved with the folder's name, and the member can open the folder or finish

#### Scenario: Cancel before saving

- **WHEN** a member cancels the picker
- **THEN** no upload and no create request is sent and the window closes

#### Scenario: The server refuses a file

- **WHEN** the server answers one create with 403 `urn:stube:problem:forbidden` and the others succeed
- **THEN** the others are saved, the refused file shows the problem title with "Try again" and "Choose another folder", and choosing another folder sends only the refused files there

#### Scenario: Same name

- **WHEN** the folder already holds `scan.pdf`, or two shared files have the same name
- **THEN** each new file is created with a numbered name such as `scan (1).pdf` and nothing is replaced

#### Scenario: Retry creates one file

- **WHEN** a save is retried after the response to a create was lost
- **THEN** the retry resumes from the server's offset, repeats the create with the same `Idempotency-Key` and only one file exists

#### Scenario: Saving twice

- **WHEN** the member activates "Save here" again while the files are uploading, or after they were saved
- **THEN** no second upload starts

#### Scenario: Nothing was shared

- **WHEN** `/save` opens without a share intent, or with no files
- **THEN** the window says there is nothing to save and offers "Open Files"

### Requirement: Files declares the contract that reads upload claims

Files SHALL declare the web contract range `^1.3` in its bundle manifest, because `/save` also reads `ctx.intent.uploads` (`UploadClaim[]`, `@stube/sdk` 1.3.0): files a host such as the mobile app already uploaded.

#### Scenario: The manifest says what Files reads

- **WHEN** the Files bundle is built
- **THEN** its `stube-bundle.json` declares `contract: "^1.3"`, so a host can tell before it uploads anything that Files takes claims

#### Scenario: An older host

- **WHEN** a host that speaks web contract 1.2.0 or older opens Files
- **THEN** it reports that the app needs an update and neither takes claims nor runs the bundle

### Requirement: Save a share that was already uploaded

Files SHALL save each valid claim in `ctx.intent.uploads` into the chosen folder by creating the file from its blob, with no upload request. A claim that has ended SHALL be left out with a line saying to share the file again, and a claim the server no longer knows SHALL fail for good with no "Try again".

#### Scenario: Save a claim without sending bytes

- **WHEN** the mobile host verified the page, handed over two claims once with `uploads.take`, and the member opens `Reports` and chooses "Save here"
- **THEN** each file is created in `Reports` from its BLAKE3 with `on_conflict: "rename"` and an `Idempotency-Key`, no upload is started and no byte is sent

#### Scenario: A claim ended before saving

- **WHEN** one claim's `claimExpiresAt` has passed when `/save` opens
- **THEN** it is not listed, the screen says to share it to Files again, the other claims are saved, and a screen with only ended claims says "Nothing left to save" and sends nothing

#### Scenario: The server does not know the claim

- **WHEN** the create answers 404
- **THEN** the file shows "The shared file is no longer available. Share it to Files again." with no "Try again"

#### Scenario: The host refuses the handoff

- **WHEN** the app answers `uploads.take` as `denied` or `stale`, or a reloaded page asks again
- **THEN** the page reports `uploads-denied` or `uploads-stale` and does not import the bundle, so Files sends no request

### Requirement: Save only into a folder that takes files

"Save here" SHALL be unavailable until a folder is shown, and for a folder the person cannot add to (no `edit` permission), a folder on an external disk and a folder that cannot be opened, with the reason beside it. Right before queuing, Files SHALL read the folder again and check `edit` on it, and SHALL queue nothing when either fails. The server's answer to each create stays authoritative.

#### Scenario: Read-only destination

- **WHEN** the member opens a folder where they are only a viewer, or a folder on an external disk
- **THEN** "Save here" is unavailable with the reason beside it and nothing is sent

#### Scenario: Access lost after choosing

- **WHEN** the member chooses "Save here" for a folder that was deleted, or on which they lost `edit`, since they opened it
- **THEN** nothing is uploaded, the picker stays with a message naming the folder and the reason, and the member can choose another folder

### Requirement: Phone layout

When the shell collapses to one full-screen app on phones, the Files window SHALL show one pane at a time with a back stack (spaces, folder, details), select with long press, offer actions in an action sheet and keep uploads in the background.

#### Scenario: Navigate on a phone

- **WHEN** a user on a phone opens a space, then a folder, then presses back
- **THEN** the folder's parent is shown with the previous scroll position

### Requirement: Uploads do not stop music

Uploading SHALL NOT start, stop or replace any background surface.

#### Scenario: Music keeps playing

- **WHEN** music plays in the mini-player and the user starts uploading 100 files
- **THEN** the music keeps playing and the tray shows the upload progress
