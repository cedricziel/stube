import type { ApiAccess } from "@stube/sdk";
import { listMembers } from "@stube/ui";

/**
 * The household's members by account id, to name who shared an album: modules have no name lookup.
 * Names are a nicety, so a list that cannot be read is an empty one and the screens leave "Shared by" out.
 */
export async function memberNames(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<ReadonlyMap<string, string>> {
  try {
    return new Map((await listMembers(api, signal)).map((member) => [member.id, member.display_name]));
  } catch {
    return new Map();
  }
}
