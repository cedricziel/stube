import { mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { cdp, userEvent } from "vitest/browser";
import ItemMenuHarness from "./ItemMenuHarness.svelte";

let root: ShadowRoot;
let drop: () => void;

/** In a shadow root, where the shell puts every module. */
function show(refuse = false) {
  const host = document.createElement("div");
  document.body.append(host);
  root = host.attachShadow({ mode: "open" });
  const app = mount(ItemMenuHarness, { target: root, props: { refuse } });
  drop = () => {
    void unmount(app);
    host.remove();
  };
}
beforeEach(() => {
  show();
});
afterEach(() => {
  drop();
});

function find(selector: string): HTMLElement {
  const found = root.querySelector<HTMLElement>(selector);
  if (!found) throw new Error(`no ${selector}`);
  return found;
}
const anna = () => find("[data-item=Anna] button");
const menu = () => root.querySelector<HTMLElement>("[role=menu]:popover-open");
const named = () => menu()?.getAttribute("aria-label");
const chosen = () => root.activeElement?.textContent.trim();
const rightClick = (selector: string) =>
  userEvent.click(find(selector), { button: "right" });
const askByKey = () => userEvent.keyboard("{Shift>}{F10}{/Shift}");

/** Whether the browser would show its own menu for a right click there. */
async function systemMenuAt(selector: string): Promise<boolean> {
  let kept = false;
  const see = (event: Event) => {
    kept = !event.defaultPrevented;
    event.preventDefault();
  };
  window.addEventListener("contextmenu", see);
  await rightClick(selector);
  window.removeEventListener("contextmenu", see);
  return kept;
}

interface Session {
  send: (method: string, params: object) => Promise<unknown>;
}
const session = () => cdp() as unknown as Session;
const finger = (type: string, points: { x: number; y: number }[]) =>
  session().send("Input.dispatchTouchEvent", { type, touchPoints: points });
/** The middle of an element as the browser's own input sees it, outside the test's frame. */
function middle(element: HTMLElement) {
  const frame = window.frameElement?.getBoundingClientRect();
  const box = element.getBoundingClientRect();
  const scale = frame ? frame.width / window.innerWidth : 1;
  return {
    x: (frame?.x ?? 0) + (box.x + box.width / 2) * scale,
    y: (frame?.y ?? 0) + (box.y + box.height / 2) * scale,
  };
}
const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

describe("The menu of an item", () => {
  it("opens_by_a_right_click_and_gives_focus_back_to_the_item", async () => {
    await rightClick("[data-item=Anna] span");

    expect(named()).toBe("Actions for Anna");
    expect(chosen()).toBe("Open");
    await userEvent.keyboard("{Escape}");
    expect(menu()).toBeNull();
    expect(root.activeElement).toBe(anna());
  });

  it("walks_its_actions_with_the_arrow_keys_inside_a_shadow_root", async () => {
    await rightClick("[data-item=Anna] span");

    await userEvent.keyboard("{ArrowDown}");
    expect(chosen()).toBe("Edit");
    await userEvent.keyboard("{ArrowDown}");
    expect(chosen()).toBe("Delete");
    await userEvent.keyboard("{Enter}");

    expect(find("output").textContent).toBe("delete");
    expect(root.activeElement).toBe(anna());
  });

  it("opens_by_key_for_the_item_that_has_the_focus", async () => {
    anna().focus();

    await askByKey();

    expect(named()).toBe("Actions for Anna");
  });

  it("opens_by_key_for_the_active_item_of_a_listbox", async () => {
    find("[role=listbox]").focus();

    await askByKey();

    expect(named()).toBe("Actions for Two");
    await userEvent.keyboard("{Escape}");
    expect(root.activeElement).toBe(find("[role=listbox]"));
  });

  it("leaves_links_text_fields_and_selected_text_to_the_system", async () => {
    expect(await systemMenuAt("[data-item=Anna] a")).toBe(true);
    expect(await systemMenuAt("[data-item=Anna] input")).toBe(true);
    find("[data-item=Anna] input").focus();
    await askByKey();
    expect(menu()).toBeNull();

    await userEvent.tripleClick(find("[data-item=Anna] span"));
    expect(await systemMenuAt("[data-item=Anna] span")).toBe(true);
    expect(menu()).toBeNull();
    expect(await systemMenuAt("[data-item=Ben] span")).toBe(false);
    expect(named()).toBe("Actions for Ben");
  });

  it("opens_on_a_checkbox_of_the_item", async () => {
    expect(await systemMenuAt("[data-item=Anna] [type=checkbox]")).toBe(false);
    expect(named()).toBe("Actions for Anna");
  });

  it("leaves_the_system_menu_where_there_is_nothing_to_offer", async () => {
    drop();
    show(true);

    expect(await systemMenuAt("[data-item=Anna] span")).toBe(true);
    expect(menu()).toBeNull();
  });

  it("opens_no_system_menu_over_its_own", async () => {
    await rightClick("[data-item=Anna] span");

    expect(await systemMenuAt("[role=menuitem]")).toBe(false);
  });
});

describe("The menu of an item by touch", () => {
  beforeEach(async () => {
    await session().send("Emulation.setTouchEmulationEnabled", {
      enabled: true,
      maxTouchPoints: 1,
    });
  });
  afterEach(async () => {
    await session().send("Emulation.setTouchEmulationEnabled", {
      enabled: false,
    });
  });

  it("opens_while_the_finger_rests_and_the_release_opens_nothing", async () => {
    await finger("touchStart", [middle(anna())]);
    await expect.poll(named, { timeout: 2000 }).toBe("Actions for Anna");

    await finger("touchEnd", []);
    await wait(100);

    expect(named()).toBe("Actions for Anna");
    expect(find("output").textContent).toBe("");
  });

  it("still_takes_a_tap_after_a_long_press", async () => {
    await finger("touchStart", [middle(anna())]);
    await expect.poll(named, { timeout: 2000 }).toBe("Actions for Anna");
    await finger("touchEnd", []);
    await userEvent.keyboard("{Escape}");
    await wait(500);

    anna().click();

    await expect.poll(() => find("output").textContent).toBe("opened Anna");
  });

  it("selects_no_text_while_the_finger_rests", async () => {
    const text = find("[data-item=Anna] span");
    const selectable = () => getComputedStyle(text).userSelect;

    await finger("touchStart", [middle(text)]);
    expect(selectable()).toBe("none");
    await expect.poll(named, { timeout: 2000 }).toBe("Actions for Anna");
    expect(document.getSelection()?.toString()).toBe("");
    await finger("touchEnd", []);

    await expect.poll(selectable).toBe("auto");
  });

  it("does_not_open_when_the_finger_moves", async () => {
    const at = middle(anna());
    await finger("touchStart", [at]);
    await finger("touchMove", [{ x: at.x, y: at.y + 40 }]);
    await wait(700);
    await finger("touchEnd", []);

    expect(menu()).toBeNull();
  });
});
