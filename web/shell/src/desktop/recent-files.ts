/** Home's recently changed files, by the same rules as Hub's (`stube_core/recent_files.dart`). */
import type { ModuleContext } from "@stube/sdk";
import { createApiClient } from "@stube/sdk/client";
import type { paths } from "@stube/sdk/openapi";
import { ICON_NAMES, type IconName } from "@stube/tokens/icons";

export interface RecentFile {
  readonly id: string;
  readonly name: string;
  /** The icon of the file's kind, as Files shows it. */
  readonly icon: IconName;
  readonly changedAt: Date;
  readonly folder: string | undefined;
}

type Api = Pick<ModuleContext["api"], "fetch">;

/**
 * Documents and text files kept by Stube that the person may view, the last changed first.
 * Pictures, videos and music are left out, so a phone's backup does not fill the list, and so
 * are mounted libraries. The server checks access.
 */
export async function recentFiles(
  api: Api,
  household: string,
  signal: AbortSignal,
): Promise<RecentFile[]> {
  const client = createApiClient<paths>(api);
  const { data } = await client.GET("/api/v1/search", {
    params: {
      // The document lists `facet.<key>` as one name; the server takes each key.
      query: {
        type: "files/file",
        "facet.origin": "managed",
        "facet.media": ["application", "text"],
        limit: "4",
      } as { type: string; limit: string },
    },
    signal,
  });
  // Asked after the files, so that a switch in another tab between the two is seen.
  const { data: households } = await client.GET("/api/v1/me/households", {
    signal,
  });
  const current = households.items.find((item) => item.current)?.id;
  if (current !== household) return [];
  return data.items.slice(0, 4).flatMap((item) => {
    const changedAt = new Date(item.updated_at);
    if (item.type !== "files/file" || Number.isNaN(changedAt.getTime()))
      return [];
    return [
      {
        id: item.id,
        name: item.title,
        icon: ICON_NAMES.find((name) => name === item.icon) ?? "file",
        changedAt,
        folder: item.subtitle?.split(" › ").at(-1),
      },
    ];
  });
}
