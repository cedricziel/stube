/** Finds the place of a text kept on the device on the server again. */
import { type ApiAccess, ProblemError } from "@stube/sdk";
import { transient } from "@stube/upload";
import { versions, versionText } from "../api.ts";
import { type Base, exact, readNote } from "../note-save.ts";
import { type Began, hashOf } from "./kept.ts";

export type Found =
  /** The server has exactly this text. */
  | { readonly kind: "saved" }
  /**
   * Without a text in `base`, nothing tells what somebody else changed. It then names no version
   * either, also not the present one, so a save replaces nothing and keeps both.
   */
  | { readonly kind: "goes-on"; readonly base: Base }
  /** The note is gone, or not for this person any more. Which of the two is not said. */
  | { readonly kind: "no-access" }
  | { readonly kind: "later" };

/** How many earlier texts are read when the version is not known. */
const LOOKS = 10;

export async function find(
  api: ApiAccess,
  text: string,
  began: Began,
  signal: AbortSignal,
): Promise<Found> {
  try {
    const { file, etag, hash } = began;
    const now = await readNote(api, file, signal);
    const current = now ? exact(now.bytes) : undefined;
    if (current === text) return { kind: "saved" };
    if (
      current !== undefined &&
      now?.etag &&
      (hash ? (await hashOf(current)) === hash : now.etag === etag)
    )
      return { kind: "goes-on", base: { file, etag: now.etag, text: current } };
    const before = hash
      ? await earlier(api, file, etag, hash, signal)
      : undefined;
    return {
      kind: "goes-on",
      base:
        before === undefined
          ? { file, etag: "" }
          : { file, etag, text: before },
    };
  } catch (error) {
    if (
      error instanceof ProblemError &&
      (error.status === 403 || error.status === 404)
    )
      return { kind: "no-access" };
    // Whatever else it is, the text stays on the device.
    return { kind: "later" };
  }
}

/** The text with `hash` among the earlier ones. A save may have joined it, so it need not be there. */
async function earlier(
  api: ApiAccess,
  file: string,
  etag: string,
  hash: string,
  signal: AbortSignal,
): Promise<string | undefined> {
  try {
    // A version's number is its entity tag.
    const known = /^"(\d+)"$/.exec(etag)?.[1];
    const numbers = known
      ? [Number(known)]
      : ((await versions(api, file, signal)).items ?? [])
          .slice(0, LOOKS)
          .map((one) => one.version);
    for (const number of numbers) {
      const text = await versionText(api, file, number, signal);
      if (text !== null && (await hashOf(text)) === hash) return text;
    }
  } catch (error) {
    // Without the history both texts are kept. Without an answer it is asked again.
    if (transient(error)) throw error;
  }
  return undefined;
}
