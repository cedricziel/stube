/**
 * A tab whose session was switched elsewhere before its first Photos window opened. Its own file:
 * the page's home space lives as long as the page.
 */
import { fireEvent, waitFor } from "@testing-library/svelte";
import type { ModuleContext } from "@stube/sdk";
import { createTestContext } from "@stube/sdk/testing";
import { describe, expect, it } from "vitest";
import { mount } from "../src/index.ts";
import { uploads } from "../src/uploads.ts";
import { fakeServer } from "./upload-server.ts";

describe("Upload in a stale tab", () => {
  it("a_window_opened_after_the_switch_takes_nothing", async () => {
    const server = fakeServer({
      household: "stube:core:household:00000000-0000-7000-8000-000000000009",
    });
    const base = createTestContext({
      module: { id: "photos", version: "0.1.0" },
      route: "/",
    });
    const context: ModuleContext = {
      ...base,
      api: {
        ...base.api,
        fetch: (path: string, init?: RequestInit) =>
          server.api.fetch(path, init),
      },
    };
    const element = document.createElement("div");
    document.body.append(element);
    const handle = mount(element, context);
    const input = await waitFor(() => {
      const at = element.querySelector<HTMLInputElement>("input[type=file]");
      if (!at) throw new Error("no file input");
      return at;
    });
    await fireEvent.change(input, {
      target: {
        files: [new File(["abc"], "a.jpg", { type: "image/jpeg" })],
      },
    });
    await uploads.idle();
    await waitFor(() => {
      expect(element.textContent).toContain("Reload this page");
    });
    expect(server.routes("POST /api/files/")).toEqual([]);
    expect(server.routes("POST /api/v1/uploads")).toEqual([]);
    void handle.unmount();
  });
});
