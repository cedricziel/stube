/** The words of Download, kept apart from the logic so a wording change touches nothing else. */

export const messages = {
  label: "Download",
  nothing: "There is nothing to download.",
  starting: (coming: string): string => `Downloading ${coming}.`,
  notStarted: "Didn't start? Try again",
  tryAgain: "Try again",
  gone: "That is no longer available.",
  failed: "The download couldn't start.",
  withoutClip: "Downloaded without the motion clip, which isn't available.",
} as const;
