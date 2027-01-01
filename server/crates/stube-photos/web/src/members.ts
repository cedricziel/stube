import type { ApiAccess } from "@stube/sdk";
import { listMembers } from "@stube/ui";
import { getContext, setContext } from "svelte";

const CALLER = Symbol("caller");
/** Tells the screens below whose session this is; called once, by the module's root. */
export const provideCaller = (accountId: string | null): void => {
  setContext(CALLER, accountId);
};
/** The account whose session this is; null for a share link. */
export const callerId = (): string | null =>
  getContext<string | null | undefined>(CALLER) ?? null;

/**
 * The household's members by account id, to name who shared an album: modules have no name lookup.
 * Names are a nicety, so a list that cannot be read is an empty one and the screens leave "Shared by" out.
 */
export async function memberNames(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<ReadonlyMap<string, string>> {
  try {
    return new Map(
      (await listMembers(api, signal)).map((member) => [
        member.id,
        member.display_name,
      ]),
    );
  } catch {
    return new Map();
  }
}
