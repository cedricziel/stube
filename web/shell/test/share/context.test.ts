// @vitest-environment jsdom
import type { ModuleContext } from "@stube/sdk";
import {
  assertHostConformance,
  checkHostConformance,
} from "@stube/sdk/testing";
import { expect, it, vi } from "vitest";
import { Progress } from "../../src/context/progress.ts";
import { Toasts } from "../../src/context/toasts.ts";
import { createLinkContext } from "../../src/share/context.ts";
import { type Grant, LinkSession } from "../../src/share/redeem.ts";

const folder = "stube:files:folder:0190aa00-0000-7000-8000-000000000001";
const file = "stube:files:file:0190aa00-0000-7000-8000-000000000002";
const token = `x.${btoa(JSON.stringify({ scope: "files:read" }))}.y`;
const grant: Grant = {
  access_token: token,
  expires_in: 600,
  object: folder,
  role: "viewer",
};

function host() {
  const send = vi.fn<typeof fetch>(() => Promise.resolve(new Response()));
  const entries: unknown[] = [null];
  const history = {
    get state() {
      return entries.at(-1);
    },
    pushState: (state: unknown) => void entries.push(state),
    replaceState: (state: unknown) =>
      void (entries[entries.length - 1] = state),
  };
  const link = new LinkSession(grant, () => Promise.resolve(grant), vi.fn());
  const refused = vi.spyOn(link, "refused");
  const events = new EventTarget();
  const setMissing = vi.fn<(missing: boolean) => void>();
  const setTitle = vi.fn<(title: string, shared: boolean) => void>();
  const ctx: ModuleContext = createLinkContext(
    {
      link,
      fetch: send,
      origin: "https://home.example",
      history,
      events,
      theme: {
        scheme: "light",
        contrast: "normal",
        reducedMotion: false,
        onChange: () => () => undefined,
      },
      toasts: new Toasts(),
      progress: new Progress(),
      setTitle,
      setMissing,
      close: vi.fn(),
      locale: "en-GB",
      timeZone: "Europe/Berlin",
    },
    { id: "files", version: "0.1.0" },
    new AbortController().signal,
  );
  const back = () => {
    entries.pop();
    events.dispatchEvent(new Event("popstate"));
  };
  return { ctx, send, setTitle, setMissing, back, entries, refused };
}

it("is a whole host that knows nobody", () => {
  const { ctx } = host();
  expect(checkHostConformance(ctx)).toEqual([]);
  assertHostConformance(ctx);
  expect(ctx.session).toMatchObject({
    kind: "link",
    accountId: null,
    householdId: "",
    role: "viewer",
    scopes: ["files:read"],
  });
  expect(ctx.intent).toEqual({
    kind: "open",
    objects: [{ id: folder, type: "files/folder" }],
  });
  expect(ctx.route.path).toBe("/");
});

it("api_fetch_sends_bearer_link_token", async () => {
  const { ctx, send } = host();
  await ctx.api.fetch("/api/files/v1/nodes/1");
  const [path, init] = send.mock.calls[0] ?? [];
  expect(path).toBe("/api/files/v1/nodes/1");
  expect(new Headers(init?.headers).get("authorization")).toBe(
    `Bearer ${token}`,
  );
  expect(new Headers(init?.headers).get("x-stube-csrf")).toBeNull();
  expect(init?.credentials).toBe("omit");
  for (const elsewhere of ["https://other.example/x", "//other.example/x"])
    await expect(ctx.api.fetch(elsewhere)).rejects.toThrow(TypeError);
});

it("tells_the_page_whether_the_shared_object_is_still_there", async () => {
  const { ctx, send, setMissing } = host();
  const uuid = folder.split(":").at(-1) ?? "";
  for (const [path, status] of [
    [`/api/files/v1/nodes/${uuid}`, 404],
    [`/api/files/v1/nodes/${uuid}?fields=name`, 200],
    [`/api/files/v1/nodes/${uuid}`, 503],
    [`/api/files/v1/nodes/${uuid}/thumbnail`, 404],
    ["/api/files/v1/nodes/0190aa00-0000-7000-8000-000000000009", 404],
  ] as const) {
    send.mockResolvedValueOnce(new Response(null, { status }));
    await ctx.api.fetch(path);
  }
  expect(setMissing.mock.calls).toEqual([[true], [false], [false]]);
});

it("token_never_in_storage_cookie_or_url", async () => {
  const { ctx, entries } = host();
  await ctx.api.fetch("/api/files/v1/nodes/1");
  ctx.navigate(`/folder/${folder}`);
  const kept = JSON.stringify([
    entries,
    Object.entries(localStorage),
    Object.entries(sessionStorage),
    document.cookie,
    location.href,
    ctx.api.mediaUrl("/api/files/v1/nodes/1"),
  ]);
  expect(kept).not.toContain(token);
});

it("moves between views without changing the address, and Back returns", () => {
  const { ctx, back } = host();
  const seen: string[] = [];
  ctx.onRouteChange((route) => seen.push(route.path));
  ctx.navigate(`/folder/${folder}`);
  ctx.navigate(`/file/${file}?from=${folder}`);
  expect(ctx.route.query.get("from")).toBe(folder);
  back();
  expect(ctx.route.path).toBe(`/folder/${folder}`);
  expect(seen).toEqual([
    `/folder/${folder}`,
    `/file/${file}`,
    `/folder/${folder}`,
  ]);
});

it("open_of_same_module_sets_intent", async () => {
  const { ctx } = host();
  const changed = vi.fn();
  ctx.onRouteChange(changed);
  await ctx.objects.open(file);
  expect(ctx.intent).toEqual({
    kind: "open",
    objects: [{ id: file, type: "files/file" }],
  });
  expect(changed).toHaveBeenCalled();
});

it("open_of_other_module_rejects", async () => {
  const { ctx } = host();
  const photo = "stube:photos:asset:0190aa00-0000-7000-8000-000000000003";
  await expect(ctx.objects.open(photo)).rejects.toThrow();
  await expect(ctx.openModule("photos")).rejects.toThrow();
  await expect(ctx.openModule("files")).rejects.toThrow();
});

it("background_start_rejects", async () => {
  const { ctx } = host();
  await expect(ctx.background.start("player")).rejects.toThrow();
  expect(ctx.background.running("player")).toBe(false);
  expect(ctx.dnd.pointerDrag).toBe(false);
});

it("names the page after what was shared, not what is open inside it", async () => {
  const { ctx, setTitle } = host();
  ctx.window.setTitle("Summer party");
  expect(setTitle).toHaveBeenLastCalledWith("Summer party", true);
  ctx.navigate(`/folder/${folder}`);
  ctx.window.setTitle("Speeches");
  expect(setTitle).toHaveBeenLastCalledWith("Speeches", false);
  ctx.navigate("/");
  await ctx.objects.open(file);
  ctx.window.setTitle("toast.mp3");
  expect(setTitle).toHaveBeenLastCalledWith("toast.mp3", false);
});

it("renews the link when a request is refused", async () => {
  const { ctx, send, refused } = host();
  send.mockResolvedValueOnce(new Response(null, { status: 401 }));
  const answer = await ctx.api.fetch("/api/files/v1/nodes/1");
  expect(answer.status).toBe(401);
  expect(refused).toHaveBeenCalledTimes(1);
});
