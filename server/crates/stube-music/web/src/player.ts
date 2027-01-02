/** What the player needs to know about a queued track. */
export interface Playable {
  readonly id: string;
  readonly title: string;
  readonly artists: string;
  readonly album: string;
  /** The album's id, where the song has one. */
  readonly albumId: string | undefined;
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

/** How long an album is, in hours and whole minutes. */
export function lasting(ms: number, locale: string): string {
  const all = Math.max(1, Math.round(ms / 60_000));
  const of = (count: number, unit: "hour" | "minute") =>
    new Intl.NumberFormat(locale, { style: "unit", unit }).format(count);
  const hours = Math.floor(all / 60);
  return [
    ...(hours ? [of(hours, "hour")] : []),
    ...(all % 60 ? [of(all % 60, "minute")] : []),
  ].join(" ");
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
