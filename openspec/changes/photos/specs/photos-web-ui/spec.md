# Spec Delta

## Purpose

Defines how the Photos web module behaves inside the Stube web desktop and on phones: the timeline with month scrubber, the viewer, albums, map, people, search and the public shared-album page, built only on the client-architecture module contract.

## ADDED Requirements

### Requirement: The Photos bundle uses only the module contract

The Photos web UI SHALL be an ES module bundle embedded in the `stube-photos` crate exporting `mount(el, ctx) -> { unmount() }`, SHALL use only client-architecture's `ModuleContext` members (`ctx.api`, `ctx.route`, `ctx.navigate`, `ctx.window.setTitle`, `ctx.objects.open`, `ctx.dnd`, `ctx.events`, `ctx.session`, …), SHALL take colours, type and spacing only from design-token roles, and SHALL not import the shell. Several Photos windows SHALL work at once, each with its own route and title.

#### Scenario: Two windows

- **WHEN** a member opens the timeline in one window and an album in another
- **THEN** both windows work independently and each shows its own title

#### Scenario: Unmount releases resources

- **WHEN** a Photos window is closed
- **THEN** its event listeners, in-flight requests and object URLs are released

### Requirement: Timeline with month scrubber and fast scrolling

The timeline SHALL lay out every month from the bucket list, sized by counts, load a month within one viewport of view, show ThumbHash placeholders, and offer a month scrubber that jumps on click or drag, loading only the target month and its neighbours where a drag is released, on desktop too (a cancelled or interrupted drag settles where the thumb is). It SHALL revalidate buckets by etag on focus and on `dev.stube.photos.asset.*` events.

#### Scenario: Jump twenty years back

- **WHEN** a member drags the scrubber from 2026 to 2006 in a library of 100 000 assets
- **THEN** the 2006 month is shown with placeholders within one bucket request, and months in between are not requested

#### Scenario: New photo arrives

- **WHEN** a phone backup adds a photo while the timeline is open
- **THEN** the affected month refreshes through its etag and the photo appears without a full reload

#### Scenario: Keyboard

- **WHEN** a member presses `End`, then `PageUp`
- **THEN** the view moves to the oldest month and then one screen up, and focus stays in the grid

#### Scenario: A refresh keeps tiles visible

- **WHEN** a loaded month is read again, for example after a write or an event
- **THEN** its tiles stay visible and the active tile and `aria-activedescendant` stay valid while the month section is `aria-busy`, and the answer replaces the items; a month whose read failed shows its problem and, on retry, its spinner, not the items it kept for the viewer; a bulk write started from those tiles moves the active tile to its nearest unselected neighbour

#### Scenario: Photo removed from access

- **WHEN** a folder is unshared from the member while the timeline is open
- **THEN** the affected months reload and the assets disappear

#### Scenario: A photo without a capture date

- **WHEN** the time of a photo in the timeline, in an album or opened by its link is only its file's own time
- **THEN** its tile and the viewer's title name the day it is listed under, the same in every time zone, and no time; the details panel names the same day and says that the capture date is missing
- **AND** a photo dated from its file name keeps its time, and an item that does not say that the capture date is missing is named as before

#### Scenario: Thumbnail cannot be shown

- **WHEN** a tile's thumbnail fails to load, with or without a ThumbHash
- **THEN** the tile keeps its size and shows a neutral "Preview unavailable" tile with no retry control, and a later refresh that delivers a new thumbnail version shows the thumbnail

### Requirement: Favourites view of the timeline

A member session SHALL offer a "Show" choice between "All photos" and "Favourites" that sets `?view=favourites` on the route (and removes `view` for all photos), so the timeline lists only the caller's favourites through the same bucket requests with `view=favourites`; a link session SHALL not offer it.

#### Scenario: Switch to favourites

- **WHEN** a member chooses "Favourites"
- **THEN** the route becomes `?view=favourites`, the buckets and months are requested with `view=favourites`, and only the favourites are listed, with "No favourites yet" when there are none

#### Scenario: Unfavourite in the favourites view

- **WHEN** a member unfavourites the asset shown in the viewer while the favourites view is open
- **THEN** once the timeline is read again the viewer shows the next favourite, else the previous one, else closes, and focus stays in the dialog or, with nothing left to show, moves to the view choice

#### Scenario: Switching views discards responses for the previous view

- **WHEN** a member switches between "All photos" and "Favourites" while a month list or month read for the view left behind is still running
- **THEN** the running reads are aborted and any answer that still arrives is discarded, so only the view now shown is listed, and the months it needs are read again with its own `view`

#### Scenario: Switching views starts from the top

- **WHEN** a member scrolled deep into one view and switches to another
- **THEN** the new view is shown from its first month with its first tiles rendered, no tile or viewer of the old view stays active, and the viewer is closed

#### Scenario: The successor is the nearest remaining neighbour

- **WHEN** a member's confirmed unfavourite takes the shown asset out of the Favourites view, and other assets left the list while the write was running
- **THEN** the viewer shows the neighbour that followed the asset when the write was confirmed if it is still listed, else the one before it, else the asset now at its position or the one before that, else it closes

#### Scenario: Only a change that takes the asset out of the view advances

- **WHEN** the shown asset disappears from the list after a favourite write that did not take it out of the view (a favourite in All photos, or a favourite again in Favourites), for example because its month answered 403 or 404 or another device removed it
- **THEN** the viewer closes instead of moving to a neighbour

### Requirement: Archive view of the timeline

