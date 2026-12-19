import type { ModuleContext, ObjectRef } from "@stube/sdk";
import {
  assertHostBehavior,
  assertHostConformance,
  checkHostBehavior,
  checkHostConformance,
  createTestContext,
  type HostProbes,
} from "@stube/sdk/testing";
import { describe, expect, it } from "vitest";
import { manifestFixture, shellFixture } from "./fixtures.ts";

function shellContext(): ModuleContext {
  const { shell } = shellFixture(() => Promise.resolve(new Response()));
  const [files] = manifestFixture.modules;
  if (!files) throw new Error("fixture has no module");
  return shell.context(
    shell.windows.open(files) ?? "",
    new AbortController().signal,
  );
}

/** The shell's context with members replaced; `undefined` removes one. */
function replacing(
  ctx: ModuleContext,
  members: Record<string, unknown>,
): ModuleContext {
  return { ...ctx, ...members };
}

describe("host conformance", () => {
  // The suite checks shape, the version string and effect-free probes. The shell's events,
  // `dnd.offer` and background surfaces are still no-op stubs that pass it; groups 22, 24 and 25
  // prove their behaviour with their own tests (progress has `progress.test.ts`).
  it("shell_context_passes", () => {
    const ctx = shellContext();

    expect(checkHostConformance(ctx)).toEqual([]);
    expect(() => {
      assertHostConformance(ctx);
    }).not.toThrow();
  });

  it("a_host_may_leave_out_save_but_not_break_it", () => {
    const ctx = shellContext();

    expect("save" in ctx.objects).toBe(false);
    expect(checkHostConformance(ctx)).toEqual([]);
    expect(
      checkHostConformance(
        replacing(ctx, { objects: { ...ctx.objects, save: () => undefined } }),
      ),
    ).toEqual([]);
    expect(
      checkHostConformance(
        replacing(ctx, { objects: { ...ctx.objects, save: "later" } }),
      ),
    ).toEqual([expect.stringContaining("objects.save is string")]);
  });

  it("unsupported_offer_fails", () => {
    const ctx = shellContext();
    const failures = checkHostConformance(
      replacing(ctx, { dnd: { ...ctx.dnd, offer: undefined } }),
    );

    expect(failures).toEqual([expect.stringContaining("dnd.offer")]);
  });

  it("unsupported_members_other_than_dnd_pointer_drag_fail", () => {
    const ctx = shellContext();
    const failures = checkHostConformance(
      replacing(ctx, {
        events: undefined,
        background: { ...ctx.background, start: undefined },
        progress: undefined,
      }),
    );

    expect(failures.map((f) => f.split(" ")[0]).sort()).toEqual([
      "background.start",
      "events",
      "progress",
    ]);
  });

  it("test_context_passes", () => {
    expect(checkHostConformance(createTestContext())).toEqual([]);
  });

  it("pointer_drag_may_be_unsupported", () => {
    const ctx = shellContext();
    expect(ctx.dnd.pointerDrag).toBe(false);
    expect(checkHostConformance(ctx)).toEqual([]);
  });

  it("numeric_contract_version_fails", () => {
    const ctx = shellContext();
    const failures = checkHostConformance(
      replacing(ctx, { contractVersion: 1 }),
    );

    expect(failures).toEqual([expect.stringContaining("contractVersion")]);
    expect(() => {
      assertHostConformance(replacing(ctx, { contractVersion: 1.1 }));
    }).toThrow(/contractVersion/);
  });

  it("members_throwing_on_a_safe_probe_fail", () => {
    const ctx = shellContext();
    const failures = checkHostConformance(
      replacing(ctx, {
        events: {
          subscribe: () => {
            throw new Error("not supported");
          },
        },
      }),
    );

    expect(failures).toEqual([expect.stringContaining("events.subscribe")]);
  });
});

const PROBE_ID = "stube:conformance:probe:00000000-0000-7000-8000-000000000000";

