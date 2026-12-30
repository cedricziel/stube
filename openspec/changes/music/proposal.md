# Proposal

## Why

Music is one of the three MVP must-haves: households want their own music library built from the audio files they already keep in Stube, a web player that keeps playing while they browse files and photos, and the existing music apps on their phones to work against it. Files is the source of truth for bytes (brief decision 2), so Music must derive its library from Files events instead of owning audio, and it must speak OpenSubsonic (brief decision 8) because no one will switch music apps for a home server.

## What Changes

- New module `music` (crate `server/crates/stube-music`, `kind = "module"`, capabilities `db, blobs, search, jobs, events, mcp, authz, scratch`, protocol `opensubsonic`), using only `stube-sdk`:
  - **Library** built by a `backfill: true` subscriber on `dev.stube.files.file.*` (managed files; files on external mounts are not indexed yet, #2824; all bytes read through `ctx.content()`, storing only the file id) filtered to audio MIME types and folder images, with trash and restore hiding and showing tracks; tags read with `lofty` from ID3v2.3/2.4, Vorbis comments, MP4 atoms and FLAC metadata, including MusicBrainz ids, multi-artist credits, compilations, ReplayGain and embedded lyrics; artists, albums, tracks and genres derived deterministically.
  - **Artwork** from embedded pictures and folder images (`cover.jpg`, `folder.jpg`, …), stored as derived blobs in four sizes.
  - **Playlists** (shareable through authorization), **favourites/ratings**, **play history**, **now playing** and a **saved play queue** per account.
  - **Streaming** of originals with HTTP range requests (RFC 9110) and **on-the-fly transcoding** through an `ffmpeg` subprocess to MP3, Opus or AAC at fixed bitrates, cached in the module's `scratch` directory with LRU eviction.
  - **OpenSubsonic API** as a `ProtocolMount` under `/dav/music/rest/`, with the `apiKeyAuthentication`, `formPost`, `songLyrics`, `transcodeOffset` and `indexBasedQueue` extensions and an endpoint set for common clients.
  - **MCP tools** with REST parity, a **search source** for tracks, albums, artists and playlists, **CloudEvents**, an **exporter** (M3U8 playlists, favourites JSON, ListenBrainz-format listens) and a **purge hook**.
  - **Web UI** bundle: library views, queue, and a mini-player that runs as a background surface of the web desktop, so playback continues across windows.
- Core addition: the provider for the reserved `scratch` capability (`ctx.scratch()`, `[scratch]` config, per-module directories wiped at startup, per-module quotas). It belongs in the core because the capability is core-reserved and Music (transcode cache), Photos (video and HEIC working files) and photo-intelligence (model input staging) need it.
- Core amendments implemented here: delegated protocol authentication for credentials in query parameters (api-gateway) and key-only app-password verification (identity), in one task group before the OpenSubsonic groups. Writes from job and event scopes (authz tuples, receipt grants) come from Files' core-amendment group (reconciliation F3).

REST endpoints added (all under `/api/music/v1`): `GET /tracks`, `GET /tracks/{id}`, `GET|HEAD /tracks/{id}/stream`, `GET /tracks/{id}/lyrics`, `GET /albums`, `GET /albums/{id}`, `GET /artists`, `GET /artists/{id}`, `GET /genres`, `GET /artwork/{id}`, `GET /formats`, `GET|POST /playlists`, `GET|PATCH|DELETE /playlists/{id}`, `POST|PUT /playlists/{id}/entries`, `POST /playlists/{id}/entries/remove`, `POST /playlists/{id}/entries/move`, `GET /favourites`, `PUT|DELETE /favourites/{object}`, `PUT /ratings/{object}`, `GET|POST|DELETE /plays`, `GET /now-playing`, `GET|PUT /queue`, `GET /library`, `POST /library/rescan`.

Protocol routes added: `/dav/music/rest/{method}` and `/dav/music/rest/{method}.view` (GET, POST).

MCP tools added: `music_list_tracks`, `music_get_track`, `music_get_lyrics`, `music_list_albums`, `music_get_album`, `music_list_artists`, `music_get_artist`, `music_list_genres`, `music_list_playlists`, `music_get_playlist`, `music_create_playlist`, `music_update_playlist`, `music_add_playlist_entries`, `music_move_playlist_entry`, `music_remove_playlist_entries`, `music_set_playlist_entries`, `music_delete_playlist`, `music_list_favourites`, `music_set_favourite`, `music_unset_favourite`, `music_set_rating`, `music_list_plays`, `music_get_now_playing`, `music_clear_plays`, `music_get_queue`, `music_set_queue`, `music_library_status`, `music_list_formats`, `music_rescan_library`. MCP resources: `music/track`, `music/album`, `music/artist`, `music/playlist`. Streaming, artwork bytes and play submission are REST-only with parity exemptions.

## Standards

- OpenSubsonic API, OpenSubsonic version 1 with API 1.16.1 (<https://opensubsonic.github.io/>, repository <https://github.com/opensubsonic/open-subsonic-api> at commit `dfbfccf`, 2026-11-13).
- RFC 9110 range requests and conditional requests; RFC 6266 `Content-Disposition`; RFC 9457 problem details; CloudEvents 1.0; the IETF Idempotency-Key draft.
- ID3v2.3/ID3v2.4 (id3.org), Vorbis comment (Xiph.org), FLAC (RFC 9639), ISO/IEC 14496-12/-14 MP4 metadata atoms as used by iTunes, MusicBrainz Picard tag mapping for MusicBrainz identifiers.
- Extended M3U (de-facto, `.m3u8` = UTF-8) for playlists; there is no formal standard, and RFC 8216's M3U8 is an HLS profile, not a playlist exchange format. ListenBrainz JSON listen format for play history export; no standard exists for listening history.
- W3C Media Session API for OS media controls in the web player.

## Non-Goals

- Internet metadata (MusicBrainz, Last.fm, lyrics, artist images); Music declares no `http_outbound`.
- Writing tags to files or editing metadata in Stube.
- Legacy Subsonic salted-token (`t`/`s`) authentication: answered with error 41 (design D9).
- Subsonic podcasts, internet radio, jukebox, chat, video, HLS, user management, shares; the OpenSubsonic `transcoding`, `playbackReport` and `sonicSimilarity` extensions.
- Gapless playback, crossfade, ReplayGain normalisation in the web player, sidecar lyrics and cue sheets, smart playlists, recommendations, live remote control.
- A native Flutter music UI (the General app hosts the web bundle).
- Any other compatibility layer (no Ampache, no DLNA/UPnP).

## Capabilities

### New Capabilities

- `music-library`: indexing audio files from Files into tracks, albums, artists and genres; tag reading and normalisation; artwork; authorization model; browse endpoints over REST and MCP; search source; events; library status and rescan.
- `music-streaming`: streaming originals with range requests, on-the-fly transcoding with profiles, limits and the scratch cache, and artwork delivery.
- `music-collections`: playlists, favourites and ratings, play history and now playing, the saved play queue, export and purge.
- `opensubsonic`: the OpenSubsonic protocol mount, its authentication decision, envelope, error mapping and endpoint set.
- `music-web-ui`: library views, the queue, and the persistent mini-player background surface in the web desktop and on phones.
- `scratch-space`: the core provider of the reserved `scratch` capability.

### Modified Capabilities

None (no main specs exist yet). Amendments to api-gateway, identity, blob-storage and authorization are stated in design.md ("Amendments to core changes").

## Dependencies

All eight core changes. Other MVP changes: `files` (file events, external content reads, `files/file` authz type, export layout), `client-architecture` (module UI contract, background surfaces, mini-player host, Settings), `mobile-apps` (hosting in the General app), `distribution` (ffmpeg in the image, scratch volume). Details in design.md "Cross-change needs".

## Impact

- Module, plus one core provider: new crate `server/crates/stube-music`; `stube-sdk` gains the `Scratch` trait and accessor (additive, the next minor of the module contract in landing order); `stube` registers the provider and the `[scratch]` section.
- New database schema `m_music`; derived blobs (artwork) in each household's blob prefix; temporary files under `<data_dir>/scratch/music/`.
- OpenAPI grows by the music routes; the Dart client is regenerated. The web module bundle is embedded in the crate.
- Operations: the server image needs `ffmpeg` on `PATH` for transcoding; without it Music serves originals only.
