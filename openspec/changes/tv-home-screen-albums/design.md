# Design

**The extension holds no sign-in.** The app saves album names and small covers in the app group's caches, and the extension reads only that folder. Giving the extension the sign-in would let two processes renew one refresh token, which the server treats as theft.

**When the app saves.** After the app connects and when the setting is turned on. The home screen therefore shows the albums of the last time Stube was open. A failed read keeps the last set. Turning the setting off, signing out and a refused read delete it, and a read that was under way then saves nothing.

**Off at first.** The home screen shows names and covers to everybody in the room, before anybody opens the app.

**Links.** Any app can open `stube-tv://`, so the app opens only an album that is on the home screen, and shows the name it saved.
