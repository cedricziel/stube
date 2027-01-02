/**
 * Host conformance (design D3, "Every host implements the whole context"): the web shell, the
 * share page and the mobile webview each hand modules a `ModuleContext`. A host may answer only
 * `dnd.draggable` and `dnd.dropTarget` as unsupported, with `dnd.pointerDrag` false. Every other
 * member has to be there, of the right kind, and `contractVersion` has to be a version string.
 *
 * {@link checkHostConformance} sees the shape of the context and runs the probes that are safe
 * in any host. It cannot tell a real implementation from a no-op that has the right shape.
 * {@link checkHostBehavior} can, for `dnd.offer`: it calls the member, so it only runs against a
 * controlled host fixture that stands in for the real surface and records what reached it.
 * Everything else a host does is still proved by that host's own tests.
 */
import type { ModuleContext, ObjectRef } from "./contract.ts";

type Kind = "function" | "string" | "boolean" | "object";

/**
 * `Kind`, `Kind | null` for members that are `null` when there is nothing to show, or
 * `Kind | undefined` for members a host may leave out (`objects.save`, `objects.saveText`).
 */
type Expect = Kind | `${Kind}?` | `${Kind}~`;

/** Every member of `T`, so a member added to the contract fails type checking until listed. */
type Members<T> = { readonly [K in keyof T]-?: Expect };

const CONTEXT: Members<ModuleContext> = {
  contractVersion: "string",
  module: "object",
  basePath: "string",
  session: "object",
  api: "object",
  theme: "object",
  events: "object",
  objects: "object",
  dnd: "object",
  background: "object",
  progress: "function",
  toast: "function",
  openModule: "function",
  signal: "object",
  window: "object",
  route: "object",
  onRouteChange: "function",
  navigate: "function",
  intent: "object?",
};

const NESTED = {
  api: {
    fetch: "function",
    mediaUrl: "function",
    streamUrl: "function~",
  } satisfies Members<ModuleContext["api"]>,
  theme: {
    scheme: "string",
    contrast: "string",
    reducedMotion: "boolean",
    onChange: "function",
  } satisfies Members<ModuleContext["theme"]>,
  events: {
    subscribe: "function",
  } satisfies Members<ModuleContext["events"]>,
  objects: {
    open: "function",
    resolve: "function",
    save: "function~",
    folderArchives: "boolean~",
    saveText: "function~",
  } satisfies Members<ModuleContext["objects"]>,
  dnd: {
    pointerDrag: "boolean",
    draggable: "function",
    dropTarget: "function",
    offer: "function",
  } satisfies Members<ModuleContext["dnd"]>,
  background: {
    start: "function",
    stop: "function",
    running: "function",
  } satisfies Members<ModuleContext["background"]>,
  window: {
    id: "string",
    presentation: "string",
    focused: "boolean",
    state: "string",
    setTitle: "function",
    setBadge: "function",
    setPlaying: "function~",
    focus: "function",
    close: "function",
    onStateChange: "function",
    onBeforeClose: "function",
  } satisfies Members<ModuleContext["window"]>,
} as const;

const VERSION = /^\d+\.\d+\.\d+$/;

const describe = (value: unknown): string =>
  value === null ? "null" : typeof value;

const kindOf = (expected: Expect): string => expected.replace(/[?~]$/, "");

function matches(value: unknown, expected: Expect): boolean {
  if (value === null) return expected.endsWith("?");
  if (value === undefined && expected.endsWith("~")) return true;
  return typeof value === kindOf(expected);
}

const unsupported = (path: string, value: unknown, expected: Expect): string =>
  `${path} is ${describe(value)}, expected ${kindOf(expected)}: the host answers it as unsupported`;

/**
 * Names every way `ctx` fails the host contract; empty when it conforms. Each entry starts with
 * the member path, such as `dnd.offer is undefined, expected function: …`.
 */
export function checkHostConformance(ctx: ModuleContext): string[] {
  const failures: string[] = [];
  const record = ctx as unknown as Record<string, unknown>;

  for (const [name, expected] of Object.entries(CONTEXT))
    if (!matches(record[name], expected))
      failures.push(unsupported(name, record[name], expected));
  if (
    typeof ctx.contractVersion === "string" &&
    !VERSION.test(ctx.contractVersion)
  )
    failures.push(
      `contractVersion "${ctx.contractVersion}" is not a major.minor.patch version`,
    );

  for (const [group, members] of Object.entries(NESTED)) {
    const target = record[group];
    // A missing group is already reported above.
    if (target === null || typeof target !== "object") continue;
    for (const [name, expected] of Object.entries(members)) {
      const path = `${group}.${name}`;
      const value = (target as Record<string, unknown>)[name];
      // Unsupported means a no-op handle, so these two are still functions; only
      // `pointerDrag` tells modules to hide drag affordances.
      if (!matches(value, expected))
        failures.push(unsupported(path, value, expected));
    }
  }

  return [...failures, ...probe(ctx, failures)];
}

