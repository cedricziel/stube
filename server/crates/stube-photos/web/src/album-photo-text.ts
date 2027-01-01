/**
 * What the grid of an open album says of an answer. Only that grid imports this, so its texts stay
 * out of the window's entry.
 */
import { ProblemError } from "@stube/sdk";
import {
  editFailure,
  type CoverFailure,
  type RemoveAnswer,
  type RemoveResult,
} from "./albums.ts";
import {
  albumPhotosEn,
  type AlbumPhotosTexts,
} from "./texts/album-photos-en.ts";

export function coverFailure(
  error: unknown,
  texts: AlbumPhotosTexts = albumPhotosEn,
): CoverFailure {
  const failure = editFailure(error);
  switch (failure.kind) {
    case "stale":
      return { kind: "stale" };
    case "gone":
      return { kind: "failed", message: texts.coverGone };
    case "fields":
      return { kind: "failed", message: texts.coverRefused };
    case "failed":
      return { kind: "failed", message: texts.coverFailed };
  }
}

/**
 * What the answer to a removal of the single photo `id` is. The photo is `removed` or it was
 * `skipped`, which is `gone`: it was not in the album for the caller. Any other answer is not one
 * this client can tell more about, and is a failure that may be tried again.
 */
export function removeAnswer(
  result: RemoveResult,
  id: string,
  own = true,
  texts: AlbumPhotosTexts = albumPhotosEn,
): RemoveAnswer {
  if (result.removed.includes(id))
    return {
      kind: "removed",
      message: own ? texts.removed : texts.removedOfOthers,
    };
  if (result.skipped.some((skipped) => skipped.id === id))
    return { kind: "gone", message: texts.notInAlbum };
  return { kind: "failed", message: texts.removeFailed };
}

/**
 * What removing a selection did, in a sentence, built only from the server's own answer: the photos
 * it removed and the ones it did not find in the album (its only reason to skip). `notSent` counts
 * the selected photos that were left out of the request because a removal of them was already
 * pending; they are said as such and not counted as either. `own` is whether all of them are in
 * the member's library.
 */
export function removeSummary(
  result: RemoveResult,
  notSent = 0,
  own = true,
  texts: AlbumPhotosTexts = albumPhotosEn,
): string {
  const removed = result.removed.length;
  const missing = result.skipped.length;
  const parts: string[] = [];
  if (removed > 0) parts.push(texts.summary.removed(removed));
  if (missing > 0) parts.push(texts.summary.missing(missing));
  if (notSent > 0) parts.push(texts.summary.leftOut(notSent));
  if (removed > 0) parts.push(texts.summary.kept(removed, own));
  return parts.length > 0 ? parts.join(" ") : texts.summary.nothing;
}

/** What a failed removal of a selection says: the server's own title when it gave one. */
export function bulkRemoveFailure(
  error: unknown,
  texts: AlbumPhotosTexts = albumPhotosEn,
): string {
  if (
    error instanceof ProblemError &&
    error.status !== 404 &&
    error.status !== 403
  ) {
    const title = error.title.trim();
    if (error.type !== "about:blank" && title !== "") return title;
  }
  return removeFailure(error, texts).message;
}

/** What a failed removal says; a missing or forbidden album is gone for the member alike. */
export function removeFailure(
  error: unknown,
  texts: AlbumPhotosTexts = albumPhotosEn,
): Extract<RemoveAnswer, { kind: "failed" }> {
  if (
    error instanceof ProblemError &&
    (error.status === 404 || error.status === 403)
  )
    return { kind: "failed", message: texts.albumGone };
  return { kind: "failed", message: texts.removeFailed };
}
