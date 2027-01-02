# Photos web: the new frame

## Why

On a wide window the views and albums hide behind two tabs and two rows of radio buttons, and reaching an album takes two steps. At phone width the controls take almost 40 % of the screen before the first photo.

**Who benefits:** everyone who uses Photos in a browser or a Hub window. **Smallest usable outcome:** every view and album is one step away, and photos start near the top. **Proof:** at 1440 px an album opens with one click from the timeline; at 390 px the first photo is at most 160 px below the top of the app's content.

## What Changes

- A wide window (over 720 px) has a sidebar with Timeline, Favourites, Archive, the person's albums, the albums shared with them, "New album" and one line about phone backups.
- A one-line toolbar names the place and carries the media-type pills, Select and Upload.
- A narrow window has one line of sections and one line with Filter, Select and Upload; phone backups move to the Albums tab.

Web only. URLs, the API and MCP stay as they are.

## Non-goals

- People, places, slideshow, processing status, a music player or notifications.
- The photo grid's layout and the album header: separate changes.

## Impact

Photos module UI only: no route, migration, setting or token.
