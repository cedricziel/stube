# Design

## Accepted: an add that lands as the job starts can lose the start of a burst

The job is deduplicated by album, and `jobs_dedup` covers only scheduled and pending jobs. An add that commits after the job was claimed, and before the job locks the album, therefore queues a second job that starts at that add. If the job then finds the burst still open, its own next look is what gets dropped, and the second job never counts the photos added before it, so nobody is told about those. The window is very narrow, the photos are in the album and count as new there, and closing it would need a marker per album, which is not worth it.
