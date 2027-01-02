/**
 * `ctx.objects` and `ctx.openModule` (design D3, `openObject` resolution): resolve global ids
 * through the core, then open the object's deep link, or with a MIME type the enabled module
 * whose `open_with` matches it most specifically.
 */
import { texts } from "../texts/index.ts";
import type {
  ApiAccess,
  BaseContext,
  ObjectAccess,
  ObjectRef,
} from "@stube/sdk";
import { fillRoute } from "@stube/sdk";
import { createApiClient } from "@stube/sdk/client";
import type { paths } from "@stube/sdk/openapi";
import type { ManifestModule } from "../boot/types.ts";
import type { Toasts } from "./toasts.ts";
import { qualify, type Windows } from "./windows.ts";

export interface ObjectsOptions {
  readonly api: ApiAccess;
  /** What windows can show: enabled modules in dock order, then system apps. */
  modules(): readonly ManifestModule[];
  readonly windows: Windows;
  readonly toasts: Toasts;
}

/**
 * 3 for `image/jpeg`, 2 for `image/*`, 1 for `*\/*`, 0 when `pattern` does not match. MIME types
 * compare without case and parameters.
 */
function specificity(pattern: string, mime: string): number {
  const want = pattern.toLowerCase();
  const have = (mime.split(";")[0] ?? "").trim().toLowerCase();
  if (want === "*/*") return 1;
  if (want.endsWith("/*")) return have.startsWith(want.slice(0, -1)) ? 2 : 0;
  return want === have ? 3 : 0;
}

/**
 * The best `open_with` handler for `mime`; ties go to the earlier module in dock order. Modules
 * the session may not read are skipped, so an app that can show the object wins.
 */
function handlerFor(modules: readonly ManifestModule[], mime: string) {
  let best: { module: ManifestModule; route: string; score: number } | null =
    null;
  for (const module of modules) {
    if (!module.bundle || !module.authorized) continue;
    for (const { mime: pattern, route } of module.surface.open_with) {
      const score = specificity(pattern, mime);
      if (score > (best?.score ?? 0)) best = { module, route, score };
    }
  }
  return best;
}

const owner = (modules: readonly ManifestModule[], route: string) =>
  modules.find(
    (m) => m.bundle && (route === `/${m.id}` || route.startsWith(`/${m.id}/`)),
  );

/**
 * Search names only the list of a task. An app on a phone knows no other address, so the server
 * keeps it and the row is added here.
 */
function rowOf({ id, type }: ObjectRef, link: string): string {
  const named = type === "tasks/item" || type === "tasks/chore";
  if (!named || link.includes("?")) return link;
  return `${link}?task=${id.slice(id.lastIndexOf(":") + 1)}`;
}

export function createObjects(
  options: ObjectsOptions,
): { objects: ObjectAccess } & Pick<BaseContext, "openModule"> {
  const { windows, toasts } = options;
  const client = createApiClient<paths>(options.api);

  async function resolve(ids: readonly string[]): Promise<ObjectRef[]> {
    if (ids.length === 0) return [];
    const { data } = await client.POST("/api/v1/objects/resolve", {
      body: { ids: [...ids] },
    });
    return data.items.map(({ id, type, title, mime, deep_link }) => ({
      id,
      type,
      title,
      ...(mime ? { mime } : {}),
      deep_link,
    }));
  }

  return {
    objects: {
      resolve,
      async open(idOrRef, opts = {}) {
        let ref: ObjectRef | undefined =
          typeof idOrRef === "string" ? { id: idOrRef, type: "" } : idOrRef;
        if (ref.deep_link === undefined) [ref] = await resolve([ref.id]);
        if (!ref?.deep_link) {
          toasts.show(texts().opening.noItem, { kind: "error" });
          return;
        }
        const modules = options.modules();
        const mime =
          opts.mime ?? (ref.type === "files/file" ? ref.mime : undefined);
        const handler = mime === undefined ? null : handlerFor(modules, mime);
        const target = handler
          ? {
              module: handler.module,
              route: fillRoute(handler.route, { id: ref.id }),
            }
          : {
              module: owner(modules, ref.deep_link),
              route: rowOf(ref, ref.deep_link),
            };
        if (!target.module) {
          toasts.show(texts().opening.noAppForItem, {
            kind: "error",
          });
          return;
        }
        windows.open(target.module, {
          route: target.route,
          newWindow: opts.newWindow,
        });
      },
    },
    // A throw in the executor (unknown app, bad path) becomes a rejection.
    openModule: (moduleId, path, opts = {}) =>
      new Promise((resolve) => {
        const module = options.modules().find((m) => m.id === moduleId);
        if (!module?.bundle) throw new Error(`no app ${moduleId} to open`);
        const opened = windows.open(module, {
          route: path === undefined ? undefined : qualify(moduleId, path),
          newWindow: opts.newWindow,
        });
        if (opened === null)
          throw new DOMException(
            "the window limit is reached",
            "QuotaExceededError",
          );
        resolve();
      }),
  };
}
