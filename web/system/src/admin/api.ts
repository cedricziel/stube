/** What Admin reads and writes, by the names of the API document. */
import type { Schemas } from "../api.ts";

export type Invitation = Schemas["Invitation"];
export type CreatedInvitation = Schemas["CreatedInvitation"];
export type ReindexRun = Schemas["ReindexRun"];
export type JoinRule = Schemas["JoinRule"];
/** A provider a join rule may name: one marked `trusted_for_auto_join`. */
export type TrustedProvider = Schemas["JoinRuleProvider"];
/** `recovery_link_expires_at` is set while an unused recovery link still works. */
export type AdminAccount = Schemas["AdminAccount"];
/** `url` is `<public_url>/recover/<token>`; whoever has it can take over the account. */
export type CreatedRecoveryLink = Schemas["CreatedRecoveryLink"];
/**
 * `account` is null once the account was deleted; `issued_by` is null for a link made on the
 * server host, or once the issuer was deleted.
 */
export type RecoveryEntry = Schemas["RecoveryEntry"];
/** The client secret is never sent. */
export type IdentityProvider = Schemas["IdentityProvider"];
export type AdminHousehold = Schemas["AdminHousehold"];
/** Its households are UUIDs, or `["*"]` for every household. */
export type AdminMount = Schemas["AdminMount"];
/** Where folders can be added. */
export type MountRoot = Schemas["MountRoot"];
export type HostFolder = Schemas["HostFolder"];
export type HostFolders = Schemas["HostFolders"];
/** One version of a module from a release, with what its actions can do. */
export type ModulePackage = Schemas["ModulePackage"];
export type ModulePackageAction = Schemas["ModulePackageAction"];
