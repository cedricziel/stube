/**
 * `/api/v1/household` shapes (identity spec `accounts`). The spec names the fields; the JSON
 * is assumed until identity group 22 lands.
 */
import type { Role } from "./roles.ts";

/** `GET /api/v1/household`, sent with an `ETag`. */
export interface Household {
  readonly id: string;
  readonly name: string;
}

/** An item of `GET /api/v1/household/members`; `email` is null when the account has none. */
export interface Member {
  readonly id: string;
  readonly kind: "person" | "service";
  readonly display_name: string;
  readonly username: string;
  readonly email: string | null;
  role: Role;
}

/** A pending invitation from `GET /api/v1/household/invitations`. */
export interface Invitation {
  readonly id: string;
  readonly role: Role;
  readonly expires_at: string;
  readonly max_uses: number;
  readonly uses: number;
  readonly created_at: string;
}

/** `POST /api/v1/household/invitations` answers once with the link. */
export interface CreatedInvitation {
  readonly id: string;
  readonly expires_at: string;
  /** `<public_url>/invite/<token>`; the server keeps only the token's hash. */
  readonly url: string;
}

/**
 * An item of `GET /api/v1/household/modules` (core-foundation D14). Disabled modules carry no
 * `surface`, but `name` still names them; `content_reads` is the manifest declaration (reconciliation F21).
 */
export interface HouseholdModule {
  readonly id: string;
  readonly name?: string;
  /** The name in other languages, by tag such as `de`. */
  readonly names?: Readonly<Record<string, string>>;
  readonly version: string;
  readonly enabled: boolean;
  readonly content_reads?: readonly string[];
}

/**
 * An item of `GET /api/v1/storage/quotas` (blob-storage group 14): one per member, with the
 * account's logical usage. `limit_bytes` is null without a quota. The JSON is assumed.
 */
export interface AccountQuota {
  readonly account_id: string;
  limit_bytes: number | null;
  readonly used_bytes: number;
  readonly reserved_bytes: number;
}

/** A reindex run (search-and-activity, `POST /api/v1/search/reindex`). */
export interface ReindexRun {
  readonly id: string;
  readonly state: "queued" | "running" | "completed" | "failed";
}

/** `GET`/`PUT /api/v1/search/settings`: `simple` or one of discovery's `search.languages`. */
export interface SearchSettings {
  readonly language: string;
}

/** A household join rule (identity `core.household_join_rules`); the JSON is assumed. */
export interface JoinRule {
  readonly id: string;
  readonly provider_id: string;
  readonly match_kind: "email_domain" | "claim";
  /** The claim's name; null for `email_domain`. */
  readonly claim: string | null;
  readonly value: string;
  readonly role: "member" | "guest";
  readonly status: "pending" | "active";
}

/** Something the server names for display: an account or a provider. */
export interface Named {
  readonly id: string;
  readonly display_name: string;
}

/** A provider a join rule may name: one marked `trusted_for_auto_join`. */
export type TrustedProvider = Named;

/**
 * `GET /api/v1/household/join-rules`. The spec names no way for owners to list trusted
 * providers, so this assumes the list carries them.
 */
export interface JoinRules {
  readonly items: readonly JoinRule[];
  readonly providers: readonly TrustedProvider[];
}

/** An item of `GET /api/v1/admin/accounts`: a person, whatever their households. */
export interface AdminAccount {
  readonly id: string;
  readonly username: string;
  readonly display_name: string;
  readonly status: "active" | "disabled";
  readonly instance_admin: boolean;
  /** Set while an unused recovery link still works. */
  readonly recovery_link_expires_at: string | null;
}

/** `POST /api/v1/admin/accounts/{id}/recovery-link` answers once with the link. */
export interface CreatedRecoveryLink {
  /** `<public_url>/recover/<token>`; whoever has it can take over the account. */
  readonly url: string;
  readonly expires_at: string;
}

/** An entry of `GET /api/v1/household/audit/recoveries` (identity `core.recovery_audit`). */
export interface RecoveryEntry {
  readonly id: string;
  /** Null once the account was deleted. */
  readonly account: Named | null;
  /** Null for a link made on the server host, or once the issuer was deleted. */
  readonly issued_by: Named | null;
  readonly issued_at: string;
  readonly used_at: string | null;
}

/** An item of `GET /api/v1/admin/identity-providers`; the client secret is never sent. */
export interface IdentityProvider {
  readonly id: string;
  readonly slug: string;
  readonly display_name: string;
  readonly issuer: string;
  readonly client_id: string;
  readonly has_client_secret: boolean;
  readonly scopes: readonly string[];
  readonly enabled: boolean;
  readonly allow_account_creation: boolean;
  readonly trusted_for_auto_join: boolean;
}

/** One entry of `GET /api/v1/admin/households`. */
export interface AdminHousehold {
  readonly id: string;
  readonly name: string;
}

/** One entry of `GET /api/v1/admin/files/mounts`: a folder the settings file names. */
export interface AdminMount {
  readonly id: string;
  readonly path: string;
  /** Household UUIDs, or `["*"]` for every household. */
  readonly configured_households: readonly string[];
  readonly admin_households: readonly string[];
  readonly state_at_startup: "present" | "missing";
  /** The folder overlaps one that Stube keeps its own data in, so it is never opened. */
  readonly overlaps_server_folders: boolean;
}
