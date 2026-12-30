import "@stube/tokens/tokens.css";
import { render, screen } from "@testing-library/svelte";
import { expect, test, vi } from "vitest";
import { userEvent } from "vitest/browser";
import { RestoreDialog } from "../../src/index.ts";
import { axeViolations } from "../axe.ts";

const club = { id: "1", name: "Sailing club" };
const props = {
  title: "Deleted address books",
  description: "You can restore one for 30 days.",
  items: [club],
  about: ({ id }: typeof club) => `${id} contact`,
  none: "Nothing was deleted.",
  onrestore: vi.fn(),
  onclose: vi.fn(),
};

test("restores what the person chooses", async () => {
  const { container } = render(RestoreDialog, { props });
  screen.getByText("1 contact");
  expect(await axeViolations(container)).toEqual([]);
  await userEvent.click(
    screen.getByRole("button", { name: "Restore Sailing club" }),
  );
  expect(props.onrestore).toHaveBeenCalledWith(club);
  await userEvent.keyboard("{Escape}");
  expect(props.onclose).toHaveBeenCalledOnce();
});

test("says that it loads, that there is nothing, and what went wrong", async () => {
  const onretry = vi.fn();
  const { rerender } = render(RestoreDialog, {
    props: { ...props, onretry, items: undefined },
  });
  screen.getByRole("progressbar", { name: "Loading" });
  await rerender({ items: undefined, failed: "Could not load." });
  expect(screen.getByRole("alert").textContent).toBe("Could not load.");
  await userEvent.click(screen.getByRole("button", { name: "Try again" }));
  expect(onretry).toHaveBeenCalledOnce();
  await rerender({ items: [], failed: undefined });
  screen.getByText("Nothing was deleted.");
});

test("stays open while a request runs", async () => {
  const onclose = vi.fn();
  render(RestoreDialog, {
    props: { ...props, onclose, restoring: "1" },
  });
  await userEvent.keyboard("{Escape}");
  expect(onclose).not.toHaveBeenCalled();
  screen.getByRole("dialog");
});
