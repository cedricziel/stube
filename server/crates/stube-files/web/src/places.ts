/**
 * The sidebar's places besides spaces (files design D21): Shared with me, a space's Trash and,
 * for household admins, Mounts. Each loads into a flat list of entries.
 */
import {
  type ModuleContext,
  type ObjectRef,
  type SessionInfo,
  fillRoute,
  matchRoute,
} from "@stube/sdk";
import type { IconName } from "@stube/ui";
import {
  type Share,
  type TrashedNode,
  listSharedWithMe,
  trashPage,
} from "./api.ts";
import { type Formats, iconOf } from "./format.ts";
import type { More } from "./listing.ts";
import { Pages, type Rows } from "./pages.ts";

/** Only household admins see mounts (spec `external-mounts`). */
export const isAdmin = (session: SessionInfo): boolean =>
  ["owner", "admin"].includes(session.role);

/** A place a route names; Trash belongs to one space. */
export type PlaceTarget =
  | { readonly key: "shared" }
  | { readonly key: "paperwork" }
  | { readonly key: "mounts" }
  | { readonly key: "trash"; readonly space: string };
export type PlaceKey = PlaceTarget["key"];

const PLACES: Readonly<
  Record<PlaceKey, { route: string; label: string; icon: IconName }>
> = {
  shared: { route: "/shared", label: "Shared with me", icon: "share" },
  paperwork: { route: "/paperwork", label: "Paperwork", icon: "file-text" },
  trash: { route: "/trash/{space}", label: "Trash", icon: "trash" },
  mounts: { route: "/mounts", label: "Mounts", icon: "admin" },
};
const KEYS = Object.keys(PLACES) as PlaceKey[];

/** The place a module-relative path names, if any. */
export function placeOf(path: string): PlaceTarget | null {
  const match = matchRoute(
    KEYS.map((key) => PLACES[key].route),
    path,
  );
  const key = KEYS.find((k) => PLACES[k].route === match?.pattern);
  if (key === "trash") {
    const space = match?.params["space"];
    return space ? { key, space } : null;
  }
  return key ? { key } : null;
}

/** The sidebar entry for a place. */
export function placeLink(target: PlaceTarget): Place {
  const { route, label, icon } = PLACES[target.key];
  return {
    key: target.key,
    label,
    icon,
    path: target.key === "trash" ? fillRoute(route, { space: target.space }) : route,
  };
}

/** A sidebar entry: a space or one of the places. */
export interface Place {
  /** A space id or a `PlaceKey`. */
  readonly key: string;
  readonly label: string;
  readonly icon: IconName;
  /** The module-relative route it opens. */
  readonly path: string;
  /** The folder a drop on it lands in: a space's root. */
  readonly folder?: string;
}

export interface Entry {
  readonly id: string;
  readonly name: string;
  readonly icon: IconName;
  readonly detail: string;
  readonly meta: string;
  /** What opening it does; trashed entries open nothing. */
  readonly opens: ObjectRef | null;
  /** The parent before trashing, when the server names it (trash entries only). */
  readonly parent?: string | null | undefined;
  /** Visible original ancestor IDs, root-first, when the server sends them (trash entries only). */
  readonly originalAncestorIds?: readonly string[] | undefined;
  /** Whether the entry is a folder, when known (trash entries only). */
  readonly kind?: "file" | "folder" | undefined;
}

export interface PlaceView {
  readonly kind: "place";
  readonly key: PlaceKey;
  readonly title: string;
  readonly entries: readonly Entry[];
  /** Whether rows are left to read; undefined once `entries` has all of them. */
  readonly more?: More | undefined;
  /** Reads the next rows. */
  readonly onmore?: () => void;
  readonly empty: { readonly title: string; readonly description: string };
}

/** The object resolver takes at most this many ids per call. */
const RESOLVE_BATCH = 100;

/** Global ids resolved through the shell's object resolvers; unresolvable ids are missing. */
async function resolve(
  ctx: ModuleContext,
  ids: readonly string[],
): Promise<Map<string, ObjectRef>> {
  const unique = [...new Set(ids)];
  const batches = Array.from(
    { length: Math.ceil(unique.length / RESOLVE_BATCH) },
    (_, i) => unique.slice(i * RESOLVE_BATCH, (i + 1) * RESOLVE_BATCH),
  );
  const refs = await Promise.all(batches.map((batch) => ctx.objects.resolve(batch)));
  return new Map(refs.flat().map((ref) => [ref.id, ref]));
}

