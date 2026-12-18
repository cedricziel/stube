import type { ModuleContext } from "@stube/sdk";
import {
  assertHostConformance,
  checkHostConformance,
  createTestContext,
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
  // `dnd.offer`, background surfaces and progress are still no-op stubs that pass it; groups 22,
  // 24 and 25 prove their behaviour with their own tests.
  it("shell_context_passes", () => {
    const ctx = shellContext();

    expect(checkHostConformance(ctx)).toEqual([]);
    expect(() => {
      assertHostConformance(ctx);
    }).not.toThrow();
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
