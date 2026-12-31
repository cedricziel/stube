# Design

An album already returns all its tracks by disc, so the TV holds that list in memory as a value type and never writes it to disk. The existing Stream plays one item at a time and moves to the next when a track ends. Each item gets its own address inside the resource loader, so bytes requested for a track that was left cannot reach the next one. A denied read still ends the session.

Previous restarts a track after three seconds and otherwise goes one back. A track that Apple TV cannot play stops the album and offers Next, so a listener knows that something was left out.

The session holds the player, not the screen, so leaving Now Playing does not end the music. Everything that clears the session also ends it.

The track list, album covers and artists share one paged grid. A track chosen from the title list still plays alone.
