/**
 * Dragging nodes between windows (files design D21, spec `files-web-ui` "Drag between windows"):
 * what a drag carries and what a drop on a folder does.
 */
import type {
  ApiAccess,
  DropEffect,
  ObjectPayload,
  ObjectRef,
} from "@stube/sdk";
import { ProblemError } from "@stube/sdk";
import { type FileNode, copyNode, moveNode } from "./api.ts";

/** Object types a Files folder takes; refusing others with a hint is the shell's (design D13). */
export const ACCEPT: readonly string[] = ["files/file", "files/folder"];

export const refOf = (node: FileNode): ObjectRef => ({
  id: node.id,
  type: `files/${node.kind}`,
  title: node.name,
  ...(node.media_type ? { mime: node.media_type } : {}),
});

/** Whether a folder takes dropped items here; an external disk is read-only. */
export const canReceive = (folder: FileNode): boolean =>
  folder.origin === "managed";

/** Requests at a time for a drop; a drop of thousands must not flood the connection. */
const PARALLEL = 4;

/**
 * Moves or copies the dropped Files objects into `folder`; answers what failed, as a sentence.
 * Other modules' objects in the same drag are left alone: a photo's drag carries its file's id
 * beside the asset. Ids in `skip` are left alone too: the folder's ancestors, which cannot move
 * below themselves, and on a move the items already in it. The server checks permissions; a
 * refusal comes back as a failure.
 */
export async function dropInto(
  api: ApiAccess,
  folder: string,
  payload: ObjectPayload,
  effect: DropEffect,
  signal: AbortSignal,
  skip: ReadonlySet<string> = new Set(),
): Promise<string | undefined> {
  const items = payload.items.filter(
    (item) =>
      ACCEPT.includes(item.type) && item.id !== folder && !skip.has(item.id),
  );
  const act = effect === "copy" ? copyNode : moveNode;
  const failures: { item: ObjectRef; error: unknown }[] = [];
  let next = 0;
  const worker = async (): Promise<void> => {
    for (
      let item = items[next++];
      item && !signal.aborted;
      item = items[next++]
    ) {
      try {
        await act(api, item.id, folder, signal);
      } catch (error) {
        failures.push({ item, error });
      }
    }
  };
  await Promise.all(Array.from({ length: PARALLEL }, worker));
  const [first] = failures;
  // A closed window aborts what is left; that is not a failure to report.
  if (!first || signal.aborted) return undefined;
  const reason =
    first.error instanceof ProblemError
      ? first.error.title
      : "the connection failed";
  const what =
    failures.length === 1
      ? (first.item.title ?? "One item")
      : `${String(failures.length)} items`;
  return `${what} could not be ${effect === "copy" ? "copied" : "moved"}: ${reason}`;
}
