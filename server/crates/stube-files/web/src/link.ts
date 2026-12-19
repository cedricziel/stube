/**
 * The canonical signed-in address of a Files item (files spec `files-web-ui` "Copy a signed-in
 * link"): `<origin>/app/files/{folder|file}/<global id>`, the shape the apps open (mobile-apps
 * 26.1). It names the item and nothing else, so it carries no query, fragment or credential, and
 * it opens only for people who are signed in and can already see the item.
 */
import { type ApiAccess, fillRoute } from "@stube/sdk";
import type { FileNode } from "./api.ts";

/** The module's own routes, as its `ClientSurface` declares them. */
const ROUTES = { folder: "/folder/{id}", file: "/file/{id}" } as const;

/**
 * `node`'s link on the address the window runs on. `basePath` is the window's module prefix and
 * `api` tells the origin: `mediaUrl` builds a same-origin URL for the host's own server.
 */
export function canonicalLink(
  api: ApiAccess,
  basePath: string,
  node: Pick<FileNode, "id" | "kind">,
): string {
  const { origin } = new URL(api.mediaUrl("/"));
  return origin + basePath + fillRoute(ROUTES[node.kind], { id: node.id });
}
