/**
 * Host conformance (design D3, "Every host implements the whole context"): the web shell, the
 * share page and the mobile webview each hand modules a `ModuleContext`. A host may answer only
 * `dnd.draggable` and `dnd.dropTarget` as unsupported, with `dnd.pointerDrag` false. Every other
 * member has to be there, of the right kind, and `contractVersion` has to be a version string.
 *
 * The check sees the shape of the context and runs the probes that are safe in any host. It
 * cannot tell a real implementation from a no-op that has the right shape, so each host's own
 * tests still prove what its members do.
 */
import type { ModuleContext } from "./contract.ts";

type Kind = "function" | "string" | "boolean" | "object";

/** `Kind`, or `Kind | null` for members that are `null` when there is nothing to show. */
type Expect = Kind | `${Kind}?`;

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
    focus: "function",
    close: "function",
    onStateChange: "function",
    onBeforeClose: "function",
  } satisfies Members<ModuleContext["window"]>,
} as const;

const VERSION = /^\d+\.\d+\.\d+$/;

const describe = (value: unknown): string =>
  value === null ? "null" : typeof value;

function matches(value: unknown, expected: Expect): boolean {
  if (value === null) return expected.endsWith("?");
  return typeof value === expected.replace("?", "");
}

const unsupported = (path: string, value: unknown, expected: Expect): string =>
  `${path} is ${describe(value)}, expected ${expected.replace("?", "")}: the host answers it as unsupported`;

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
