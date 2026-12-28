# Design

## Accepted: a photo added while the job starts can go unannounced

The job is deduplicated by album. An add that commits after the job was claimed, and before the job locks the album, finds that job still holding the dedup key and queues none. If the job's read of the burst does not include the add, nobody is told about it. The window is very narrow, the photo is in the album and counts as new there, and the next add starts a new burst. Closing it would need a second job or a marker per album, which is not worth it.
