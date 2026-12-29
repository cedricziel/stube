/**
 * The account menu's actions (design D9, D16): the account's households, switching the session
 * to another one, and signing out. Both changes leave the page, so the shell starts afresh.
 */
import type { ApiAccess } from "@stube/sdk";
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
  signOut(): Promise<void>;
  /** Loads the page again; false when an open window refuses to close. */
  restart(): Promise<boolean>;
}

export interface AccountEnv {
  readonly api: ApiAccess;
  readonly reload: () => void;
  readonly assign: (url: string) => void;
  readonly windowStorage: WindowLayoutStorage;
  /** Asks the open windows' close guards; false when one keeps its window open. */
  readonly mayLeave: () => Promise<boolean>;
}

export function createAccount({
  api,
  reload,
  assign,
  mayLeave,
  windowStorage,
}: AccountEnv): Account {
  return {
    async households() {
      const all: Household[] = [];
      let cursor: string | null = null;
      do {
        const query: string =
          cursor === null ? "" : `?cursor=${encodeURIComponent(cursor)}`;
        const response = await expectOk(
          await api.fetch(`/api/v1/me/households${query}`, {
            method: "GET",
            headers: { accept: "application/json" },
          }),
          "listing households",
        );
        const page = (await response.json()) as {
          items: Household[];
          next_cursor: string | null;
        };
        for (const { id, name, role, current } of page.items)
          all.push({ id, name, role, current });
        cursor = page.next_cursor;
      } while (cursor !== null);
      return all;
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
      reload();
    },
    async signOut() {
      if (!(await mayLeave())) return;
      await expectOk(
        await api.fetch("/bff/logout", { method: "POST" }),
        "signing out",
      );
      sessionChanged();
      clearWindowLayouts(windowStorage);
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
