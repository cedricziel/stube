---
description: Find a photo by place, date, camera or description.
slug: photo-search
---

# Search your photos online

Search in the Stube Photos app finds photos on your server by a word you type. It is online-only: the app asks your server each time you search, and it keeps no query, result, thumbnail or preview on the phone once you leave the screen.

All sample content in this guide is synthetic. The pictures are generated colour blocks, the account is a made-up one at `https://home.example.org`, and no real household data, place or person appears in it. The screenshots are real-widget renders of the Photos app over a fake server, not captures of a person's account.

## Find a photo and a document together on the web

Open **Launcher** with **Ctrl+K** or **Command+K**. Type at least two characters. For example, try a place name that appears in a photo description and a travel itinerary. The first eight matches appear, grouped by app. An album whose name or description matches appears first, under **Albums**, and one press of **Enter** opens it. When there are more, choose **More results** below the list, until Launcher says **All results shown**. Use the arrow keys and **Enter**, or select a result to open it in its app.

Open Launcher again and repeat the search to see changes to your access. A revoked share disappears from fresh results, and the server checks access again when you open a match.

## What Search finds

Search matches words in what the server already knows about a photo or video:

- the description you or the server's metadata gave it
- the file name, and the words in it: `IMG_0001.jpg` is found by `IMG` and `0001`
- the camera make, camera model and lens
- the month and year it was taken, in English words: a photo from July 2026 is found by `July` and `2026`
- the city, region and country of the place the photo shows, in German and in English: a photo taken in Munich is found by `München`, `Munich`, `Bayern`, `Bavaria`, `Deutschland` and `Germany`. The server finds the place from the photo's coordinates with place names built into it; no coordinate leaves your server. The names come from [GeoNames](https://www.geonames.org/) (see [third-party notices](third-party-notices.md)). A photo gets its place when it is added or when its location changes, and photos already in the library are filled in by themselves in the hours after an update.
- the word `video`, for videos

When your server has a [photo worker](operations/photo-worker.md), Search also finds a photo by what it shows: `dog` finds photos of dogs that no description or file name mentions. After the worker is started, reading a library takes a while. Until then the results say "Your photos are still being read. Some may be missing here."

Albums are found by their own title and description, as results of their own that open the album, not as photos. The server checks again on every search that you may view the album: an album shared with you is found, and one that was shared and then ended no longer is. A photo is not found by the name of the album it is in. On the phone, up to three matching albums show above the photos as rows with a cover, the number of items and, for an album someone shared with you, who shared it; "Show all albums" lists the rest in place, and a tap opens the album, with Back returning to your results. A cover you may not see shows the photo icon instead.

Search does not look at people or faces, folders or file paths, or coordinates. A word that appears only in one of those finds nothing. It has no filters, no count of matching photos and no "similar photos".

## Whose photos it finds

Search finds only photos in your own library, the ones you hold through the file they came from, and the server decides that again on every search.

- A photo you can see only because someone shared an album with you is not found. It still shows in that album.
- A photo seen through a share link is never found.
- Archived photos are included.
- A photo you hid is left out of your results. Another member's results still include it if they can see it and did not hide it themselves.
- Trashed photos, photos that are still being processed or failed processing, and the short video clip of a Live Photo are left out.

The screen never shows how many photos matched, how many were left out, or whether the list is complete.

## Search from the Library

Open the Library and tap **Search** in the bar at the bottom (on a wide screen, the rail at the side). With a keyboard, press **Ctrl+F** or **Command+F** to open Search ready for typing. The action appears only after the Library loaded and the server confirmed that it supports photo search; if the server stops supporting it, the action goes away.

![The idle search screen on a 390 dp wide screen: the Search title with a Back button, the Search photos field and the message Search your photos, Type a word to search. A real-widget render with synthetic data.](images/photos-online-search/search-idle.png)

