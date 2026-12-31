/** What the player needs to know about a queued track. */
export interface Playable {
  readonly id: string;
  readonly title: string;
  readonly artists: string;
  readonly artwork: string | null;
}

export interface PlayerHandle {
  play(tracks: Playable[], start: number): void;
  check(): Promise<void>;
}
