import type { SessionInfo } from "@stube/sdk";

/** For this person in this browser. */
const key = ({ householdId, accountId }: SessionInfo) =>
  `stube.contacts.hidden.${householdId}.${accountId ?? ""}`;

/** The IDs of the address books that were hidden here. */
export function lastHidden(session: SessionInfo): string[] {
  try {
    const kept: unknown = JSON.parse(
      localStorage.getItem(key(session)) ?? "[]",
    );
    return Array.isArray(kept)
      ? kept.filter((id) => typeof id === "string")
      : [];
  } catch {
    return [];
  }
}

export function keepHidden(session: SessionInfo, hidden: string[]) {
  try {
    if (hidden.length)
      localStorage.setItem(key(session), JSON.stringify(hidden));
    else localStorage.removeItem(key(session));
  } catch {
    // A browser that keeps nothing shows every address book the next time.
  }
}