Type a word. When you pause for a moment (a fifth of a second) with at least two characters, the search runs, and each pause with new text replaces the search before it; a search that is replaced stops on the network. Pressing Enter (the search key on the keyboard) searches at once and closes the keyboard. Unchanged text sends nothing. While the next answer loads, the previous results stay under a thin progress bar. When the field is cleared or has fewer than two characters, the results go at once and nothing is sent. If the server asks you to wait, typing stays quiet: the results stay and the latest text is searched after the wait; Enter shows the wait. A screen reader hears the new heading, for example "Results for sunset", once the results settle, not for every letter, and never a number. From the results, press **Ctrl+F** or **Command+F** to select the current search text. An empty or blank entry sends nothing and leaves the screen as it was. With two letters the server finds whole words only; the empty message then suggests a whole word or at least three letters. Words you type on the way are not kept anywhere.

Results show as thumbnails in a grid under **Results for "your word"**. On a 390 dp wide screen the grid has three square columns with a 4 dp margin and gap; on a 320 dp wide, short screen it still has three, smaller ones:

![Search results on a 390 dp wide screen: the field holds the synthetic word sunset and six generated colour blocks sit in two rows of three under Results for sunset. A real-widget render with synthetic data.](images/photos-online-search/search-results.png)

![Search results on a 320 dp wide, short screen: the same six synthetic colour blocks in three columns above the bottom edge. A real-widget render with synthetic data.](images/photos-online-search/search-results-320-short.png)

More results load as you scroll to the end of the list. The same screen in the Evening theme:

![Search results in the Evening theme on a 390 dp wide screen: light text on a dark background and the six synthetic colour blocks. A real-widget render with synthetic data.](images/photos-online-search/search-results-evening.png)

### Open a result

