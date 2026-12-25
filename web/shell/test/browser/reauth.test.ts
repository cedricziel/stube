import "@stube/tokens/tokens.css";
import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { userEvent } from "vitest/browser";
import ReauthDialog from "../../src/context/ReauthDialog.svelte";
import type { ReauthRequest } from "../../src/context/reauth.ts";

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

function show(request: Partial<ReauthRequest>) {
  const answer = vi.fn();
  const view = mount(ReauthDialog, {
    target: document.body,
    props: { request: { purpose: "step_up", answer, ...request } },
  });
  cleanup.push(() => unmount(view));
  flushSync();
  return answer;
}

const buttons = () =>
  [...document.querySelectorAll("dialog button")].map((b) =>
    b.textContent.trim(),
  );

describe("re-authentication dialog", () => {
  it("asks_before_it_opens_the_sign_in_window", async () => {
    const answer = show({});
    expect(buttons()).toEqual(["Cancel", "Continue"]);
    await userEvent.keyboard("{Escape}");
    expect(answer).toHaveBeenCalledWith(false);
  });

  it("waiting_for_the_sign_in_window_only_offers_to_cancel", async () => {
    const answer = show({ waiting: true });
    expect(document.querySelector("dialog")?.textContent).toContain(
      "Finish signing in",
    );
    expect(buttons()).toEqual(["Cancel"]);
    await userEvent.keyboard("{Enter}");
    expect(answer).toHaveBeenCalledWith(false);
    expect(answer).not.toHaveBeenCalledWith(true);
  });
});
