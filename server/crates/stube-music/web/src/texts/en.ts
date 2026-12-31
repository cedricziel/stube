/** Music in English. */
export const en = {
  library: "Music library",
  /** The lists that a person can look at. */
  views: {
    label: "Library",
    albums: "Albums",
    artists: "Artists",
    tracks: "Tracks",
  },
  tracks: (count: number) =>
    `${String(count)} ${count === 1 ? "track" : "tracks"}`,
  play: "Play",
  playAlbum: "Play album",
  /** A track without a title has only its button. */
  playOne: (title: string | null | undefined) => `Play ${title ?? "track"}`,
  pauseOne: (title: string | null | undefined) => `Pause ${title ?? "track"}`,
  open: "Open",
  actions: (name: string) => `Actions for ${name}`,
  albumGone: "This album is no longer available to you.",
  albumFailed: "Couldn’t play this album. Try again.",
  title: "Track title",
  find: "Find",
  loading: "Loading music",
  loadFailed: "Couldn’t load music",
  moreFailed: "Couldn’t load more.",
  more: "Show more",
  /** An address that leads nowhere. */
  noTrack: "Track unavailable",
  noPage: "Page unavailable",
  chooseView: "Choose a library view to continue.",
  appearsOn: "Appears on",
  disc: (number: number) => `Disc ${String(number)}`,
  empty: {
    albums: "No albums yet",
    artists: "No artists yet",
    tracks: "No tracks yet",
    add: "Add audio files to Files to see them here.",
    noMatch: "No matching tracks",
    tryOther: "Try another title.",
  },
  /** How far Music has read the household's own folders. */
  mounted: (read: string, all: string) =>
    `Music has read ${read} of ${all} songs from mounted folders.`,
  player: {
    label: "Player",
    playback: "Playback",
    previous: "Previous track",
    next: "Next track",
    play: "Play",
    pause: "Pause",
    position: "Position",
    of: (at: string, all: string) => `${at} of ${all}`,
    volume: "Volume",
    mute: "Mute",
    unmute: "Unmute",
    muted: "Muted",
    loading: "Loading…",
    tryAgain: "Try again",
    trackGone: "This track is no longer available to you.",
    /** Why a track does not play. */
    gone: "It is no longer available to you.",
    away: "Its storage is unavailable right now.",
    format: "This browser can’t play its format.",
    notLoaded: "It couldn’t be loaded.",
    skipped: (title: string, why: string) => `Skipped ${title}. ${why}`,
    failed: (title: string, why: string) => `Can’t play ${title}. ${why}`,
  },
};