/** A controlled host: `dnd.offer` goes to a recording surface instead of a dialog. */
function offerFixture(
  offer: (surface: ObjectRef[][]) => ModuleContext["dnd"]["offer"],
): { ctx: ModuleContext; probes: HostProbes } {
  const surface: ObjectRef[][] = [];
  const base = createTestContext();
  return {
    ctx: replacing(base, { dnd: { ...base.dnd, offer: offer(surface) } }),
    probes: { offered: () => surface },
  };
}

describe("host behavior", () => {
  it("offer_reaching_the_surface_passes", () => {
    const { ctx, probes } = offerFixture((surface) => (items) => {
      surface.push([...items]);
    });

    expect(checkHostBehavior(ctx, probes)).toEqual([]);
    expect(() => {
      assertHostBehavior(ctx, probes);
    }).not.toThrow();
  });

  it("thrown_unsupported_offer_fails", () => {
    const { ctx, probes } = offerFixture(() => () => {
      throw new Error("not supported");
    });

    expect(checkHostBehavior(ctx, probes)).toEqual([
      expect.stringContaining("dnd.offer threw not supported"),
    ]);
    expect(() => {
      assertHostBehavior(ctx, probes);
    }).toThrow(/dnd\.offer threw/);
  });

  it("noop_offer_fails", () => {
    const { ctx, probes } = offerFixture(() => () => undefined);

    // The shape check cannot see this one.
    expect(checkHostConformance(ctx)).toEqual([]);
    expect(checkHostBehavior(ctx, probes)).toEqual([
      expect.stringContaining("no observable effect"),
    ]);
  });

  it("offer_that_drops_the_items_fails", () => {
    const { ctx, probes } = offerFixture((surface) => () => {
      surface.push([]);
    });

    expect(checkHostBehavior(ctx, probes)).toEqual([
      expect.stringContaining("without the items"),
    ]);
  });

  it("effect_from_before_the_probe_does_not_count", () => {
    const stale = [{ id: PROBE_ID, type: "conformance/probe" }];
    const { ctx } = offerFixture(() => () => undefined);

    expect(checkHostBehavior(ctx, { offered: () => [stale] })).toEqual([
      expect.stringContaining("no observable effect"),
    ]);
  });

  it("single_window_host_may_make_offer_a_noop", () => {
    const { ctx, probes } = offerFixture(() => () => undefined);

    expect(checkHostBehavior(ctx, { ...probes, singleWindow: true })).toEqual(
      [],
    );
  });

  it("single_window_host_still_fails_a_throwing_offer", () => {
    const { ctx, probes } = offerFixture(() => () => {
      throw new Error("boom");
    });

    expect(checkHostBehavior(ctx, { ...probes, singleWindow: true })).toEqual([
      expect.stringContaining("dnd.offer threw boom"),
    ]);
  });

  it("missing_offer_fails_without_a_call", () => {
    const base = createTestContext();
    const ctx = replacing(base, { dnd: { ...base.dnd, offer: undefined } });

    expect(checkHostBehavior(ctx, { offered: () => [] })).toEqual([
      expect.stringContaining("dnd.offer is undefined"),
    ]);
  });

  it("shape_check_never_calls_offer", () => {
    let calls = 0;
    const { ctx } = offerFixture(() => () => {
      calls += 1;
    });

    expect(checkHostConformance(ctx)).toEqual([]);
    expect(calls).toBe(0);
  });

  it("test_context_offer_reaches_its_recorder", () => {
    const ctx = createTestContext();
    const offered = (): readonly (readonly ObjectRef[])[] =>
      ctx.calls.dnd.flatMap(([name, items]) =>
        name === "offer" ? [items as readonly ObjectRef[]] : [],
      );

    expect(checkHostBehavior(ctx, { offered })).toEqual([]);
  });

  // The shell's `dnd.offer` is a no-op stub until group 24 lands Send to…. Wire its dialog to a
  // `HostProbes` and replace this with `assertHostBehavior(shellContext(), probes)` (task 39.5).
  it.todo("shell_offer_reaches_send_to");
});