Tap a photo to open its preview. Double-tap a detail or choose **Zoom in** to magnify the loaded picture to twice its size. Drag to pan, or use the arrow keys while **Reset zoom** has focus. Double-tap again or choose **Reset zoom** to fit the picture. Zooming never downloads the original. Tap a video to [play it](photos-online-library.md#play-a-video). Any other result shows its thumbnail but does not open.

![A search result opened in the preview on a 390 dp wide screen: the title Photo 2 with Back and Zoom in above one large synthetic colour block. A real-widget render with synthetic data.](images/photos-online-search/search-preview.png)

![The preview on a 320 dp wide, short screen: the same synthetic picture fitted above the bottom edge. A real-widget render with synthetic data.](images/photos-online-search/search-preview-320-short.png)

**Back** returns to the same results, with your word, the loaded pages and the scroll position as you left them and the focus on the tile you opened. Nothing is fetched again, and the preview picture is dropped from memory. If the server no longer lets you see that photo, it disappears from the results and the rest stay.

### Screen readers and focus

Each state below is a live region, so a screen reader announces it when it appears. Focus does not move on every announcement. These are the places where the screen moves it:

- When **Can't check whether search is available** appears, and when the screen turns to one of the explanations (Photos turned off, or search not available on this server), focus goes to that heading.
- While search is being checked, or a search is loading, focus goes to **Checking search** or the loading message if it was on the part of the screen that just went away, such as the disabled field. Typing a word, or pressing Enter, leaves focus in the field.
- When **Retry** brings search back, focus goes to the search field. The word is not sent: nothing runs until you press Enter or change the word.
- When you tap **Start a new search** (after a page link the server no longer accepts), the old word is selected and focus goes to the field.
- After the app returns to the foreground and the same word runs again, focus goes to the results heading if results come back. If the check cannot confirm search, or search turns out to be off, that heading takes focus as described above instead. If the word finds nothing or the search fails, focus stays where it was.
- When you leave a preview with **Back** or **Escape**, focus goes to the tile you opened, or to the results heading if that photo is gone.

A disabled field always says why it is off, in words, under the field. That line is drawn dimmer, as Material draws disabled text, so the notice below the field (**Checking search**, **Can't check whether search is available** or **Search isn't available on this server right now**) says the same in full-contrast text, in the Day and the Evening theme.

## When there are no results or Search is off

| What you see | What it means | What you can do |
| --- | --- | --- |
| **No photos found in these search results.** and a line about a household owner or admin rebuilding the search index | The search ran and nothing matched. The text says only what was searched; it does not claim your library is empty or that the list is complete. | Try another word. If a photo you expect is missing, see "Why a photo may be missing" below. |
| **Photos is turned off** | Photos is off for this household. | Nothing to retry. Ask whoever runs the server. |
| **Forbidden** (the server's own words) | The server refused your account. The results are cleared and your word stays in the field. | No Retry is shown, because the answer would not change. Ask a household admin. |
| **Sign in again to search** | Your session expired. Nothing is signed out. | Tap **Sign in again** and sign in as the same account. |
| **Can't check whether search is available** | The app could not confirm search with the server, or the server asked it to wait. The field is off and says **Search is off until the server confirms it**. | Tap **Retry**. When the server named a time, the screen says **Try again after** that time, in your phone's 12 or 24 hour setting and never more than ten minutes ahead. |
| **Checking search** | The app is asking the server whether search is available. The field says **Search is off while it checks**. | Wait; nothing is sent meanwhile. |
| **Search isn't available on this server right now** | The server answered, but does not offer photo search. The field says **Search is off on this server**. | Nothing to retry here. The Library stops offering Search until a later check says otherwise. |

![A search that the server refused on a 390 dp wide screen: the field holds sunset and a lock icon above Forbidden and You do not have access to search photos in this household, with no Retry. A real-widget render with synthetic data.](images/photos-online-search/search-denied.png)

![A search with no matches on a 390 dp wide screen: the field holds the synthetic word zebra above No photos found in these search results and the line about a household owner or admin rebuilding the search index. A real-widget render with synthetic data.](images/photos-online-search/search-no-matches.png)

![Photos turned off for the household on a 390 dp wide screen, with the message Photos is turned off for this household. A real-widget render with synthetic data.](images/photos-online-search/search-turned-off.png)

![The state when the app cannot confirm search, with a held time, on a 390 dp wide screen: the field is off and reads Search is off until the server confirms it, above Can't check whether search is available, Try again after 12:10 PM and a Retry button. A real-widget render with synthetic data.](images/photos-online-search/search-cannot-confirm.png)

![The state when the server does not offer photo search, on a 390 dp wide screen: the field is off and reads Search is off on this server, above Search isn't available on this server right now. A real-widget render with synthetic data.](images/photos-online-search/search-not-available.png)

### Retry

Retry repeats only the request that failed. A failed search offers Retry for a temporary problem: the server is busy or unavailable, the connection broke, or the answer was not one the app recognizes. It does not offer Retry for a refusal, a turned-off Photos, a missing sign-in or a server without photo search.

- A server's **Retry-After** is respected, up to ten minutes. The Retry button counts down, and the wait holds only that request: another word, another page or another photo is not held by it.
- If a later page fails for a temporary reason (the same causes as above), the pages already loaded stay, the failure shows under them with a Retry, and only that page is asked for again.
- If the server refuses a later page, or says the session must sign in again, the whole search ends: every result is cleared and you see **Forbidden** or **Sign in again to search**, as for a first page. Results the server may no longer show are not kept.
- If the server no longer accepts the place where the next page starts (an invalid cursor), the loaded results stay and there is no Retry, because asking again would give the same answer. This is not the generic failure below: it is the "more results are no longer available" case that follows.
- If a thumbnail is not ready, only its tile shows a Retry. A photo the server no longer lets you see is removed from the results and not asked for again.
- If more results are no longer available for a search, the screen says so and offers **Start a new search**, which selects your word for you to change.

### Coming back to the app

When the app returns to the foreground with Search open, it clears the results and the pictures at once, shows **Checking search**, and sends no search while it asks the server again. That check does not always reach the network: when a check of the same server finished within the last two seconds, or one is still running, the app reuses or joins that answer instead of asking again, and while the server's Retry-After wait is in force it asks nothing and shows the cannot-confirm state instead.

![Search right after the app returned to the foreground, on a 390 dp wide screen: the results are gone, the field is off and reads Search is off while it checks, and a spinner sits above Checking search. A real-widget render with synthetic data.](images/photos-online-search/search-foreground-return.png)

If the server confirms search for the same account and session, the same word runs again from the first page. If not, one of the states above is shown. Switching to another account clears the word as well, and sends nothing for the new account.

## Why a photo may be missing

Search reads a search index that the server builds, not the photos themselves. Photos that were uploaded before photo search was added to your server have no entry in that index, and the server does not rebuild it on its own, so an old photo can be missing from the results even though it is in your Library. Photos added or changed afterwards are indexed as they change.

If photos you expect are missing, ask a household owner or admin to rebuild the search index, as described next.

## For the person who runs the server

Photo search reaches people in a fixed order. Do each step before the next one:

1. **Server.** Deploy the server version that includes photo search. This change does not run a reindex for you: no live reindex was run, and none starts by itself.
2. **Discovery and reindex, before any app release.** Check both:
   - `GET /.well-known/stube` lists `photos/asset` under `search.source_types`. A server that does not list it never shows Search in the app.
   - For each household that already has photos, a household owner or admin starts a reindex of the photo source, follows it to the end and then runs a **smoke search**. The calls are below.
   - **Start.** `POST /api/v1/search/reindex` with the body `{"type": "photos/asset"}`. The type is the module and type name `photos/asset`; leaving `type` out would reindex every enabled source, not only photos. The token needs the scopes `core:write` **and** `core:admin`; one of them alone is refused with 403. The request also needs an `Idempotency-Key` header holding one quoted string of 1 to 255 characters, for example `Idempotency-Key: "photos-reindex-2026-07-05"`. Use a **fresh** key for each new reindex. **Reuse the same key** only to retry the same operation, for example after a timeout: the server then replays the first answer instead of starting a second run. The server answers 202 with `{"id": "<run id>", "state": "queued"}`.
   - **Follow.** `GET /api/v1/search/reindex/{id}`, with the run's `id`, needs the scopes `core:read` **and** `core:admin`. Its `state` is `queued`, `running`, `completed` or `failed`. Ask again until it is `completed`.
   - **Stop on `failed`.** If the state is `failed`, stop. Do not run the smoke search and do not release the app; find out why the run failed and start a new one with a fresh key.
   - **Smoke search.** Once the state is `completed`, search for the name of one file you know is in the library. The photo must come back before you go on.
   - `core:admin` is held only by household owners and admins. A member is refused with 403, even a token that claims the scope.
3. **App.** Only then release the Photos app with the Search action.

Nothing in this change triggers a reindex, and the app cannot tell whether step 2 was done: it only shows what the server answers. When a search finds nothing, the app's own text says that a household owner or admin can rebuild the search index.

<!-- contributors -->

## Reproduce the captures

The images above come from the real Photos screens, rendered with fake storage and generated pictures. From the repository root:

```sh
cd clients/apps/photos
for state in idle results no-matches denied preview cannot-confirm turned-off not-available foreground-return; do
  for variant in "" -320-short -evening; do
    TZ=UTC PHOTOS_SCREEN_EXPORT_DIR=/tmp/photos-search-captures \
    "${FLUTTER_BIN:-flutter}" test test/screen_export_test.dart --dart-define=PHOTOS_SCREEN=search-$state$variant
  done
done
```

The loop writes 27 PNGs into `/tmp/photos-search-captures`: every state at 390 by 844 and at 320 by 480 in the Day theme, and at 390 by 844 in the Evening theme. `TZ=UTC` makes the held time in the cannot-confirm capture read the same on every machine. Run the loop from `clients/apps/photos`, not from `clients/`: the screens use the app's own assets. A render draws text with the app's bundled Atkinson Hyperlegible; the committed images are older and used Arial, so your render will not match their pixels.

`clients/apps/photos/test/photos_search_capture_test.dart` renders the same states in every normal test run. It checks the three-column grid at 390 dp and at 320 dp, the reachable Back button, that no control is inactive and every disabled field says why, that every string, id, word and request is synthetic, and that no permission or plugin call is made.

<!-- /contributors -->
