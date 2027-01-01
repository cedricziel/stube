import type { ApiAccess } from "@stube/sdk";
import type { FileNode, Space } from "./api.ts";
import { clientOf, type Schemas } from "./client.ts";

/** What the server calls the root of every person's own space. */
const ROOT = "Home";

type Owner = NonNullable<FileNode["shared_space"]>;

export type Resolved = Schemas["ResolveResult"]["items"][number];

/** The objects as the server describes them, with the space of somebody else they lie in. */
export async function resolveObjects(
  api: ApiAccess,
  ids: readonly string[],
  signal?: AbortSignal,
): Promise<Resolved[]> {
  const { data } = await clientOf(api).POST("/api/v1/objects/resolve", {
    body: { ids: [...ids] },
    ...(signal && { signal }),
  });
  return data.items;
}

const asked = new WeakMap<ApiAccess, Map<string, Promise<Owner | null>>>();

/** Whose whole space the folder is, or null for a folder that only bears the name. */
function ownerOf(api: ApiAccess, id: string): Promise<Owner | null> {
  const known = asked.get(api) ?? new Map<string, Promise<Owner | null>>();
  asked.set(api, known);
  const before = known.get(id);
  if (before) return before;
  const answer = resolveObjects(api, [id])
    .then(([item]) => {
      const space = item?.shared_space;
      return space?.itself ? { owner: space.owner_name ?? undefined } : null;
    })
    .catch((error: unknown) => {
      // A name is a nicety: the folder is shown without it, and the next read asks again.
      console.error(error);
      known.delete(id);
      return null;
    });
  known.set(id, answer);
  return answer;
}

/**
 * The path from its highest folder down. When that is the whole space of somebody else, it says
 * so, because its name is that of everybody's own space.
 */
export async function withOwner(
  api: ApiAccess,
  path: readonly FileNode[],
  spaces: readonly Space[],
): Promise<readonly FileNode[]> {
  const [first, ...below] = path;
  if (
    first?.name !== ROOT ||
    first.parent ||
    spaces.some((space) => space.root === first.id)
  )
    return path;
  const owner = await ownerOf(api, first.id);
  return owner ? [{ ...first, shared_space: owner }, ...below] : path;
}

/** What a visitor of a link calls a folder: a whole space has the name of everybody's own. */
export const visitorLabel = (
  node: Pick<FileNode, "name" | "whole_space">,
  sharedFiles: string,
): string =>
  node.whole_space && node.name === ROOT ? sharedFiles : node.name;

/** What each folder of a path is called: above others, somebody's space goes by their name alone. */
export const pathLabels = (
  path: readonly FileNode[],
  label: (node: FileNode) => string,
): string[] =>
  path.map((node, i) => {
    const owner = i < path.length - 1 ? node.shared_space?.owner : undefined;
    return owner ?? label(node);
  });
