# Design

Keep playback time, duration and completion on the existing Stream. Observe only tracks, bound seeks to finite duration and discard callbacks from stopped items. Keep video on AVKit. Test with one second of silence through the existing authenticated range fixture.

Share the Music card’s artwork loader with Now Playing. Denial ends the session. Leaving stops playback and releases observations. Store no listening history or artwork on disk. No schema, tables, migrations or CloudEvents change.
