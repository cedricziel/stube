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

  it("records_saves_only_when_the_host_has_a_save_dialog", async () => {
    expect("save" in createTestContext().objects).toBe(false);

    const ctx = createTestContext({
      save: () => Promise.resolve({ saved: false }),
    });

    await expect(ctx.objects.save?.("stube:files:file:1")).resolves.toEqual({
      saved: false,
    });
    expect(ctx.calls.saves).toEqual(["stube:files:file:1"]);
  });

  it("records_saves_text_only_when_the_host_has_it", async () => {
    expect("saveText" in createTestContext().objects).toBe(false);

    const ctx = createTestContext({
      saveText: () => Promise.resolve({ saved: true }),
    });
    const request = {
      name: "Paperwork.csv",
      type: "text/csv" as const,
      text: () => Promise.resolve('"Name"\r\n'),
    };
    await expect(ctx.objects.saveText?.(request)).resolves.toEqual({
      saved: true,
    });
    expect(ctx.calls.saveTexts).toEqual([request]);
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

  it("builds_only_same_origin_media_urls", () => {
    const ctx = createTestContext();

    expect(ctx.api.mediaUrl("/api/files/v1/files/42/content")).toBe(
      "http://stube.test/api/files/v1/files/42/content",
    );
    expect(() => ctx.api.mediaUrl("https://evil.example/media")).toThrow(
      TypeError,
    );
    expect(() => ctx.api.mediaUrl("/\t/evil.example/media")).toThrow(TypeError);
  });

  it("starting_route_keeps_its_query", () => {
    const ctx = createTestContext({ route: "/folder/1?sort=name" });
    expect(ctx.route.path).toBe("/folder/1");
    expect(ctx.route.query.get("sort")).toBe("name");
  });

  it("fixture_keys_use_upper_case_methods", async () => {
    const ctx = createTestContext({ api: { "PATCH /api/x": { ok: true } } });
    const res = await ctx.api.fetch("/api/x", { method: "patch" });
    expect(res.status).toBe(200);
  });

  it("link_session_has_no_account", () => {
    const ctx = createTestContext({ session: { kind: "link" } });
    expect(ctx.session.accountId).toBeNull();
  });

  it("throwing_guard_keeps_window_open", async () => {
    const ctx = createTestContext();
    ctx.window.onBeforeClose(async () => {
      await Promise.resolve();
      throw new Error("unsaved");
    });
    ctx.window.close();
    ctx.window.close(); // ignored while the first close runs
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(ctx.calls.window.map(([name]) => name)).toEqual([
      "closeGuardFailed",
    ]);
    expect(ctx.signal.aborted).toBe(false);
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
