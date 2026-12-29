/**
 * What the shell reads at boot: `GET /bff/session` (design D16) and `GET /api/v1/ui/manifest`
 * (design D6). Hand-written until the generated OpenAPI types (group 5) cover them.
 */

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

export interface NavEntry {
  readonly name: string;
  readonly icon: string;
  /** The name in other languages, by tag such as `de`. */
  readonly names?: Readonly<Record<string, string>>;
}

export interface ClientSurface {
  readonly nav: NavEntry | null;
  /** Module-qualified route patterns, such as `/files/folder/{id}`. */
  readonly routes: readonly string[];
  readonly open_with: readonly {
    readonly mime: string;
    readonly route: string;
  }[];
  readonly share_targets: readonly {
    readonly mime: string;
    readonly route: string;
  }[];
}

export interface BackgroundDecl {
  readonly id: string;
  readonly slot: "mini-player";
  readonly title: string;
  readonly autostart?: boolean;
}

export interface BundleInfo {
  /** Absolute path of the entry module, loaded with `import()`. */
  readonly entry: string;
  readonly css: readonly string[];
  /** The web contract range the bundle supports, such as `^1`. */
  readonly contract: string;
  readonly runtime: "shared" | "bundled";
  readonly windows: {
    readonly multi: boolean;
    readonly default_size?: readonly [number, number];
    readonly min_size?: readonly [number, number];
  };
  readonly backgrounds: readonly BackgroundDecl[];
  readonly accepts: readonly string[];
}

export interface ManifestModule {
  readonly id: string;
  readonly version: string;
  /** False when the session lacks `<module>:read`. */
  readonly authorized: boolean;
  readonly surface: ClientSurface;
  /** Null when the module has no web UI, or it was not built (`reason`). */
  readonly bundle: BundleInfo | null;
  readonly reason?: string;
  readonly content_reads: readonly string[];
  /** The module whose bundle and switch an app uses; absent for a module itself. */
  readonly app_of?: string;
}

export interface Manifest {
  /** Changes with the shell build and every bundle's metadata. */
  readonly build: string;
  readonly contract: string;
  readonly runtime: { readonly svelte: string };
  readonly import_map: { readonly imports: Readonly<Record<string, string>> };
  readonly household: { readonly id: string; readonly name: string };
  /** Enabled modules in dock order. */
  readonly modules: readonly ManifestModule[];
  readonly system_apps: readonly ("search" | "settings" | "admin")[];
  readonly features: {
    readonly notifications: boolean;
    readonly web_push: boolean;
    readonly semantic_search: boolean;
  };
}
