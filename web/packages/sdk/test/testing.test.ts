import { describe, expect, it } from "vitest";
import type { ModuleBundle } from "@stube/sdk";
import { createTestContext } from "@stube/sdk/testing";

const bundle: ModuleBundle = {
  mount(el, ctx) {
    ctx.window.setTitle("Files");
    el.addEventListener("click", () => {
      ctx.navigate("/folder/42");
    });
    return { unmount: () => undefined };
  },
};

describe("createTestContext", () => {
  it("records_navigate_and_set_title", async () => {
    const ctx = createTestContext({
      module: { id: "files", version: "1.0.0" },
    });
    const el = new EventTarget() as HTMLElement;
    await bundle.mount(el, ctx);
    el.dispatchEvent(new Event("click"));

    expect(ctx.calls.window).toEqual([["setTitle", "Files"]]);
    expect(ctx.calls.navigate).toEqual([
      { path: "/folder/42", replace: false },
    ]);
    expect(ctx.route.path).toBe("/folder/42");
    expect(ctx.basePath).toBe("/app/files");
  });

  it("serves_api_fixtures_and_404_problems", async () => {
    const ctx = createTestContext({
      api: { "GET /api/files/v1/folders/42": { name: "Photos" } },
    });
    const ok = await ctx.api.fetch("/api/files/v1/folders/42");
    expect(await ok.json()).toEqual({ name: "Photos" });
    const missing = await ctx.api.fetch("/api/files/v1/folders/43", {
      method: "GET",
    });
    expect(missing.status).toBe(404);
    expect(missing.headers.get("content-type")).toBe(
      "application/problem+json",
    );
    expect(ctx.calls.api).toEqual([
      "GET /api/files/v1/folders/42",
      "GET /api/files/v1/folders/43",
    ]);
  });

  it("records_toast_dnd_and_close", async () => {
    const ctx = createTestContext();
    let closed = 0;
    ctx.window.onBeforeClose(() => {
      closed += 1;
      return false;
    });
    ctx.toast("Saved");
    ctx.dnd.offer([{ id: "stube:files:file:x", type: "files/file" }]);
    ctx.window.close();
    await Promise.resolve();

    expect(ctx.calls.toast).toEqual([{ message: "Saved", opts: undefined }]);
    expect(ctx.calls.dnd).toEqual([
      ["offer", [{ id: "stube:files:file:x", type: "files/file" }]],
    ]);
    expect(closed).toBe(1);
    expect(ctx.signal.aborted).toBe(false);
  });
});
