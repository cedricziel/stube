import { render, screen } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import { userEvent } from "vitest/browser";
import { loadUiTexts } from "../../src/index.ts";
import { axeViolations } from "../axe.ts";
import ListHarness from "./ListHarness.svelte";

const selected = (): string => screen.getByTestId("selected").textContent;
const active = (): string | null | undefined => {
  const list = screen.getByRole("listbox");
  const id = list.getAttribute("aria-activedescendant");
  return id ? document.getElementById(id)?.textContent.trim() : undefined;
};

describe("ListView", () => {
  it("starts keyboard focus on the item its owner names, and moves on from it", async () => {
    render(ListHarness, { initialActiveKey: "File 40" });
    await userEvent.keyboard("{Tab}");
    expect(active()).toBe("File 40");
    await userEvent.keyboard("{ArrowDown}");
    expect(active()).toBe("File 41");
  });

  it("scrolls_once_to_the_item_its_owner_reveals_when_it_is_loaded", async () => {
    const { rerender } = render(ListHarness, {
      count: 50,
      revealKey: "File 80",
    });
    const list = screen.getByRole("listbox");
    expect(list.scrollTop).toBe(0);

    await rerender({ count: 100 });
    await vi.waitFor(() => {
      expect(list.scrollTop).toBe(80 * 40 - 200);
    });
    expect(active()).toBe("File 80");

    // The next page leaves the place to the person.
    list.scrollTop = 0;
    await rerender({ count: 150 });
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(list.scrollTop).toBe(0);
  });

  it("asks_for_the_menu_of_an_item_and_keeps_the_selection", async () => {
    const onmenu = vi.fn(() => true);
    render(ListHarness, { onmenu });
    await userEvent.click(screen.getByText("File 1", { exact: true }));

    await userEvent.click(screen.getByText("File 3", { exact: true }), {
      button: "right",
    });

    expect(onmenu).toHaveBeenCalledExactlyOnceWith("File 3", expect.anything());
    expect(selected()).toBe("File 1");
    expect(active()).toBe("File 3");
    await userEvent.keyboard("{Shift>}{F10}{/Shift}");
    expect(onmenu).toHaveBeenCalledTimes(2);
    expect(document.activeElement).toBe(screen.getByRole("listbox"));
  });

  it("shift_arrow_extends_selection_and_announces", async () => {
    render(ListHarness);
    const list = screen.getByRole("listbox", { name: "Files" });
    expect(list.getAttribute("aria-multiselectable")).toBe("true");
    await userEvent.keyboard("{Tab}");
    expect(document.activeElement).toBe(list);
    expect(active()).toBe("File 1");

    await userEvent.keyboard("{Shift>}{ArrowDown}{ArrowDown}{/Shift}");
    expect(selected()).toBe("File 1,File 2,File 3");
    expect(screen.getByRole("status").textContent).toBe("3 selected");
    const options = screen.getAllByRole("option", { selected: true });
    expect(options.map((o) => o.getAttribute("aria-posinset"))).toEqual([
      "1",
      "2",
      "3",
    ]);

    // A plain arrow collapses the selection; Mod+arrow moves without selecting.
    await userEvent.keyboard("{ArrowDown}");
    expect(selected()).toBe("File 4");
    await userEvent.keyboard("{Control>}{ArrowDown}{/Control}");
    expect(active()).toBe("File 5");
    expect(selected()).toBe("File 4");
    await userEvent.keyboard(" ");
    expect(selected()).toBe("File 4,File 5");
  });

  it("space_previews_a_selected_item_only_when_the_owner_takes_it", async () => {
    const asked: string[] = [];
    let take = true;
    render(ListHarness, {
      onpreview: (item: string) => {
        asked.push(item);
        return take;
      },
    });
    await userEvent.keyboard("{Tab}");

    // An item that is not selected keeps toggling, even when Ctrl+arrow moved focus onto it.
    await userEvent.keyboard(" ");
    expect(selected()).toBe("File 1");
    await userEvent.keyboard("{Control>}{ArrowDown}{/Control}");
    await userEvent.keyboard(" ");
    expect(selected()).toBe("File 1,File 2");
    expect(asked).toEqual([]);

    // Plain Space on the selected, focused item goes to the owner and leaves the selection alone.
    await userEvent.keyboard(" ");
    expect(asked).toEqual(["File 2"]);
    expect(selected()).toBe("File 1,File 2");

    // Ctrl+Space and Shift+Space are still selection shortcuts.
    await userEvent.keyboard("{Control>} {/Control}");
    expect(selected()).toBe("File 1");
    await userEvent.keyboard("{Control>} {/Control}");
    await userEvent.keyboard("{Shift>} {/Shift}");
    expect(selected()).toBe("File 1");
    expect(asked).toEqual(["File 2"]);

    // An owner that declines leaves Space to toggle the selection, as before.
    take = false;
    await userEvent.keyboard(" ");
    expect(selected()).toBe("File 1,File 2");
    await userEvent.keyboard(" ");
    expect(asked).toEqual(["File 2", "File 2"]);
    expect(selected()).toBe("File 1");
  });

  it("space_in_a_type_ahead_run_is_a_letter_not_a_preview", async () => {
    const asked: string[] = [];
    render(ListHarness, {
      names: ["Budget", "My file", "My notes"],
      onpreview: (item: string) => {
        asked.push(item);
        return true;
      },
    });
    await userEvent.keyboard("{Tab}");
    await userEvent.keyboard("my n");
    expect(active()).toBe("My notes");
    expect(asked).toEqual([]);
  });

  it("type_ahead_moves_focus", async () => {
    render(ListHarness, {
      names: ["Budget", "Clouds", "Crops", "Dogs"],
      selection: "single",
    });
    await userEvent.keyboard("{Tab}");
    await userEvent.keyboard("c");
    expect(active()).toBe("Clouds");
    expect(selected()).toBe("Clouds");
    await userEvent.keyboard("r");
    expect(active()).toBe("Crops");
  });

  it("renders_only_visible_rows", async () => {
    render(ListHarness, { count: 1000 });
    const list = screen.getByRole("listbox");
    expect(screen.getAllByRole("option").length).toBeLessThan(20);
    expect(
      screen
        .getByRole("option", { name: "File 1" })
        .getAttribute("aria-setsize"),
    ).toBe("1000");

    list.focus();
    await userEvent.keyboard("{End}");
    expect(active()).toBe("File 1000");
    await expect
      .poll(() => screen.queryByRole("option", { name: "File 1000" }))
      .not.toBeNull();
    expect(screen.queryByRole("option", { name: "File 1" })).toBeNull();
    expect(screen.getAllByRole("option").length).toBeLessThan(20);
  });

  it("pointer_selection_and_activation", async () => {
    const onactivate = vi.fn();
    render(ListHarness, { onactivate });
    await userEvent.click(screen.getByRole("option", { name: "File 2" }));
    expect(selected()).toBe("File 2");
    await userEvent.click(screen.getByRole("option", { name: "File 4" }), {
      modifiers: ["Shift"],
    });
    expect(selected()).toBe("File 2,File 3,File 4");
    await userEvent.click(screen.getByRole("option", { name: "File 3" }), {
      modifiers: ["ControlOrMeta"],
    });
    expect(selected()).toBe("File 2,File 4");
    await userEvent.keyboard("{Enter}");
    expect(onactivate).toHaveBeenCalledWith("File 3");
  });

  it("unhandled_keys_reach_onkey_with_the_active_item", async () => {
    const onkey =
      vi.fn<(event: KeyboardEvent, item: string | undefined) => void>();
    render(ListHarness, { count: 3, onkey });
    await userEvent.keyboard("{Tab}{ArrowDown}");
    // Keys the list handles itself never reach `onkey`.
    expect(onkey).not.toHaveBeenCalled();
    await userEvent.keyboard("{F2}{Alt>}{ArrowUp}{/Alt}");
    // Pressing Alt itself is a key event too.
    const keys = onkey.mock.calls
      .filter(([event]) => event.key !== "Alt")
      .map(([event, item]) => [event.key, item]);
    expect(keys).toEqual([
      ["F2", "File 2"],
      ["ArrowUp", "File 2"],
    ]);
  });

  it("rows_are_drag_sources", () => {
    const dragSource = vi.fn<(el: HTMLElement, item: string) => void>((el) => {
      el.draggable = true;
    });
    render(ListHarness, { count: 3, dragSource });
    expect(dragSource.mock.calls.map(([, item]) => item)).toEqual([
      "File 1",
      "File 2",
      "File 3",
    ]);
    expect(screen.getByRole("option", { name: "File 2" }).draggable).toBe(true);
  });

  it("follows_the_focused_item_when_items_change", async () => {
    const onactivate = vi.fn();
    const { rerender } = render(ListHarness, {
      names: ["B", "C"],
      onactivate,
    });
    screen.getByRole("listbox").focus();
    await userEvent.keyboard("{ArrowDown}");
    expect(active()).toBe("C");
    await rerender({ names: ["A", "B", "C"] });
    expect(active()).toBe("C");
    await userEvent.keyboard("{Enter}");
    expect(onactivate).toHaveBeenLastCalledWith("C");
    await rerender({ names: ["A"] });
    expect(active()).toBe("A");
  });

  it("keeps_the_active_row_rendered_and_resets_scroll", async () => {
    const { rerender } = render(ListHarness, { count: 1000 });
    const list = screen.getByRole("listbox");
    list.focus();
    list.scrollTop = 20000;
    list.dispatchEvent(new Event("scroll"));
    await expect
      .poll(() => screen.queryByRole("option", { name: "File 505" }))
      .not.toBeNull();
    expect(active()).toBe("File 1");

    await rerender({ names: [] });
    expect(screen.getByText("Nothing here")).toBeTruthy();
    await rerender({ names: ["One", "Two"] });
    expect(screen.getByRole("option", { name: "One" })).toBeTruthy();
  });

  it("opens_at_the_bound_scroll_position", async () => {
    render(ListHarness, { count: 1000, scrollTop: 4000 });
    const list = screen.getByRole("listbox");
    expect(list.scrollTop).toBe(4000);
    // Rows are 40 px, so row 101 is at the top.
    await expect
      .poll(() => screen.queryByRole("option", { name: "File 101" }))
      .not.toBeNull();
    expect(screen.queryByRole("option", { name: "File 50" })).toBeNull();
  });

  it("asks_for_more_near_the_end_and_not_before", async () => {
    const onmore = vi.fn();
    render(ListHarness, { count: 200, more: "idle", onmore });
    const list = screen.getByRole("listbox");
    await expect
      .poll(() => screen.queryByRole("option", { name: "File 1" }))
      .not.toBeNull();
    expect(onmore).not.toHaveBeenCalled();

    list.scrollTop = 6000;
    await expect.poll(() => onmore.mock.calls.length).toBe(0);
    list.scrollTop = 7400;
    await expect.poll(() => onmore.mock.calls.length).toBeGreaterThan(0);
  });

  it("a_page_that_failed_offers_to_try_again_and_keeps_the_place", async () => {
    const onmore = vi.fn();
    const { container, rerender } = render(ListHarness, {
      count: 200,
      more: "loading",
      onmore,
    });
    const list = screen.getByRole("listbox");
    list.focus();
    list.scrollTop = 7000;
    expect(
      screen.getAllByRole("status").map((el) => el.textContent.trim()),
    ).toContain("Loading more");

    await rerender({ more: "failed" });
    expect(document.activeElement).toBe(list);
    expect(list.scrollTop).toBe(7000);
    expect(await axeViolations(container)).toEqual([]);
    expect(onmore).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(onmore).toHaveBeenCalledOnce();
  });

  it("speaks_german_about_the_rest_of_the_list", async () => {
    render(ListHarness, { more: "failed", texts: await loadUiTexts("de") });
    expect(screen.getByRole("alert").textContent).toContain(
      "Der Rest der Liste konnte nicht geladen werden.",
    );
    expect(
      screen.getByRole("button", { name: "Noch einmal versuchen" }),
    ).toBeTruthy();
  });

  it("select_all_of_an_incomplete_list_is_left_to_its_owner", async () => {
    const onselectall = vi.fn();
    const { rerender } = render(ListHarness, { more: "loading", onselectall });
    screen.getByRole("listbox").focus();
    await userEvent.keyboard("{Control>}a{/Control}");
    expect(onselectall).toHaveBeenCalledOnce();
    expect(selected()).toBe("");

    await rerender({ more: undefined });
    await userEvent.keyboard("{Control>}a{/Control}");
    expect(selected().split(",")).toHaveLength(100);
  });

  it("the_owner_can_move_the_list_to_its_top", async () => {
    const { rerender } = render(ListHarness, { count: 1000, scrollTop: 4000 });
    const list = screen.getByRole("listbox");
    await rerender({ scrollTop: 0 });
    expect(list.scrollTop).toBe(0);
  });

  it("axe_clean", async () => {
    const { container } = render(ListHarness);
    screen.getByRole("listbox").focus();
    await userEvent.keyboard("{Shift>}{ArrowDown}{/Shift}");
    expect(await axeViolations(container)).toEqual([]);
  });
});
