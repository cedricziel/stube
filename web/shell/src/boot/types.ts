/**
 * What the shell reads at boot: `GET /bff/session` (design D16), which is no part of the API
 * document, and `GET /api/v1/ui/manifest` (design D6).
 */
import type { components } from "@stube/sdk/openapi";

export interface Session {
  readonly account_id: string;
  readonly household_id: string;
  readonly display_name: string;
  /** The language the person chose, or null to follow the device. */
  readonly language: string | null;
  /** The role in the bound household: `owner`, `admin` or `member`. */
  readonly role: string;
  /** The scopes of the household token family. */
  readonly scopes: readonly string[];
  readonly csrf_token: string;
  readonly admin: {
    readonly active: boolean;
    readonly auth_time: string;
  } | null;
  readonly idle_expires_at: string;
}

type Schemas = components["schemas"];

export type NavEntry = Schemas["NavEntry"];
export type ClientSurface = Schemas["ClientSurface"];
export type BackgroundDecl = Schemas["UiBundleBackground"];
/** `entry` is the absolute path of the entry module, loaded with `import()`. */
export type BundleInfo = Schemas["UiBundle"];
/** `bundle` is null when the module has no web UI, or it was not built (`reason`). */
export type ManifestModule = Schemas["UiModule"];
export type Manifest = Schemas["ShellManifest"];
