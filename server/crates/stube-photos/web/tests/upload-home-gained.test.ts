/**
 * A person who gets a home space after the page loaded. Its own file: the page's home space lives
 * as long as the page.
 */
import { fireEvent, waitFor } from "@testing-library/svelte";
import type { ModuleContext } from "@stube/sdk";
import { createTestContext } from "@stube/sdk/testing";
import { tick } from "svelte";
import { describe, expect, it } from "vitest";
import { mount } from "../src/index.ts";
import { uploads } from "../src/uploads.ts";
import { fakeServer } from "./upload-server.ts";

describe("Upload with a home space gained later", () => {
  it("uploads_without_a_reload", async () => {
    const server = fakeServer();
    const rest = server.answer.on.bind(server.answer);
    let home = false;
    server.answer.on = (call) =>
      !home && call.route === "GET /api/files/v1/spaces"
        ? Response.json({ items: [] })
        : rest(call);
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
    await waitFor(() => {
      expect(server.routes("GET /api/files/v1/spaces")).toHaveLength(1);
    });
    await tick();
    home = true;
    window.dispatchEvent(new Event("focus"));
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
    expect(server.routes("POST /api/files/v1/files")).toHaveLength(1);
    void handle.unmount();
  });
});
