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
 * `surface`; `content_reads` is the manifest declaration (reconciliation F21).
 */
export interface HouseholdModule {
  readonly id: string;
  readonly version: string;
  readonly enabled: boolean;
  readonly surface?: { readonly nav?: { readonly name: string } | null } | null;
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

/**
 * `GET`/`PUT /api/v1/search/settings`. `language` is `simple` or one of discovery's
 * `search.languages`; a `PUT` may answer with the reindex it started (assumed).
 */
export interface SearchSettings {
  readonly language: string;
  readonly reindex?: ReindexRun;
}
