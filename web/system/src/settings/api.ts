/** `/api/v1/me` shapes (identity specs `accounts` and `authentication`). */
export interface Me {
  readonly id: string;
  readonly username: string;
  readonly display_name: string;
  readonly email: string | null;
  readonly email_verified: boolean;
  readonly instance_admin: boolean;
  /** A BCP 47 tag, or null to follow each device. */
  readonly language: string | null;
  /** Whether a password signs in; absent from older servers. */
  readonly password_sign_in?: boolean;
}

/** A browser session or refresh-token grant from `GET /api/v1/me/sessions`. */
export interface SessionItem {
  readonly id: string;
  /** The client's display name. */
  readonly client: string;
  /** The household's name, if the session is bound to one. */
  readonly household: string | null;
  readonly created_at: string;
  readonly last_used_at: string | null;
  readonly ip: string | null;
  /** True for the session this request came from. */
  readonly current: boolean;
}

/** An app password from `GET /api/v1/me/app-passwords` (identity group 15; shape assumed). */
export interface AppPassword {
  readonly id: string;
  readonly name: string;
  /** The value's first characters, to tell passwords apart. */
  readonly prefix: string;
  /** The household it acts in. */
  readonly household_id: string;
  readonly scopes: readonly string[];
  readonly created_at: string;
  readonly last_used_at: string | null;
}

/** `POST /api/v1/me/app-passwords`: the new app password with its value, sent only once. */
export interface CreatedAppPassword extends AppPassword {
  readonly password: string;
}

/** A personal access token from `GET /api/v1/me/tokens` (identity group 15; shape assumed). */
export interface AccessToken {
  readonly id: string;
  readonly name: string;
  readonly prefix: string;
  readonly scopes: readonly string[];
  readonly expires_at: string;
  readonly created_at: string;
  readonly last_used_at: string | null;
}

/** `POST /api/v1/me/tokens`: the new token with its value, sent only once. */
export interface CreatedAccessToken extends AccessToken {
  readonly token: string;
}

/** An item of `GET /api/v1/me/households`. */
export interface MyHousehold {
  readonly id: string;
  readonly name: string;
  /** The caller's role there. */
  readonly role: string;
  /** True for the household this session is bound to. */
  readonly current: boolean;
}
