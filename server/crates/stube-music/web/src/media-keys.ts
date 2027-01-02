import type { Playable } from "./player.ts";

/** What media keys, a headset or the lock screen may ask of the player. */
export interface Steering {
  readonly play: () => void;
  readonly pause: () => void;
  readonly previous: () => void;
  readonly next: () => void;
  readonly seek: (seconds: number) => void;
}

/** What the browser shows of the player outside the page. */
export interface MediaKeys {
  show(track: Playable, cover: string | null, hasNext: boolean): void;
  state(paused: boolean): void;
  position(seconds: number, length: number): void;
  /** Takes back everything that was said about a track. */
  clear(): void;
}

export function mediaKeys(steer: Steering): MediaKeys {
  const session = navigator.mediaSession as MediaSession | undefined;

  function on(
    action: MediaSessionAction,
    handler: MediaSessionActionHandler | null,
  ) {
    try {
      session?.setActionHandler(action, handler);
    } catch {
      // A browser refuses an action that it does not know.
    }
  }

  return {
    show(track, cover, hasNext) {
      if (!session) return;
      session.metadata = new MediaMetadata({
        title: track.title,
        artist: track.artists,
        album: track.album,
        artwork: cover ? [{ src: cover }] : [],
      });
      on("play", steer.play);
      on("pause", steer.pause);
      on("previoustrack", steer.previous);
      on("nexttrack", hasNext ? steer.next : null);
      // Without the steps back and ahead: a phone shows those instead of previous and next.
      on("seekto", ({ seekTime }) => {
        if (seekTime !== undefined) steer.seek(seekTime);
      });
    },
    state(paused) {
      if (session) session.playbackState = paused ? "paused" : "playing";
    },
    position(seconds, length) {
      // The browser refuses a length it cannot count, and a place behind the end.
      if (length) {
        session?.setPositionState({
          duration: length,
          position: Math.min(seconds, length),
        });
      } else session?.setPositionState();
    },
    clear() {
      if (!session) return;
      session.metadata = null;
      session.playbackState = "none";
      session.setPositionState();
      for (const action of [
        "play",
        "pause",
        "previoustrack",
        "nexttrack",
        "seekto",
      ] as const)
        on(action, null);
    },
  };
}
