/** The line about mounted folders, fetched with it. */
import { photosTexts } from "./index.ts";

export const mountedEn = {
  locale: "en",
  read: (read: string, all: string): string =>
    `Photos has read ${read} of ${all} photos and videos from mounted folders.`,
  full: "The server is almost full. Photos goes on when there is more room.",
};

export type MountedTexts = typeof mountedEn;

/** These texts for the window a component is in; call it while the component is set up. */
export const mountedTexts = (): MountedTexts =>
  photosTexts().mounted ?? mountedEn;
