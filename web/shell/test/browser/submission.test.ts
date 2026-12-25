import { mount, unmount } from "svelte";
import { expect, it, vi } from "vitest";
import GuestPage from "../../src/GuestPage.svelte";

it("switching requests discards the previous file and credential", async () => {
  const calls: string[] = [];
  const send = async (path: string, init: RequestInit) => {
    calls.push(path);
    if (path.endsWith("/redeem")) {
      const { token, password } = (await new Response(init.body).json()) as {
        token: string;
        password?: string;
      };
      if (token === "second" && !password)
        return new Response(null, { status: 401 });
      return Response.json({
        access_token: token,
        submission_url:
          "/api/files/v1/submissions/0190aa00-0000-7000-8000-00000000000" +
          (token === "first" ? "1" : "2"),
      });
    }
    expect(new Headers(init.headers).get("authorization")).toBe(
      "Bearer second",
    );
    return new Response(null, { status: 204 });
  };
  vi.stubGlobal("fetch", send);
  const target = document.createElement("div");
  document.body.append(target);
  const view = mount(GuestPage, { target, props: { initial: "first" } });
  function choose() {
    const input = target.querySelector<HTMLInputElement>("input[type=file]");
    if (!input) throw new Error("Missing file input");
    const data = new DataTransfer();
    data.items.add(new File(["private"], "a.pdf"));
    input.files = data.files;
    input.dispatchEvent(new Event("change", { bubbles: true }));
  }
  try {
    await vi.waitFor(() => {
      expect(target.querySelector("input[type=file]")).toBeTruthy();
    });
    choose();
    location.hash = "second";
    await vi.waitFor(() => {
      expect(target.querySelector("input[type=password]")).toBeTruthy();
    });
    expect(location.hash).toBe("");
    const password = target.querySelector<HTMLInputElement>(
      "input[type=password]",
    );
    if (!password) throw new Error("Missing password input");
    password.value = "test";
    password.dispatchEvent(new Event("input", { bubbles: true }));
    target.querySelector("form")?.requestSubmit();
    await vi.waitFor(() => {
      expect(target.querySelector("input[type=file]")).toBeTruthy();
    });
    expect(target.querySelector("button")?.disabled).toBe(true);
    choose();
    await vi.waitFor(() => {
      expect(target.querySelector("button")?.disabled).toBe(false);
    });
    target.querySelector("button")?.click();
    await vi.waitFor(() => {
      expect(target.textContent).toContain("File received.");
    });
    expect(calls).toEqual([
      ...Array<string>(3).fill("/api/v1/share-links/redeem"),
      "/api/files/v1/submissions/0190aa00-0000-7000-8000-000000000002?name=a.pdf",
    ]);
  } finally {
    vi.unstubAllGlobals();
    await unmount(view);
    target.remove();
  }
});