A member session SHALL offer "Archive" as a third choice of the "Show" control that sets `?view=archive` on the route (keeping the route's other query values), so the timeline lists only the caller's archived assets through the same bucket requests with `view=archive`; a link session SHALL not offer it. The view shares the Favourites view's handling of responses for a view left behind and of the scroll position.

#### Scenario: Switch to the archive

- **WHEN** a member chooses "Archive"
- **THEN** the route becomes `?view=archive`, the buckets and months are requested with `view=archive`, and only the archived assets are listed, with "Nothing archived" and "Archived photos appear here." when there are none

#### Scenario: Unarchive in the archive view

- **WHEN** a member unarchives the asset shown in the viewer while the Archive view is open
- **THEN** the viewer shows the nearest remaining neighbour, else closes, with the status "Unarchived" and focus in the dialog or, with nothing left to show, on the view choice

#### Scenario: Other changes keep the asset in the archive

- **WHEN** a member favourites or unfavourites the asset shown in the viewer while the Archive view is open
- **THEN** the viewer keeps the asset

### Requirement: Media type filter

A member session SHALL offer a "Media type" choice of "All", "Photos" and "Videos" beside the "Show" control that sets or removes `?kind=photo` or `?kind=video` on the route, keeping its other query values, and works with every view; a link session SHALL not offer it. A change is a route change: it resets like a view change and an empty view names what is missing.

#### Scenario: Choose a media type

- **WHEN** a member chooses "Videos" in the Favourites view, then "All"
- **THEN** the route has `kind=video` and `view=favourites`, the buckets and months are requested with `kind=video`, and choosing "All" removes `kind` and keeps `view`

#### Scenario: A kind the filter does not know

- **WHEN** the route has another `kind` value, such as `kind=foo`
- **THEN** "All" is shown, the buckets and months are requested without `kind` (keeping `view`) and Retry after a failed read recovers; the route is left as it is

#### Scenario: A change resets the timeline

- **WHEN** the media type changes while a viewer is open, assets are selected or a response for the previous choice is late
- **THEN** the viewer closes, the selection clears and select mode ends with "0 selected" said once, the list starts at the top, and the late response is ignored

#### Scenario: Nothing of that type

- **WHEN** a view has no asset of the chosen type
- **THEN** it says "No videos yet", "No photos in Favourites" or "No videos in the Archive" as the view and type give, and "All" keeps the view's own text

### Requirement: Select mode in the timeline

A member session SHALL offer a "Select" toggle next to the view choice, and a link session SHALL offer none. In select mode the grid is a multi-select listbox where a click or `Space` on a tile toggles it and `Enter` opens the viewer; outside select mode a click, `Enter` and `Space` open it. `Esc` ends select mode when the viewer is not open.

#### Scenario: Select with the keyboard

- **WHEN** a member turns on "Select", moves the active tile with the arrow keys and presses `Space`
- **THEN** the tile is selected (`aria-selected="true"`, the listbox is `aria-multiselectable`), the page's status says "1 selected", the viewer does not open, and `Enter` on the active tile opens it; with "Select" off, `Space` opens the viewer

### Requirement: The selection is bounded and follows the grid

The selection SHALL hold at most 500 assets, refuse a change that would pass that whole, say its count in the page's status region whenever it changes, end with a change of view, and lose ids that a read no longer lists, except those of a month whose read failed in a way that may pass.

#### Scenario: Selection cap

- **WHEN** 500 assets are selected and a member selects another
- **THEN** nothing is added, the selection is unchanged and the status says "You can select up to 500 photos"

#### Scenario: Selection ends with its view

- **WHEN** a member switches between All photos, Favourites and Archive, or presses `Esc` in select mode
- **THEN** the selection is cleared and select mode is left, and the status says "0 selected"

#### Scenario: Leaving select mode says so once

- **WHEN** a member leaves select mode by `Esc`, the Select toggle or a view change, even with nothing selected
- **THEN** the status says "0 selected" once, and no count is said while select mode is off

#### Scenario: Reads prune the selection

- **WHEN** a read shows that a selected asset is no longer listed, or a month answers 403 or 404
- **THEN** its ids leave the selection; a month whose read failed with a network error, 5xx, 408 or 429 keeps its selected ids

### Requirement: Ranges and whole months

In select mode `Shift`-click and `Shift`+arrow SHALL select the tiles from the anchor to the one reached, in grid order and across months. A range SHALL first read every month it covers that is not loaded, with the grid marked busy, and apply nothing if one cannot be read.

#### Scenario: Shift-click selects a range

- **WHEN** a member in select mode selects a tile and `Shift`-clicks another
- **THEN** every tile between them in grid order is selected and the status says how many are selected, and the viewer does not open

#### Scenario: A range reads the months it covers

- **WHEN** a range covers a month that is not loaded
- **THEN** the grid is `aria-busy` while that month is read, nothing is selected until it is, and a range that also crosses the 500 cap is refused whole

#### Scenario: A month that cannot be read selects nothing

- **WHEN** a range or a month covers a month whose read fails
- **THEN** the selection stays as it was and the status says "Some months couldn't be loaded; nothing was selected"

#### Scenario: A range made with Shift and the arrows

- **WHEN** a member extends with `Shift`+arrow, from the anchor or from the tile the key began on when there was none, and a covered month cannot be read, is replaced or would pass the cap
- **THEN** nothing is selected, and moving back with `Shift`+arrow shrinks the range as the grid component's does

#### Scenario: Losing the anchor keeps the surviving selection

- **WHEN** a refresh or a 403 removes the anchor of a range, and the member then `Shift`-clicks another tile
- **THEN** what is still selected stays selected as the base of the new range, and nothing that was removed comes back

### Requirement: Whole months in select mode

In select mode a toolbar button for the month in view SHALL select or deselect it whole, reading it first if need be, and the month headings SHALL carry a box that shows the month's state for the pointer only. The button keeps its label "Select <month>" and `aria-pressed` says none, some or all. The selection's own controls are not tab stops inside the grid; a failed month's Retry is the grid's one other control and stays reachable by keyboard.

#### Scenario: Select a whole month

- **WHEN** a member presses the toolbar's "Select <month>" button for the month in view, or clicks that month's heading box, in select mode
- **THEN** the month is read if need be and all its tiles are selected, pressing the button again clears them, and its `aria-pressed` (false, mixed, true) and the heading box say none, some or all as the selection stands, whatever a read did; a click on the box leaves the focus and the keys with the grid

#### Scenario: The grid holds nothing but its tiles

- **WHEN** select mode is on
- **THEN** the grid has no control to Tab to besides itself and a failed month's Retry, the heading boxes are not focusable, and `Esc` from the toolbar's month button leaves select mode and puts the focus on the grid at the tile that was active

### Requirement: A newer action wins over a slow range

A range or a month waiting for months to load SHALL apply nothing and clear the grid's busy state when the member has since toggled a tile, made another range or month choice, left select mode or changed view.

#### Scenario: A newer action wins over a slow range

- **WHEN** a range or a month is waiting for a month to load and the member toggles a tile, selects another range, deselects the month, presses `Esc` or changes view
- **THEN** the waiting range is dropped and the grid is no longer busy

### Requirement: Bulk state of the selection

While select mode holds a selection, a "Selection" toolbar SHALL offer Favourite, or Unfavourite when every selected photo is a favourite, to members only. An action SHALL send one state write of at most 500 ids, one at a time, say what it did in the page's status region, remove only what it sent from the selection, and on failure keep the selection and say the problem's title or a fixed message.

#### Scenario: Favourite the selection

- **WHEN** a member selects photos and presses Favourite
- **THEN** one `POST /api/photos/v1/assets/state` carries their ids and `favourite: true`, the status says "Favourited 2 photos", the toolbar action is busy and ignores presses meanwhile, and the timeline is read again

#### Scenario: Mixed results

- **WHEN** the answer says `updated` for some ids and `not-found` or a status this client does not know for others
- **THEN** only `updated` counts as done and the status says "Favourited 1 photo; 1 is no longer available"

#### Scenario: A write that fails

- **WHEN** the write answers `application/problem+json` with a title, or a status without one, or fails by network, or answers anything else
- **THEN** the selection and select mode stay, the action is free again and the status says the problem's title when the server sent one and "The photos couldn't be favourited" otherwise, so a proxy's JSON error is not shown as the server's problem

#### Scenario: What was chosen meanwhile stays

- **WHEN** the member selects or deselects tiles while a write runs
- **THEN** when it succeeds only the ids it sent leave the selection, select mode ends if nothing is left, and the summary is the last thing said, with neither "0 selected" nor a count after it

#### Scenario: A write for a view left behind

- **WHEN** the view changes while a write runs
- **THEN** its answer says nothing and causes no read

### Requirement: Bulk Archive and focus after removal

The "Selection" toolbar SHALL also offer Archive, or Unarchive when every selected photo is archived, only when the list says the archived state of each. When an archive, unarchive or unfavourite takes tiles out of the view, the active tile SHALL move to the nearest unselected neighbour of the active tile, the next one first and then the previous, and the focus SHALL go to the grid, or to the view's radio when the view has no months left.

#### Scenario: Archive from the timeline

- **WHEN** a member archives selected photos in All photos
- **THEN** one write carries `archived: true`, the status says "Archived 2 photos", the tiles leave, the active tile is the nearest unselected neighbour of the old one, the next first and then the previous, and the grid has the focus

#### Scenario: Removal that leaves nothing

- **WHEN** an archive, unarchive or unfavourite takes the last tiles out of All photos, Archive or Favourites
- **THEN** the view shows its empty state and the focus is on that view's checked radio; months that are still loading or failed to load do not make a view empty, and the focus goes to the grid

#### Scenario: Neighbour in a month not read yet

- **WHEN** every loaded tile before a month that is not read yet is selected and archived, and the active tile is among them
- **THEN** the active tile becomes the first tile of that month once it is read, and going back the last tile of an unread month before it, not a tile beyond it

#### Scenario: Nothing newer has happened

- **WHEN** a write takes tiles out of the view and, before the list is read again, the member starts another write, changes the selection from the moment of the write on, opens the viewer or moves the focus to another control
- **THEN** the active tile and the focus are left as they are, and the summary is still said; removal focus moves only if nothing newer happened and the member's focus is still where the write left it

#### Scenario: The member moves on meanwhile

- **WHEN** the member arrows to another tile they submitted while the list is read again, or a month is read a second time as the write settles
- **THEN** a tile the write took is replaced by its nearest unselected neighbour, the next first and then the previous, never by one near the old position, and an active tile the write did not send stays

#### Scenario: A change that keeps the tiles

- **WHEN** a member archives photos in Favourites, which still lists them
- **THEN** the tiles and the active tile stay where they are and the focus is left alone

#### Scenario: Archive is not allowed

- **WHEN** the write answers 403 `urn:stube:problem:forbidden`
- **THEN** the status says the problem's title and the selection, the tiles, the active tile and the focus stay as they were

### Requirement: Selection and bulk actions

The grid SHALL support selecting assets by click in selection mode, by `Shift`-click ranges and per month, and SHALL offer favourite, archive, hide, add to album, download and delete for the selection. Delete SHALL call Files' delete for the source files after confirmation and remove the tiles when the corresponding events arrive. Actions the member's permissions do not allow SHALL not be offered, and a denied request SHALL show the problem's title.

#### Scenario: Delete from Photos

- **WHEN** a member deletes three selected photos they own and confirms
- **THEN** the three source files go to Files' trash and the tiles disappear
- **AND** every identical copy the member may delete goes with them (decision 4 of change `photos-identical-once`)

#### Scenario: Not allowed to delete

- **WHEN** the selection contains a photo the member sees through a shared folder with view only
- **THEN** the delete action is disabled for the selection and its tooltip explains why

#### Scenario: Server denies

- **WHEN** an action fails with 403 `urn:stube:problem:forbidden`
- **THEN** the UI shows the problem's title and keeps the selection

### Requirement: Preview viewer from the timeline

A timeline tile SHALL open by pointer, or by `Enter` or `Space` on the active tile, into a full-screen modal viewer showing the asset's preview and its position among the loaded assets. The viewer SHALL move between loaded assets with `←` and `→` or labelled buttons, close with `Esc` or a button, and return focus to the timeline with the last shown asset active. A preview that cannot be shown SHALL say so, and a video SHALL show its poster until played (see "Video playback in the viewer").

#### Scenario: Open by pointer

- **WHEN** a member clicks a tile
- **THEN** the viewer opens on that asset's preview and the timeline keeps focus for when it closes

#### Scenario: Open by keyboard

- **WHEN** a member moves the active tile with the arrow keys, presses `Enter`, then `→` twice and `Esc`
- **THEN** the viewer showed the third photo after the first and focus returns to the timeline with the third photo's tile active

#### Scenario: Keyboard from the start

- **WHEN** a member opens Photos, presses `Tab` to reach "Skip to photos" (the first control of the app) and activates it, or presses `Enter` on the timeline before any arrow key
- **THEN** the timeline has the focus with the first photo on screen as its active tile, and `Enter` opens that photo

#### Scenario: Preview cannot be shown

- **WHEN** the preview of the shown asset fails to load
- **THEN** the viewer shows "Preview unavailable" in place of the image, and the next and previous controls still move between assets

#### Scenario: Video poster before playing

- **WHEN** a member opens a video
- **THEN** the viewer shows its player with the preview image as the poster, and nothing plays until the member starts it

### Requirement: A photo lies on a dark ground

The viewer SHALL show a photo or a video on the dark media ground in the light and the dark theme, with words and controls around it of at least 4.5:1 contrast. Details SHALL keep the theme of the app. Once the preview is drawn, nothing of its blurred placeholder SHALL be left around it. With more contrast chosen, the words on the dark ground SHALL get it too.

#### Scenario: The light theme

- **WHEN** a member with the light theme opens a photo and its details
- **THEN** the photo, its title and the controls are on the dark ground, and the details are on a light one

#### Scenario: A photo that has arrived

- **WHEN** the preview of a photo with a placeholder has loaded
- **THEN** only the dark ground is beside the photo

### Requirement: A transparent picture can be seen

A picture with transparent parts and dark lines SHALL lie on a light ground of exactly its own size in the viewer: as its blurred placeholder, as its preview and at actual size. Nothing beside it SHALL be light. An opaque photo SHALL show no light edge, also while it loads, and a picture with light lines SHALL stay on the dark ground.

#### Scenario: A drawing

- **WHEN** a member opens a PNG with black lines on a transparent ground
- **THEN** the lines are on a light ground that ends where the picture ends, and the rest of the viewer stays dark

#### Scenario: A white logo

- **WHEN** a member opens a picture with white lines on a transparent ground
- **THEN** the lines are on the dark ground

### Requirement: Canonical module-qualified routes open an asset and an album

The bundle SHALL open the routes the Photos client surface publishes, module-relative: `/asset/{id}` shows that one asset in the viewer over the timeline, and `/album/{id}` shows that album as `/albums/{id}` does. `{id}` is the global id of the route's own kind as one path segment, read once. The old `/albums`, `/albums/{id}` and timeline paths SHALL keep working unchanged.

#### Scenario: Canonical asset link

- **WHEN** a member opens `/asset/stube:photos:asset:<uuid>`
- **THEN** one `GET /api/photos/v1/assets/<uuid>` runs and the viewer opens on that photo's preview over the timeline, with Info, and closing it shows the timeline at `/`

#### Scenario: Single-asset viewer

- **WHEN** the single-asset viewer is open
- **THEN** it offers no favourite or archive action, since the asset read does not carry them, and closing it replaces the entry with the timeline at `/`

#### Scenario: Asset the member cannot see

- **WHEN** a member opens the canonical link of an asset that is hidden from them, that is in another household, or that does not exist
- **THEN** the API answers `403` or `404`, the page shows "This photo isn't available" with a way to the timeline, no viewer opens, and the three cases look the same

#### Scenario: Canonical album link

- **WHEN** a member opens `/album/stube:photos:album:<uuid>` and, in another window, `/albums/stube:photos:album:<uuid>`
- **THEN** both show the same album screen, and an album that is not visible shows the album screen's "not available" state

#### Scenario: Not a Photos id

- **WHEN** the path is `/asset/stube:files:file:<uuid>`, `/asset/<uuid>`, `/album/stube:photos:asset:<uuid>`, has an extra segment, an encoded slash or a malformed escape
- **THEN** it shows the same "not available" state and the bundle sends no request for it

### Requirement: Video playback in the viewer

The viewer SHALL play an ordinary video from `GET /api/photos/v1/assets/{id}/original` in a native `<video>` with controls and an accessible name, without autoplay or loop. Opening a video SHALL NOT focus the player, so `←` and `→` navigate until the member tabs to it, and then they seek. Navigating and closing SHALL stop playback and release the source, and a video that cannot be played SHALL fall back to its poster with a status message and keep focus in the dialog.

#### Scenario: Plays from the original

- **WHEN** a member opens a video
- **THEN** the player has controls, `preload="metadata"`, the preview as its poster and the asset's original as its source, and does not autoplay

#### Scenario: Opening a video leaves arrows navigating

- **WHEN** a member opens a video from the timeline with the keyboard and presses `→`
- **THEN** the player does not have focus and the viewer moves to the next asset

#### Scenario: Tab reaches the player and arrows then seek

- **WHEN** a member presses `Tab` until the player has focus and then `→` or `←`
- **THEN** it takes at least one press, the viewer stays on the same asset, and with focus elsewhere in the viewer the same keys move to the next or previous asset

#### Scenario: Navigation and close stop playback

- **WHEN** the member moves to another asset or closes the viewer with `Esc` while a video is loaded or playing, even with the player focused
- **THEN** the player is paused and its source removed, so no audio plays and no download continues, and on close focus returns to the timeline

#### Scenario: Unplayable video

- **WHEN** the video cannot be played, such as an unsupported codec or an `/original` response that is not a success
- **THEN** the viewer shows the poster, the "Video" label with its duration and the message "This video can't be played here" as a status, and no link of its own to the video (the viewer's "Download original" action stays); if the player had focus, focus moves to the dialog and not to the page, and the next and previous controls still work

### Requirement: The viewer's controls stay in one row

The viewer SHALL show its controls in one row: beside the title on a wide viewer, under the picture on a phone. Where they do not fit as icons, it SHALL keep Info, "Favourite", "Share link" and "More", and "More" SHALL hold the others in this order: download, "Add to album", "Zoom", "Archive", the album's own actions. The album's actions SHALL show their words only where these fit. A Live Photo SHALL keep its play button in place of Info. No control SHALL be missing at any width or by keyboard.

#### Scenario: A photo in a wide window

- **WHEN** a member opens a photo in a window 1280 pixels wide
- **THEN** the title and the controls are above the picture on one line, and nothing is under the picture

#### Scenario: A photo on a phone

- **WHEN** the owner opens a photo in a window 320 pixels wide
- **THEN** the controls take one row, and "More" opens the rest at least 8 pixels from the window's edge

#### Scenario: A photo with faces on a phone

- **WHEN** a member opens a photo with faces in a window 320 pixels wide
- **THEN** "Show faces" takes the place of Info, which goes behind "More", and on a Live Photo "Show faces" is behind "More" too

#### Scenario: Back from the album picker

- **WHEN** a member opens "Add to album" from "More" and closes it
- **THEN** the focus is on "More"

### Requirement: Previous and Next beside the picture

The viewer SHALL show Previous and Next as round buttons at the two sides of the picture, halfway up: next to the picture on a wide viewer, over it on a phone. At the first and the last photo the button that leads nowhere SHALL stay in its place and say that it is off. Opening the viewer SHALL NOT put the focus on either.

#### Scenario: Enter pressed twice

- **WHEN** a member opens a photo with Enter on a phone-sized window and presses Enter again
- **THEN** the same photo stays on screen

### Requirement: Photo zoom in the viewer

The viewer SHALL offer a "Zoom" toggle, and `+`, `=` and `-`, for a photo whose preview shows. Zooming SHALL request `GET /api/photos/v1/assets/{id}/original?v=<thumb_v>` once per content version, keep the fitted preview until it loads, then show it at actual size in a scrolling stage that Tab reaches and the arrow keys pan. Only the current request's result SHALL count, a real failure SHALL be remembered per content, and a revalidation SHALL leave the original alone unless the content changed.

#### Scenario: Original is requested on demand

- **WHEN** a member opens a photo and later zooms
- **THEN** no original is requested before the zoom, the preview stays fitted while it loads, and once loaded the original replaces it at its pixel size

#### Scenario: Zooming in again

- **WHEN** the original is shown and a member presses `+` or `=` again
- **THEN** nothing changes: the same image stays shown, the preview does not return, and the panning region stays focusable

#### Scenario: Abandoned request

- **WHEN** a member zooms out, or leaves the asset and returns, before the original finished decoding
- **THEN** the late result of that request is ignored, a later zoom requests the original afresh, and the content is not marked as failed

#### Scenario: Revalidation keeps the original

- **WHEN** the timeline revalidates while the original is loading or shown and the asset's content is unchanged
- **THEN** no new request is made, the same image keeps loading or stays shown, and the preview does not return

#### Scenario: Changed content

- **WHEN** a revalidation gives the shown asset a new content version
- **THEN** the old original is dropped at once, the new preview shows, and a zoomed viewer requests the new original, under a new `v`, with the preview kept until it loads

#### Scenario: Removal or access loss

- **WHEN** a revalidation no longer lists the shown asset
- **THEN** the viewer closes and the original's source is released

#### Scenario: Original cannot be shown

- **WHEN** the original fails to load or decode, such as a HEIC in a browser that cannot display it
- **THEN** the fitted preview stays with the status "The original can't be shown here; showing the preview", with "Download original" still offered, and neither a revalidation nor zooming again requests it for that content

#### Scenario: Keyboard panning

- **WHEN** the original is shown and a member tabs to the zoomed region and presses an arrow or page key
- **THEN** the region scrolls and the asset stays, while the arrows navigate when focus is elsewhere, `Esc` closes, and `Tab` leaves the region

#### Scenario: Focus stays in the dialog

- **WHEN** the focused control or region disappears, such as `-` on the zoomed region, or `→` from Zoom onto a video
- **THEN** focus moves to the dialog and not to the page

#### Scenario: Navigation and videos

- **WHEN** a member navigates, or the asset is a video or has no preview
- **THEN** navigation returns to the fitted preview and releases the original, and videos and failed previews offer no zoom

### Requirement: Live Photo playback in the viewer

The viewer SHALL offer a "Play Live Photo" toggle for a photo whose timeline item has `has_motion: true` (photo-library), a missing field counting as false, and SHALL request `GET /api/photos/v1/assets/{id}/motion` only after the member presses it. The clip SHALL play once over the preview, without controls or loop, and the still SHALL return when it ends. Playback and zoom SHALL exclude each other, and neither a link nor a download SHALL point at the clip.

#### Scenario: Plays on request

- **WHEN** a member opens a Live Photo and presses "Play Live Photo"
- **THEN** no clip was requested before, a muted retry follows a blocked start once, and the clip plays once and then gives way to the still with the button no longer pressed

#### Scenario: Not offered

- **WHEN** the item has no or a false `has_motion`, is a video (an ordinary player keeps playing it), is zoomed, or its preview or clip failed
- **THEN** the button and the "LIVE" badge are absent and no clip URL exists

#### Scenario: Failure keeps the still

- **WHEN** the clip errors or cannot start, such as a 404 after access loss, a 503 or an unsupported codec
- **THEN** the still stays with the status "The Live Photo can't be played here", focus stays in the dialog, and the button is not offered again for that content version; a late result of a released clip counts for nothing

#### Scenario: Zoom excludes playback

- **WHEN** a member zooms by button, `+` or `=` while the clip plays
- **THEN** the clip stops and is released first, and the button stays hidden until zoom ends, without replaying

#### Scenario: Release

- **WHEN** a member navigates, closes the viewer, or a refresh drops `has_motion` or the asset
- **THEN** the clip is paused, its source removed and it is unmounted, while a refresh that keeps `has_motion` leaves the playing clip untouched

#### Scenario: Keyboard and focus

- **WHEN** a member reaches the button with Tab and presses `Enter`, then `→`
- **THEN** the clip plays with focus on the button, `→` navigates and releases it, and when the focused button disappears focus moves to the dialog

#### Scenario: Privacy

- **WHEN** a Live Photo is opened, hovered, focused or navigated to, or after the clip ended or failed
- **THEN** no clip URL has been built or requested before a press, and no `<a>` or `download` offers it

### Requirement: Viewer info panel

The preview viewer SHALL offer an "Info" toggle that opens a "Details" panel with only the read-only fields `GET /api/photos/v1/assets/{id}` returned for the shown asset, never those of a previous asset, and that says when details are unavailable. The toggle and the panel SHALL work by keyboard, and on compact screens the panel SHALL stack below the preview. A date that no camera recorded SHALL say whether it is from the file name or is only the day of the file.

#### Scenario: A date from the file name

- **WHEN** a photo without camera data is named `IMG_20260712_100000.jpg`
- **THEN** the panel shows July 12, 2026, 10:00 and says that the date is from the file name and the time zone is unknown

#### Scenario: Only returned fields

- **WHEN** the asset read returns no `location`, `place` or `file_path`
- **THEN** the panel shows no place, coordinates or path rows, and a response with them shows each

#### Scenario: Link viewer sees the file name only

- **WHEN** a share-link principal opens the panel
- **THEN** it shows the file name and no path, place or coordinates, because the asset read omitted them

#### Scenario: Album-only member sees no path

- **WHEN** a member who sees the asset only through an album, without `view` on the file, opens the panel
- **THEN** it shows no path, and shows place and coordinates when the asset read returned them

#### Scenario: Navigation without stale metadata

- **WHEN** the panel is open and the member moves to the next asset while its read is pending
- **THEN** the previous asset's values disappear at once, the panel shows a loading state, and a late answer for the previous asset is never shown

#### Scenario: Details refresh with the timeline

- **WHEN** the timeline revalidates while the panel is open on the same asset
- **THEN** the details are read again without clearing the shown ones first, a field the new read omits is no longer shown, and a failed read shows the unavailable state with no metadata

#### Scenario: Details unavailable

- **WHEN** the asset read answers 404 for the shown asset
- **THEN** the panel says "Details are no longer available" and shows no metadata

#### Scenario: Keyboard

- **WHEN** a member focuses the "Info" button and presses `Enter` or `Space`
- **THEN** `aria-expanded` toggles, the panel it controls opens or closes, and the open panel is focusable so it can scroll by keyboard

#### Scenario: Compact screen

- **WHEN** the viewport is 720 px wide or less with the panel open
- **THEN** the panel sits below the preview and the page does not scroll horizontally

### Requirement: The info panel closes from within

The viewer's "Details" panel SHALL have a heading and its own Close. Closing the panel there SHALL put the focus back on what opened it: Info, or "More" where Info is behind it.

#### Scenario: Close in the panel

- **WHEN** a member opens "Info" and presses Close in the panel
- **THEN** the panel goes, the photo stays open, and the focus is on Info

### Requirement: Viewer

The viewer SHALL show the preview first and the original when zoomed to actual size if displayable (see "Photo zoom in the viewer"), play videos from the original, navigate with arrows, swipe and `Esc`, return focus on close, and show an info panel (date and zone, camera, place, people, albums, file path with "Show in Files"). Members with `edit` SHALL edit description, date and place inline.

#### Scenario: Open and close

- **WHEN** a member opens a photo, presses `→` twice and `Esc`
- **THEN** the third photo was shown and focus returns to its tile

#### Scenario: Swipe between assets

- **WHEN** a member swipes left or right with one finger across the shown photo, by at least 48 px (24 px when quick) and further sideways than up or down
- **THEN** the next or previous asset is shown as with the arrow keys, releasing a playing clip or an original and keeping focus in the dialog; shorter or vertical drags, a cancelled, lost-capture or two-finger gesture, a swipe that starts anywhere on a player with controls (left to the player), a drag at actual size (which pans) and a swipe past the first or last asset do nothing; the browser keeps the vertical pan and the pinch zoom, and a finger left over from a release outside the stage does not block the next swipe. The tests drive this with synthetic touch-type `PointerEvent`s, in jsdom and dispatched in Chromium, not with real touch input on a device

#### Scenario: HEIC original

- **WHEN** a member zooms into a HEIC photo in a browser that cannot display HEIC
- **THEN** the viewer keeps showing the preview with a status message and offers "Download original", which saves the file under the server's own filename

#### Scenario: Download original

- **WHEN** a member session views an asset, photo, video or Live Photo
- **THEN** a "Download original" button is offered; nothing is requested until it is pressed, then the original is fetched through the session's transport from that asset's `/original?v=<thumb_v>` (for a Live Photo, see the next scenario), held in memory, and saved under the server's `Content-Disposition` filename (the asset id when there is none) while the button shows a busy state and ignores repeat presses; it follows navigation, a download keeps running when the member navigates, while closing the viewer (`Esc`, the Close button or any other way) cancels it, so it saves nothing and leaves no error or busy state for the next open, and a failure shows the status "The original couldn't be downloaded", keeps focus on the button and leaves the dialog open; a link session gets no such button

#### Scenario: Download a Live Photo with its motion

- **WHEN** a member session views a photo with a motion clip and presses its download button, named "Download original and motion"
- **THEN** the original and then the clip (`/motion`) are fetched through the session's transport and held in memory before anything is saved, then saved as two files, the still under the server's filename and the clip under the same name with the extension its media type says (`.mov` or `.mp4`); a clip the server does not hand out (`404` or `403`) never keeps the still from being saved: only the still is saved and the status "Downloaded without the motion clip, which isn't available" is shown; any other failure of the clip (network, server error, cancel) saves nothing and shows "The original couldn't be downloaded"; a browser may ask once to allow several downloads

#### Scenario: Favourite in the viewer

- **WHEN** a member session views an asset and presses "Favourite"
- **THEN** the button's `aria-pressed` follows the asset's own favourite state and flips only after `POST /api/photos/v1/assets/state` with `{"assets": [<global id>], "favourite": <the other value>}` answers `updated`; while it runs the button is busy and ignores presses, the month the asset is in is read again afterwards, after any read already running (a read that began before the write may carry the old value), the confirmed value stays shown until the timeline agrees with it or no longer lists the asset, a late, stale or failed read neither takes it back nor closes the viewer, and a failure leaves the state, shows the status "The favourite couldn't be saved" and keeps focus on the button; a result for an asset no longer shown changes nothing on screen, and closing the viewer cancels the write; a link session gets no such button

#### Scenario: A newer confirmation is not undone by an older read

- **WHEN** a member favourites an asset, presses again before the timeline read that followed the first write has answered, and the second write is answered `updated`
- **THEN** the second value stays shown when the first read answers with the first value, the confirmation is dropped only once the timeline was read after the second write and agrees with it (or no longer lists the asset), and the next press sends the other value

#### Scenario: A month that is gone or not allowed removes its items

- **WHEN** a month read answers 403 or 404 (or another client error besides 408 and 429) while its assets are listed or open in the viewer
- **THEN** the month keeps none of its items, the month shows its problem, and a shown asset in it counts as removed, so the viewer shows the next one or closes

#### Scenario: A transient failure keeps the items in the viewer only

- **WHEN** a month read fails because of the network, a status of 500 or above, 408 or 429
- **THEN** the month shows its problem and keeps its items for the viewer, which stays open, while the grid's keyboard navigation, `aria-activedescendant` and `Enter` reach only the tiles the grid shows and skip the months it does not

#### Scenario: Archive in the viewer

- **WHEN** a member session views an asset whose archived state is known (the item's own `archived`, else false in the timeline and true in the Archive view; unknown in Favourites when the list does not carry it) and presses "Archive" or "Unarchive"
- **THEN** `POST /api/photos/v1/assets/state` carries `{"assets": [<global id>], "archived": <the other value>}`, the label flips only after the answer is `updated`, both state buttons are busy and ignore presses while any state write for that asset runs, and the state of an asset that is not known shows no Archive action

#### Scenario: Archive moves the viewer on only where it leaves the view

- **WHEN** a confirmed Archive takes the asset out of the timeline, or Unarchive out of the Archive view
- **THEN** the viewer shows the nearest remaining neighbour (else closes, with focus on the view choice) and says "Archived" or "Unarchived", in the viewer while it stays open and in the page's status region once it closed; archiving in Favourites or unfavouriting in the Archive view leaves the asset shown with its new label

#### Scenario: A state failure is said in words

- **WHEN** a state write fails for any reason, whether a problem answer with any or no title, a network failure or a result that is not `updated`
- **THEN** the viewer's one status region reads "The photo couldn't be archived", "The photo couldn't be unarchived" or "The favourite couldn't be saved", never empty and never the server's title, the label and the focus stay where they were, and the region exists, empty, while nothing is to be said

#### Scenario: Status regions exist before their message and keep their node

- **WHEN** a confirmed archive or unarchive, or a failed state write, is said while the viewer advances to a neighbour or closes
- **THEN** the viewer's status region and the page's status region already exist, empty, before the message, and each keeps its node across the advance and the close, so that only its text changes; an identical message said twice arrives as an emptied region that then gets its text again (the tests check that the live-region nodes persist and that their text changes; they are not a screen-reader test)

#### Scenario: Read-only viewer

- **WHEN** a member sees the asset only through a shared album
- **THEN** no edit controls are shown

#### Scenario: Show in Files

- **WHEN** a member chooses "Show in Files"
- **THEN** the shell opens the file's global id in the Files app

#### Scenario: Show in Files is offered with library access only

- **WHEN** the info panel shows an asset read that returns `source` (library access through the source file)
- **THEN** a "Show in Files" button follows the details, and it is absent while the read loads or failed, for album or viewer access, for share links, and after a refresh whose read has no `source`, with no reason shown

#### Scenario: Show in Files opens the file's global id

- **WHEN** a member presses it
- **THEN** the viewer calls the shell's object opening once with the `source.file` id of the current read and no MIME override, so the shell picks the handler from the file's own type, and the viewer stays open

#### Scenario: Show in Files follows navigation

- **WHEN** a member navigates to another asset, or a late read for the previous asset arrives
- **THEN** the button uses only the id from the shown asset's own read and never opens an earlier one

#### Scenario: Show in Files disappears under focus

- **WHEN** the button has focus and a refresh drops `source` or the read fails
- **THEN** focus moves to the dialog and not to the page, and `←` and `→` keep navigating

#### Scenario: Show in Files fails

- **WHEN** the shell's opening rejects
- **THEN** the panel shows the status "Files couldn't open this file", focus stays on the button, no retry runs, and navigating clears the status; a file the shell cannot find is reported by the shell itself

### Requirement: People screen

Photos SHALL offer members, never guests or link visitors, a People screen at `/photos/people` while the household recognises faces. It SHALL show the people of `GET /api/photos/v1/persons` with a face and their name, or "Who is this?" without one. A person SHALL open at `/photos/person/{id}` as the timeline with `person=`, where a member can name them; the page SHALL say who sees the name.

#### Scenario: Name somebody

- **WHEN** a member opens "Who is this?" and saves the name "Anna"
- **THEN** the page and the People screen show "Anna" over the same photos

#### Scenario: Two people name somebody at once

- **WHEN** the person was changed after the member opened them
- **THEN** nothing is overwritten, the dialog keeps what the member typed and says so, and saving again applies it

#### Scenario: Faces are not recognised

- **WHEN** a member opens `/photos/people` while face recognition is off
- **THEN** the screen says that an admin can turn it on, and the navigation has no People entry

#### Scenario: A guest opens a person's address

- **WHEN** a guest opens `/photos/people` or `/photos/person/{id}`
- **THEN** the timeline is shown and no person is requested

### Requirement: Correcting people on the web

On a person's page a member SHALL take chosen photos off it with "Not this person", and make one person of this and another one with "Same person as…". Both SHALL ask first and say that the change is for everyone in the household; the second SHALL say that it cannot be undone and which name goes away. A request without an answer SHALL be sent again as the same one, a merge also after going back. The actions SHALL NOT be offered outside a person's page.

#### Scenario: Somebody else in a photo

- **WHEN** a member chooses a photo on Anna's page, "Not this person" and confirms
- **THEN** Anna's face in it is taken away from her, other faces in it stay as they are, and the photo leaves her page

#### Scenario: A photo with copies

- **WHEN** the page shows one photo for two identical copies and a member takes it off
- **THEN** both copies leave the person in one request, and the photo leaves the page

#### Scenario: The answer is lost

- **WHEN** no answer comes
- **THEN** the question stays and says so, nothing says that the photos are gone, and trying again sends the same request

#### Scenario: Two entries of one person

- **WHEN** a member opens "Who is this?", chooses "Same person as…", then Anna, and confirms
- **THEN** the page shows the photos of both as Anna, and People shows her once

### Requirement: Who is in a photo

While the household recognises faces, the viewer SHALL show a member who is in the photo: in the info panel as a list from left to right, with the number of faces without a name, and on the photo as a named frame around the face that the mouse points at. "Show faces" SHALL show and hide all frames for touch and the keyboard. Guests, link visitors and households without face recognition SHALL see no faces, and none are requested.

#### Scenario: Touch

- **WHEN** a member taps a face before "Show faces"
- **THEN** nothing happens to it, and after "Show faces" a tap opens the face while a swipe still moves to the next photo

#### Scenario: The photo changes its size

- **WHEN** the photo is zoomed, moved or the window changes
- **THEN** each frame stays on its face

#### Scenario: A guest opens a photo

- **WHEN** a guest, or the visitor of a link, opens a photo with faces
- **THEN** there is no frame, no list and no "Show faces", and no faces were requested

### Requirement: Naming people from a photo

From a face a member SHALL open the person's photos, name them, or say that it is somebody else. A name for somebody whom Stube found but nobody named SHALL go to that person with all their photos; any other answer SHALL change this face alone. Before a second person with a name that exists is added, the viewer SHALL say so and offer whoever has it.

#### Scenario: Name somebody from a photo

- **WHEN** a member points at a face, chooses "Who is this?" and saves "Lena"
- **THEN** the frame and the list say "Lena", and the viewer stays on the photo

#### Scenario: The name exists

- **WHEN** a member types "ben" for a face while there is a person "Ben" and saves
- **THEN** nothing is sent, the dialog says that there is somebody with this name and offers them, and saving again adds another person

#### Scenario: Somebody who is known already

- **WHEN** a member chooses Anna for somebody whom Stube found but nobody named, and saves
- **THEN** the dialog asks first and says that it cannot be undone, and both become one person only after that

#### Scenario: Named in the meantime

- **WHEN** somebody else named the person after the photo was read, and the member then saves a name or chooses Anna
- **THEN** nothing is sent, the dialog says that this has changed, and the photo shows the name given meanwhile

#### Scenario: Somebody else

- **WHEN** a member opens the face "Anna", chooses "Somebody else" and then Ben
- **THEN** this face belongs to Ben, and Anna's other photos stay hers

#### Scenario: Somebody else, but who

- **WHEN** a member chooses "Not Anna, I don't know who"
- **THEN** the face has no name, and Stube does not give it back to Anna

#### Scenario: No right to change people

- **WHEN** the server refuses the change with 403
- **THEN** nothing is changed, the dialog says so and keeps only "Show photos"

### Requirement: Hiding people on the web

On a person's page a member SHALL hide that person, or show a hidden one again. Both SHALL ask first and say that it is for everyone in the household. The People screen SHALL leave hidden people out until the member asks for them, and SHALL then mark each of them as hidden in words. A hidden person's page SHALL NOT offer "Same person as…", because the joined person would be hidden too.

#### Scenario: A stranger leaves the screen

- **WHEN** a member opens somebody, chooses "Hide person" and confirms
- **THEN** the People screen shows the others without them, and the photos stay in the library

#### Scenario: Back again

- **WHEN** the member chooses "Show hidden people", opens the person marked "Hidden" and shows them again
- **THEN** the People screen has them without the mark, also when hidden people are left out

### Requirement: Albums, map, people and search views

The module SHALL provide albums (create, rename, delete, share dialog over the core share endpoints, add by picker or by dropping `photos/asset` or `files/file` objects), a map, people on photo-intelligence's `/api/photos/v1/persons` API (rename, "Hiding people on the web", and the corrections of "Correcting people on the web"; hidden for guests and without photo-intelligence) and search views. With face recognition off the people view SHALL explain that an admin can turn it on.

#### Scenario: Drag photos into an album window

- **WHEN** a member drags two photos from a timeline window onto an album window they can edit
- **THEN** both are added and the album refreshes

#### Scenario: Drop onto a view-only album

- **WHEN** the album is view-only for the member
- **THEN** the drop target is not offered

#### Scenario: Drop an image file from Files

- **WHEN** a member drops two `files/file` images and one PDF from a Files window onto an album they can edit
- **THEN** the two images are mapped to their assets with `GET /api/photos/v1/assets/by-file/{id}` and added, and the PDF is skipped with a toast

#### Scenario: Photos dragged to Files

- **WHEN** a member drags a photo tile onto a Files folder window
- **THEN** the drag payload carries both the `photos/asset` id and its `files/file` id, so Files accepts the drop

#### Scenario: Guest sees no People

- **WHEN** a guest opens Photos
- **THEN** the People tab and person chips are not shown

#### Scenario: Faces off

- **WHEN** face recognition is off
- **THEN** the people view shows the explanation and no person grid

### Requirement: A long album loads while it is scrolled

An open album and the choice of photos for an album SHALL read their next photos by themselves when the end of the loaded ones comes within one screen of what is shown, and not before. Photos that arrive SHALL NOT move what is on screen or take the focus. After a failed page the loaded photos and the place SHALL stay, and nothing more SHALL be asked for until the person chooses "Try again".

#### Scenario: Scroll to the last photo

- **WHEN** a member scrolls an album of 620 photos to its end
- **THEN** every photo is shown once, in the album's order, without a button (`scrolls_from_the_first_photo_to_the_last_without_a_button_and_shows_each_once`), and nothing is asked for while the end is more than a screen away

#### Scenario: Keyboard

- **WHEN** a member goes to the end of the loaded photos with the keyboard, again and again
- **THEN** the grid keeps the focus and they reach the last photo of the album (`goes_through_the_whole_album_by_keyboard`)
- **AND** while not all photos are loaded, each says its place in the whole album to a screen reader (`a_photo_says_its_place_in_the_whole_album_while_not_all_is_loaded`)

#### Scenario: A page fails

- **WHEN** the next page cannot be read
- **THEN** the photos and the place stay, the reason is shown and said, "Try again" is offered, and after it the grid has the focus on the first photo it brought (`a_failed_page_keeps_the_photos_and_the_place_and_offers_a_retry`, `nothing_more_is_asked_for_after_a_failure_until_the_person_asks`)
- **AND** a cursor that stays refused starts the album over once, not in a loop (`a_cursor_that_stays_refused_is_not_asked_for_over_and_over`)

#### Scenario: Back from a photo

- **WHEN** a member opens a photo, goes on past the loaded photos and closes the viewer
- **THEN** the grid shows and focuses the photo they reached (`the_viewer_walks_past_the_loaded_photos_and_closes_at_the_photo_it_reached`)

#### Scenario: Others change the album meanwhile

- **WHEN** others add and remove photos while several pages are loaded
- **THEN** the next look shows every photo once and without a gap (`shows_what_others_added_and_took_out_once_and_without_a_gap`)
- **AND** a timed look reads the later pages again only when the first page or the album's numbers differ (`reads_only_the_first_page_on_a_timed_look_that_finds_nothing`); a look on return to the window reads all that are loaded

### Requirement: Map runs under the shell's content security policy

The map view SHALL draw without a worker, `blob:` URLs or a stylesheet of its own, and SHALL request nothing but Photos' own routes.

#### Scenario: Map under the shell CSP

- **WHEN** the map view opens in the shell with its production CSP
- **THEN** the map renders and the console reports no CSP violation

#### Scenario: No third-party requests

- **WHEN** a member pans the map
- **THEN** every request goes to the Stube origin

### Requirement: Phone grid

The timeline grid SHALL choose its columns from the width of its container, not from a media query: three columns below 560 px and four up to 959 px, with square tiles of at least the touch-target token, and from 960 px as many columns of the desktop row height as fit. The columns SHALL never decrease as the width grows, and any resize, of the width or of the height alone, SHALL keep the active tile in view, or else the scroll on the same part of the same month.

#### Scenario: Phone grid

- **WHEN** the container is 390 px wide
- **THEN** the grid has three columns of square tiles of at least 44 px and no horizontal scroll, and at 720 px it has four

#### Scenario: Desktop is unchanged

- **WHEN** the container is 1280 px wide
- **THEN** the grid has as many columns of 192 px rows as fit, as before

#### Scenario: Keys follow the columns

- **WHEN** a member presses Down, or Shift+Down in select mode, at phone width
- **THEN** the active tile moves, or the range grows, by three tiles

#### Scenario: Stable width and hidden grid

- **WHEN** the content grows past the container's height so that a classic scrollbar would appear, or the container is hidden (measures no width) and shown again
- **THEN** the columns and row height do not change because of the scrollbar, and the scroll position and active tile are those from before it was hidden

#### Scenario: Phone scrubber

- **WHEN** the page is 720 px wide or less
- **THEN** the one "Jump to month" slider is a vertical rail beside the grid, newest month at the top, with a thumb and a rail at least 44 px wide, no overlap with the tiles and no horizontal scroll at 360 or 390 px; the month is its value text, and a bubble that is hidden from assistive technology names it while the thumb is dragged and for about a second after
- **AND** only a primary press of the main button starts a drag (not a right click, a second finger or, as intended on macOS, a ctrl-click); dragging only scrolls the grid, and the target month and its neighbours are read once when the pointer is released, or when the drag is cancelled or interrupted (a release outside the thumb, a lost pointer, a context menu, a blur, or the layout leaving the rail), where the thumb is, while the release or cancel of any other pointer does not end it; Home, End, PageUp and PageDown work as in the header and Up and Down go to the newer and the older month; wider than 720 px the slider stays in the header as before

### Requirement: Public shared album and phone layout

Opened through client-architecture's public share page, the module SHALL render only the shared album and its viewer, or the single shared photo, without navigation, people or location (album location only when allowed), with a download button only when allowed. At phone width the module SHALL use a bottom tab bar (Timeline, Albums, People, Map, Search) and a draggable scrubber thumb, with the grid of the Phone grid requirement.

#### Scenario: Outsider opens a link

- **WHEN** an outsider opens a viewer share link to an album with downloads disabled
- **THEN** they see the album grid and viewer with no download button and no other Photos navigation

#### Scenario: Single shared photo

- **WHEN** an outsider opens a single-asset link
- **THEN** they see that photo with a download button and no location

#### Scenario: Expired link

- **WHEN** the link has expired
- **THEN** the page shows the problem title from the redeem response and no album content

#### Scenario: Phone

- **WHEN** the shell runs at 390 px width
- **THEN** Photos shows the bottom tab bar and the scrubber thumb

### Requirement: Single shared photo file

The single shared photo SHALL be the server-made preview, on screen and as the download `photo.<ext>`, and never the original.

#### Scenario: Preview not ready

- **WHEN** an outsider opens a single-asset link before the photo's preview exists
- **THEN** the page says the photo is not ready yet, offers to try again and requests no file of the photo

#### Scenario: Preview failed or link over

- **WHEN** the preview could not be made, or the link has ended or expired
- **THEN** the page says the photo can't be shown, or is no longer shared, tells the visitor to ask the person who sent the link, and offers no retry


### Requirement: Share link from the viewer

The viewer SHALL offer "Share link" for a photo to a member who holds `share` on it, and for nothing else: not for a video, and not to someone who sees the photo only through an album. Before a link is made the dialog SHALL say what the link gives, and for a Live Photo that the motion is not included. A link lasts 7 days unless the maker chooses otherwise, and a password is optional.

#### Scenario: Photo seen through an album only

- **WHEN** a member opens a photo they may view but not share
- **THEN** the viewer offers no "Share link" action

#### Scenario: Preview not there

- **WHEN** a member opens "Share link" for a photo whose preview is pending or failed
- **THEN** the dialog says why and offers no link to make

#### Scenario: A link exists

- **WHEN** a member opens "Share link" for a photo they already made a link to
- **THEN** the dialog says so and that its address cannot be shown again, and offers "End link" and "New link"
- **AND** shows when the link expires and whether it has a password, with no form until "New link" is pressed

#### Scenario: One step at a time

- **WHEN** a member makes a link
- **THEN** "Create link" is the primary action before it and "Copy link" after it, and the form is hidden behind "New link"

#### Scenario: Live Photo

- **WHEN** a member who may share a Live Photo opens "Share link"
- **THEN** the dialog says before the link is made that the motion is not included

### Requirement: The maker's shared links

Albums SHALL list, under "Shared links", the links the member made to single photos, newest first, each with its thumbnail, its expiry, whether it has a password and "End link". A thumbnail that cannot be read shows the photo icon. Phone backups are not listed there.

#### Scenario: End a link

- **WHEN** the maker chooses "End link" on a listed link
- **THEN** the link is revoked and leaves the list, and it stays listed if the server refuses