const ACCOUNT_PREFIX = "stube:core:account:";

type Listing = Pick<PlaceView, "entries" | "more" | "onmore" | "empty">;

async function shared(ctx: ModuleContext, signal: AbortSignal): Promise<Listing> {
  // One entry per object, with the strongest role; other modules' objects, such as albums, are
  // theirs to show.
  const byObject = new Map<string, Share>();
  for (const share of await listSharedWithMe(ctx.api, signal)) {
    const object = share.object.id;
    if (!object.startsWith("stube:files:")) continue;
    const seen = byObject.get(object);
    if (!seen || (share.role === "editor" && seen.role !== "editor"))
      byObject.set(object, share);
  }
  const shares = [...byObject.values()];
  const sharerOf = (share: Share): string | null =>
    !share.created_by
      ? null
      : share.created_by.startsWith("stube:")
        ? share.created_by
        : ACCOUNT_PREFIX + share.created_by;
  const [refs, sharers] = await Promise.all([
    resolve(
      ctx,
      shares.map((share) => share.object.id),
    ),
    // Names are a nicety; the list stands without them.
    resolve(
      ctx,
      shares.flatMap((share) => sharerOf(share) ?? []),
    ).catch((error: unknown) => {
      console.error(error);
      return new Map<string, ObjectRef>();
    }),
  ]);
  return {
    // A share the caller can no longer resolve, such as a trashed file, is left out.
    entries: shares.flatMap((share) => {
      const ref = refs.get(share.object.id);
      if (!ref) return [];
      const sharer = sharers.get(sharerOf(share) ?? "")?.title;
      return {
        id: share.id,
        name: ref.title ?? "Untitled",
        icon: ref.type === "files/folder" ? "folder" : "file",
        detail: sharer ? `Shared by ${sharer}` : "Shared with you",
        meta: share.role === "editor" ? "Can edit" : "Can view",
        opens: ref,
      };
    }),
    empty: {
      title: "Nothing is shared with you",
      description: "Files and folders others share with you appear here.",
    },
  };
}

async function trash(
  ctx: ModuleContext,
  space: string,
  formats: Formats,
  signal: AbortSignal,
  onChange: (listing: Listing) => void,
): Promise<Listing> {
  const pages = new Pages<TrashedNode>(
    (cursor) => trashPage(ctx.api, space, cursor, signal),
    signal,
    (rows) => {
      onChange(shown(rows));
    },
  );
  const shown = ({ items, more }: Rows<TrashedNode>): Listing => ({
    entries: items.map((node) => ({
      id: node.id,
      name: node.name,
      icon: iconOf(node),
      detail: node.original_path,
      meta: `Trashed ${formats.date(node.trashed_at)}`,
      opens: null,
      parent: node.parent,
      originalAncestorIds: Array.isArray(node.original_ancestor_ids)
        ? node.original_ancestor_ids
        : undefined,
      kind: node.kind,
    })),
    more,
    onmore: () => void pages.more(),
    empty: {
      title: "The trash is empty",
      description: "Deleted files stay here until the household's retention ends.",
    },
  });
  return shown(await pages.first());
}

/** A page of its own (`Mounts.svelte`, `PaperworkList.svelte`), which reads what it shows. */
const MANAGED: Listing = { entries: [], empty: { title: "", description: "" } };

/** Reads a place; `onChange` hears of it again when more rows were read. */
export async function loadPlace(
  ctx: ModuleContext,
  target: PlaceTarget,
  formats: Formats,
  signal: AbortSignal,
  onChange: (view: PlaceView) => void,
): Promise<PlaceView> {
  const view = (listing: Listing): PlaceView => ({
    kind: "place",
    key: target.key,
    title: PLACES[target.key].label,
    ...listing,
  });
  return view(
    target.key === "shared"
      ? await shared(ctx, signal)
      : target.key !== "trash"
        ? MANAGED
        : await trash(ctx, target.space, formats, signal, (listing) => {
            onChange(view(listing));
          }),
  );
}
