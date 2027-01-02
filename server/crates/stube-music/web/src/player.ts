/** What the player needs to know about a queued track. */
export interface Playable {
  readonly id: string;
  readonly title: string;
  readonly artists: string;
  readonly album: string;
  readonly artwork: string | null;
}

/** The track the player holds, and whether it is stopped. */
export interface Now {
  readonly id: string;
  readonly paused: boolean;
}

export interface PlayerHandle {
  play(tracks: Playable[], start: number): void;
  toggle(): void;
  check(): Promise<void>;
}

/** Seconds as `m:ss`, with hours in front once there are any. */
export function clock(seconds: number): string {
  const whole = Math.floor(seconds);
  const two = (n: number) => String(n).padStart(2, "0");
  const hours = Math.floor(whole / 3600);
  const minutes = Math.floor(whole / 60) % 60;
  const start = hours ? `${String(hours)}:${two(minutes)}` : String(minutes);
  return `${start}:${two(whole % 60)}`;
}