/** Calls the members that have no effect on a host, and reports those that throw. */
function probe(ctx: ModuleContext, shapeFailures: readonly string[]): string[] {
  const failures: string[] = [];
  const run = (
    path: string,
    call: () => unknown,
    valid: (r: unknown) => boolean,
  ): void => {
    const [group = path] = path.split(".");
    // A member the shape check already reported would only fail again.
    if (
      shapeFailures.some(
        (f) => f.startsWith(`${path} `) || f.startsWith(`${group} `),
      )
    )
      return;
    try {
      const result = call();
      if (!valid(result)) failures.push(`${path} returned ${describe(result)}`);
      else if (typeof result === "function") (result as () => void)();
    } catch (error) {
      failures.push(
        `${path} threw ${error instanceof Error ? error.message : String(error)}: the host answers it as unsupported`,
      );
    }
  };
  run(
    "events.subscribe",
    () => ctx.events.subscribe([], () => undefined),
    (r) => typeof r === "function",
  );
  run(
    "background.running",
    () => ctx.background.running("conformance"),
    (r) => typeof r === "boolean",
  );
  run(
    "progress",
    () => {
      ctx.progress("conformance", null);
    },
    () => true,
  );
  run(
    "api.mediaUrl",
    () => ctx.api.mediaUrl("/conformance"),
    (r) => typeof r === "string",
  );
  return failures;
}

/** Throws one error listing every failure of {@link checkHostConformance}. */
export function assertHostConformance(ctx: ModuleContext): void {
  const failures = checkHostConformance(ctx);
  if (failures.length)
    throw new Error(
      `host does not conform to the module contract:\n- ${failures.join("\n- ")}`,
    );
}

/**
 * What a controlled host fixture saw. It replaces the host's real "Send to…" dialog, so probing
 * opens nothing and changes no user state; never hand it a context wired to a real host.
 */
export interface HostProbes {
  /** The items of every `dnd.offer` call that reached the fixture's surface, in call order. */
  offered(): readonly (readonly ObjectRef[])[];
  /** A host with one window (the share page) makes `dnd.offer` a no-op by design (D3). */
  readonly singleWindow?: boolean;
}

const PROBE_ITEM: ObjectRef = {
  id: "stube:conformance:probe:00000000-0000-7000-8000-000000000000",
  type: "conformance/probe",
  title: "Host conformance probe",
};

/**
 * Names every way `ctx` fails to do what the contract promises, beyond its shape: `dnd.offer`
 * throws, or has no effect on the fixture's surface (a no-op stub). Empty when it behaves.
 */
export function checkHostBehavior(
  ctx: ModuleContext,
  probes: HostProbes,
): string[] {
  const offer = (ctx.dnd as Partial<ModuleContext["dnd"]> | undefined)?.offer;
  if (typeof offer !== "function")
    return [`dnd.offer is ${describe(offer)}, expected function`];

  const before = probes.offered().length;
  try {
    offer.call(ctx.dnd, [PROBE_ITEM]);
  } catch (error) {
    return [
      `dnd.offer threw ${error instanceof Error ? error.message : String(error)}: the host answers it as unsupported`,
    ];
  }
  if (probes.singleWindow) return [];

  const batches = probes.offered().slice(before);
  if (batches.length === 0)
    return [
      "dnd.offer had no observable effect: the host answers it with a no-op",
    ];
  if (!batches.some((b) => b.length === 1 && b[0]?.id === PROBE_ITEM.id))
    return ["dnd.offer reached the host without the items it was given"];
  return [];
}

/** Throws one error listing every failure of {@link checkHostBehavior}. */
export function assertHostBehavior(
  ctx: ModuleContext,
  probes: HostProbes,
): void {
  const failures = checkHostBehavior(ctx, probes);
  if (failures.length)
    throw new Error(
      `host does not behave as the module contract promises:\n- ${failures.join("\n- ")}`,
    );
}
