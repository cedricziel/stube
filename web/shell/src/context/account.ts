/**
 * The account menu's actions (design D9, D16): the account's households, switching the session
 * to another one, and signing out. Both changes leave the page, so the shell starts afresh.
 */
import type { Unsaved } from "@stube/kept";
import type { ApiAccess } from "@stube/sdk";
import { createApiClient } from "@stube/sdk/client";
import type { paths } from "@stube/sdk/openapi";
import {
  clearWindowLayouts,
  type WindowLayoutStorage,
} from "../desktop/persist.ts";
import { expectOk } from "./http.ts";
import { sessionChanged } from "./session-change.ts";

export interface Household {
  readonly id: string;
  readonly name: string;
  readonly role: string;
  /** The household this session is bound to. */
  readonly current: boolean;
}

export interface Account {
  households(): Promise<Household[]>;
  /**
   * Binds the session to `id`, then reloads; throws the problem when the switch fails. Does
   * nothing when an open window refuses to close, as `signOut` does.
   */
  switchTo(id: string): Promise<void>;
  /** How many notes have text that only this device has. */
  unsaved(): Promise<Unsaved>;
  /**
   * Text that only this device has stays, unless the person agreed to `forget` it. It goes after
   * the server ended the session, so that a sign-out that fails, as without a network, costs
   * nothing.
   *
   * `first` ends all sessions, this one too. It runs once every window agreed to close, as a
   * window cannot save after it. When it succeeded, nothing keeps the text any more.
   */
  signOut(options?: {
    readonly forget?: boolean;
    readonly first?: () => Promise<void>;
  }): Promise<void>;
  /** Loads the page again; false when an open window refuses to close. */
  restart(): Promise<boolean>;
}

export interface AccountEnv {
  readonly api: ApiAccess;
  readonly reload: () => void;
  readonly assign: (url: string) => void;
  readonly windowStorage: WindowLayoutStorage;
  readonly unsaved: () => Promise<Unsaved>;
  /** Deletes the person's unsaved text; false when it could not, which it tells them itself. */
  readonly forget: () => Promise<boolean>;
  /** Asks the open windows' close guards; false when one keeps its window open. */
  readonly mayLeave: () => Promise<boolean>;
  /** Called after the server accepted a household switch or sign-out. */
  readonly onSessionChange?: (() => void) | undefined;
}

export function createAccount({
  api,
  reload,
  assign,
  unsaved,
  forget: forgetTexts,
  mayLeave,
  windowStorage,
  onSessionChange,
}: AccountEnv): Account {
  return {
    async households() {
      const { data } = await createApiClient<paths>(api).GET(
        "/api/v1/me/households",
      );
      return data.items.map(({ id, name, role, current }) => ({
        id,
        name,
        role,
        current,
      }));
    },
    async switchTo(id) {
      if (!(await mayLeave())) return;
      await expectOk(
        await api.fetch("/bff/household", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ household_id: id }),
        }),
        "switching households",
      );
      sessionChanged();
      onSessionChange?.();
      reload();
    },
    unsaved,
    async signOut({ forget = false, first } = {}) {
      if (!(await mayLeave())) return;
      await first?.();
      try {
        await expectOk(
          await api.fetch("/bff/logout", { method: "POST" }),
          "signing out",
        );
      } catch (error) {
        // `first` ended this session already, so the rest must happen.
        if (!first) throw error;
      }
      sessionChanged();
      onSessionChange?.();
      clearWindowLayouts(windowStorage);
      if (forget && !(await forgetTexts())) return;
      // Boot finds no session at `/` and sends the browser to sign in.
      assign("/");
    },
    async restart() {
      if (!(await mayLeave())) return false;
      reload();
      return true;
    },
  };
}
