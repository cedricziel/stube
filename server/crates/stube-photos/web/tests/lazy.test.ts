import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { createRawSnippet } from "svelte";
import { describe, expect, it, vi } from "vitest";
import Lazy from "../src/Lazy.svelte";

const children = createRawSnippet((part: () => unknown) => ({
  render: () => `<p>${String(part())}</p>`,
}));

describe("Lazy", () => {
  it("shows_a_spinner_until_the_part_has_come", async () => {
    let come: (value: string) => void = () => undefined;
    const load = () => new Promise<string>((resolve) => (come = resolve));
    render(Lazy, { load, children });

    expect(screen.getByRole("progressbar", { name: "Loading" })).toBeTruthy();
    come("Here");

    expect(await screen.findByText("Here")).toBeTruthy();
    expect(screen.queryByRole("progressbar")).toBeNull();
  });

  it("says_so_when_it_cannot_load_and_tries_again_the_next_time", async () => {
    const load = vi
      .fn<() => Promise<string>>()
      .mockRejectedValueOnce(new TypeError("gone"))
      .mockResolvedValue("Here");
    const onfailed = vi.fn();
    const onreload = vi.fn();
    const view = render(Lazy, { load, children, onfailed, onreload });

    expect((await screen.findByRole("alert")).textContent).toContain(
      "This part could not be loaded.",
    );
    expect(onfailed).toHaveBeenCalledOnce();
    await fireEvent.click(screen.getByRole("button", { name: "Reload" }));
    expect(onreload).toHaveBeenCalledOnce();

    await view.rerender({ wanted: false });
    expect(screen.getByRole("alert")).toBeTruthy();
    await view.rerender({ wanted: true });

    expect(await screen.findByText("Here")).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(load).toHaveBeenCalledTimes(2);
  });

  it("does_not_offer_a_reload_while_files_wait", async () => {
    const load = () => Promise.reject(new TypeError("gone"));
    render(Lazy, { load, children, reload: false });

    const said = (await screen.findByRole("alert")).textContent;
    expect(said).toContain("not uploaded yet");
    expect(screen.queryByRole("button", { name: "Reload" })).toBeNull();
  });

  it("fetches_nothing_until_it_is_wanted", async () => {
    const load = vi.fn<() => Promise<string>>().mockResolvedValue("Here");
    const view = render(Lazy, { load, children, wanted: false });
    expect(load).not.toHaveBeenCalled();

    await view.rerender({ wanted: true });

    await waitFor(() => {
      expect(load).toHaveBeenCalledOnce();
    });
  });
});
