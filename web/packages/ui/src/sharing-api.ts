/**
 * The sharing calls a module makes outside the share panel. Each one loads `sharing.ts` on first
 * use: everything `@stube/ui` exports is part of the shell's initial load, which has a budget
 * (design D18).
 */
import type * as Sharing from "./sharing.ts";

const sharing = () => import("./sharing.ts");

/** Whether the caller holds a permission on an object. */
export const allowed = async (
  ...args: Parameters<typeof Sharing.allowed>
): ReturnType<typeof Sharing.allowed> => (await sharing()).allowed(...args);

/** Every share that names the caller, a group of theirs or their household. */
export const sharesWithMe = async (
  ...args: Parameters<typeof Sharing.sharesWithMe>
): ReturnType<typeof Sharing.sharesWithMe> =>
  (await sharing()).sharesWithMe(...args);

/** The household's members. */
export const listMembers = async (
  ...args: Parameters<typeof Sharing.listMembers>
): ReturnType<typeof Sharing.listMembers> =>
  (await sharing()).listMembers(...args);

/** Removes a share or revokes a link. */
export const unshare = async (
  ...args: Parameters<typeof Sharing.unshare>
): ReturnType<typeof Sharing.unshare> => (await sharing()).unshare(...args);

export const myLinks = async (
  ...args: Parameters<typeof Sharing.myLinks>
): ReturnType<typeof Sharing.myLinks> => (await sharing()).myLinks(...args);
export const createLink = async (
  ...args: Parameters<typeof Sharing.createLink>
): ReturnType<typeof Sharing.createLink> =>
  (await sharing()).createLink(...args);

/** The shares of at most 100 objects. */
export const sharesOfObjects = async (
  ...args: Parameters<typeof Sharing.sharesOfObjects>
): ReturnType<typeof Sharing.sharesOfObjects> =>
  (await sharing()).sharesOfObjects(...args);

/** The live links of at most 100 objects. */
export const linksOfObjects = async (
  ...args: Parameters<typeof Sharing.linksOfObjects>
): ReturnType<typeof Sharing.linksOfObjects> =>
  (await sharing()).linksOfObjects(...args);
