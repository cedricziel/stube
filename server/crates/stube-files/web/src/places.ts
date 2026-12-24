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
  type Mount,
  type Share,
  listMounts,
  listSharedWithMe,
  listTrash,
} from "./api.ts";
import { type Formats, iconOf } from "./format.ts";

/** Only household admins see mounts (spec `external-mounts`). */
export const isAdmin = (session: SessionInfo): boolean =>
  ["owner", "admin"].includes(session.role);

/** A place a route names; Trash belongs to one space. */
export type PlaceTarget =
  | { readonly key: "shared" }
  | { readonly key: "mounts" }
  | { readonly key: "trash"; readonly space: string };
export type PlaceKey = PlaceTarget["key"];

const PLACES: Readonly<
  Record<PlaceKey, { route: string; label: string; icon: IconName }>
> = {
  shared: { route: "/shared", label: "Shared with me", icon: "share" },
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
}

export interface PlaceView {
  readonly kind: "place";
  readonly key: PlaceKey;
  readonly title: string;
  readonly entries: readonly Entry[];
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

type Listing = Pick<PlaceView, "entries" | "empty">;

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
    share.created_by === null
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
): Promise<Listing> {
  const nodes = await listTrash(ctx.api, space, signal);
  return {
    entries: nodes.map((node) => ({
      id: node.id,
      name: node.name,
      icon: iconOf(node),
      detail: node.original_path,
      meta: `Trashed ${formats.date(node.trashed_at)}`,
      opens: null,
    })),
    empty: {
      title: "The trash is empty",
      description: "Deleted files stay here until the household's retention ends.",
    },
  };
}

const MOUNT_STATES: Record<Mount["state"], string> = {
  scanning: "Scanning",
  ready: "Ready",
  unavailable: "Unavailable",
  removal_held: "Removals held",
  detaching: "Detaching",
};

async function mounts(ctx: ModuleContext, signal: AbortSignal): Promise<Listing> {
  const all = await listMounts(ctx.api, signal);
  const refs = await resolve(
    ctx,
    all.map((m) => m.folder),
  );
  return {
    entries: all.map((m) => ({
      id: m.id,
      name: refs.get(m.folder)?.title ?? "Mount",
      icon: "folder",
      detail: MOUNT_STATES[m.state],
      meta: "",
      opens: { id: m.folder, type: "files/folder" },
    })),
    empty: {
      title: "No mounts attached",
      description: "Disks the instance admin offers this household appear here once attached.",
    },
  };
}

export async function loadPlace(
  ctx: ModuleContext,
  target: PlaceTarget,
  formats: Formats,
  signal: AbortSignal,
): Promise<PlaceView> {
  const listing =
    target.key === "shared"
      ? await shared(ctx, signal)
      : target.key === "mounts"
        ? await mounts(ctx, signal)
        : await trash(ctx, target.space, formats, signal);
  return { kind: "place", key: target.key, title: PLACES[target.key].label, ...listing };
}
