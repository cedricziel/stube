# Design

- **Same rules as Hub.** Recent files: `GET /api/v1/search` without words, `type=files/file`, `origin=managed`, `media=application,text`, four rows of name, age and folder. New photos: of the albums with something unseen, the one that changed last; up to five pictures from that album's own list, ten pages at most; a sender only when every new picture was read and one person added them all; reading marks nothing seen. The TypeScript copy of these rules lives in the shell, with tests of the same names as Hub's.
- **Each part stands alone.** A part whose app is off, whose read fails or which is empty is absent. Nothing shows a spinner that can stay.
- **Kept in memory only**, dropped on a household or account change; a late answer is ignored. Read again when Home comes to the front and when the page does.
- **No apps.** The messages of the empty desktop stay, under the greeting.
- **Layout.** One column below 720 px; on a wide window the two cards stand side by side, at most 1040 px wide.
- **Room on the bar.** "Home" and "Start" are shorter than "Launcher" and "Startmenü", so six controls fit one row at 360 px, also in German while a task runs; a test holds that.
- **Amends `client-architecture`** in the first build pull request: "An empty desktop points to the apps" (the launcher button gives way to the tiles) and "Phones get one full-screen app at a time" (Home on the bar, back goes to Home).
