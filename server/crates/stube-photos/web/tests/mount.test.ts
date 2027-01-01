import { afterEach, describe, expect, it } from "vitest";
import { createTestContext } from "@stube/sdk/testing";
import { tick } from "svelte";
import { mount } from "../src/index.ts";

const mounted: (() => void)[] = [];

afterEach(() => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
});

function open(path = "/") {
  const element = document.createElement("div");
  document.body.append(element);
  const context = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route: path,
  });
  const handle = mount(element, context);
  mounted.push(() => void handle.unmount());
  return { element, context, handle };
}

describe("Photos web scaffold", () => {
  it("mounts_and_unmounts_cleanly", async () => {
    const app = open();

    expect(app.element.querySelector('[aria-label="Photos"]')).not.toBeNull();

    await app.handle.unmount();

    expect(app.element.childElementCount).toBe(0);
  });

  it("sets_title_through_ctx_window", () => {
    const app = open();

    expect(app.context.calls.window).toContainEqual(["setTitle", "Photos"]);
  });

  it("two_windows_independent", async () => {
    const first = open("/album/first");
    const second = open("/album/second");
    const firstRoot = first.element.querySelector<HTMLElement>("[data-route]");
    const secondRoot =
      second.element.querySelector<HTMLElement>("[data-route]");

    expect(firstRoot?.dataset["route"]).toBe("/album/first");
    expect(secondRoot?.dataset["route"]).toBe("/album/second");

    await tick();
    first.context.navigate("/album/changed");
    await tick();

    expect(firstRoot?.dataset["route"]).toBe("/album/changed");
    expect(secondRoot?.dataset["route"]).toBe("/album/second");
    expect(first.context.calls.window).toContainEqual(["setTitle", "Photos"]);
    expect(second.context.calls.window).toContainEqual(["setTitle", "Photos"]);
  });
});
