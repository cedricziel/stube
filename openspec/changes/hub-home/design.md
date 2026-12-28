# Design

The "Home" board (390×844) is the reference; `docs/design/README.md` lists it.

- **Start and tabs.** Home is the first tab and the one Hub starts on. The apps follow in their existing order, then Settings. `StubeScaffold` already moves a fifth entry behind "More"; Home changes nothing there.
- **Each part stands alone.** The greeting and tiles need only what the shell already has. The other parts read their own data; with nothing to show, a failed read or an older server they are absent. No part shows a spinner that can stay.
- **One account, one household.** What Home read is kept in memory, dropped at once on a household switch or sign-out, and a late reply is ignored.
- **Photos.** The card takes, of the albums with something unseen, the one that changed last: new pictures in an opened album, or all of an album never opened. It uses the read that already badges the Photos tab. Pictures come from the first page of that album's own list, so it shows nothing the album would not, and reading marks nothing seen. A sender is named only when one person added all of them. With no new picture on that page there is no card. It is read again on return to Home, on return to the app and after a switch that failed. A card that cannot be confirmed leaves rather than show what may no longer be shared.
- **Pick up.** At most four files, from `GET /api/v1/search` without words: `type=files/file`, newest change first, access checked by the server. It asks for managed files with `media` `application` or `text`, so mounted libraries stay out and a phone's photo backup cannot fill the list; pictures have their own card. Files without a media type are left out with them. A row shows the name, how long ago it changed and the folder; no person, because the hit names none. A date still to come shows as a date. Activity is not used: Files records none, and adding it would let a sync flood the feed.
- **Data.** No schema, event or SDK change; nothing new on disk.
