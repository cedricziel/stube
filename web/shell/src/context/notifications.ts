/** The signed-in person's inbox in this household, over `/api/v1/notifications`. */
import type { ApiAccess } from "@stube/sdk";
import { createApiClient } from "@stube/sdk/client";
import type { components, paths } from "@stube/sdk/openapi";

type Schemas = components["schemas"];

export type Notice = Schemas["NotificationItem"];
/** `unread_count` is at most 100; 100 means 100 or more. */
export type Page = Schemas["NotificationList"];
export type Category = Schemas["CategoryPreference"];

export function notificationClient(api: Pick<ApiAccess, "fetch">) {
  const client = createApiClient<paths>(api);

  return {
    async list(cursor?: string): Promise<Page> {
      const { data } = await client.GET("/api/v1/notifications", {
        params: { query: cursor ? { cursor } : {} },
      });
      return data;
    },
    markRead: (which: { ids: string[] } | { all: true }) =>
      client.POST("/api/v1/notifications/read", { body: which }),
    dismiss: (id: string) =>
      client.DELETE("/api/v1/notifications/{id}", { params: { path: { id } } }),
    async preferences(): Promise<Category[]> {
      const { data } = await client.GET("/api/v1/notifications/preferences");
      return data.categories;
    },
    async choose(category: string, inApp: boolean): Promise<Category[]> {
      const { data } = await client.PATCH("/api/v1/notifications/preferences", {
        body: { categories: { [category]: { in_app: inApp } } },
      });
      return data.categories;
    },
  };
}

export type NotificationClient = ReturnType<typeof notificationClient>;

/** `99+` once the server stops counting. */
export const countText = (unread: number): string =>
  unread >= 100 ? "99+" : String(unread);
