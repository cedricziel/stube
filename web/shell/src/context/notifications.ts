/** The signed-in person's inbox in this household, over `/api/v1/notifications`. */
import type { ApiAccess } from "@stube/sdk";
import { expectOk } from "./http.ts";

export interface Notice {
  readonly id: string;
  readonly title: string;
  readonly body: string;
  readonly created_at: string;
  readonly read_at?: string;
  readonly subject?: { readonly id: string; readonly title: string };
  readonly actor?: { readonly name?: string };
}

export interface Page {
  readonly items: readonly Notice[];
  readonly next_cursor?: string;
  /** At most 100; 100 means 100 or more. */
  readonly unread_count: number;
}

export interface Category {
  readonly id: string;
  readonly title: string;
  readonly channels: { readonly in_app: boolean };
}

const PATH = "/api/v1/notifications";

export function notificationClient(api: Pick<ApiAccess, "fetch">) {
  async function send(path: string, method = "GET", body?: unknown) {
    const response = await api.fetch(path, {
      method,
      ...(body === undefined
        ? {}
        : {
            headers: { "content-type": "application/json" },
            body: JSON.stringify(body),
          }),
    });
    return expectOk(response, "notifications");
  }
  const categories = async (response: Response) =>
    ((await response.json()) as { categories: Category[] }).categories;

  return {
    async list(cursor?: string): Promise<Page> {
      const query = cursor ? `?cursor=${encodeURIComponent(cursor)}` : "";
      return (await (await send(PATH + query)).json()) as Page;
    },
    markRead: (which: { ids: string[] } | { all: true }) =>
      send(`${PATH}/read`, "POST", which),
    dismiss: (id: string) => send(`${PATH}/${id}`, "DELETE"),
    preferences: async () => categories(await send(`${PATH}/preferences`)),
    async choose(category: string, inApp: boolean) {
      return categories(
        await send(`${PATH}/preferences`, "PATCH", {
          categories: { [category]: { in_app: inApp } },
        }),
      );
    },
  };
}

export type NotificationClient = ReturnType<typeof notificationClient>;

/** `99+` once the server stops counting. */
export const countText = (unread: number): string =>
  unread >= 100 ? "99+" : String(unread);
