# Design

The "Home" board (390×844) is the reference; `docs/design/README.md` lists it.

- **Start and tabs.** Home is the first tab and the one Hub starts on. The apps follow in their existing order, then Settings. `StubeScaffold` already moves a fifth entry behind "More"; Home changes nothing there.
- **Each part stands alone.** The greeting and tiles need only what the shell already has. The other parts read their own data; with nothing to show, a failed read or an older server they are absent. No part shows a spinner that can stay.
- **One account, one household.** What Home read is kept in memory, dropped at once on a household switch or sign-out, and a late reply is ignored.
- **Photos.** The card takes the newest album with a `new_count` above zero. Its pictures and count come from that album's own list, so it shows nothing the album would not. It is read again on return.
- **Pick up.** The files the person may view, newest change first, from an existing read if one gives that with access checked on the server. Activity alone cannot: Files records none, and adding it would let a sync or phone backup flood the feed. No name is shown unless the server says who changed the file. Phone backup uploads are left out where they can be told apart.
- **Data.** No schema, event or SDK change; nothing new on disk.
