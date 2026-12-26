import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { userEvent } from "vitest/browser";
import BackupNotice from "../../src/notice/BackupNotice.svelte";

const views: ReturnType<typeof mount>[] = [];
afterEach(async () => {
  for (const view of views.splice(0)) await unmount(view);
  document.body.replaceChildren();
  localStorage.clear();
});

function show(alert: string | null) {
  const onopen = vi.fn();
  const fetch = vi.fn(() =>
    Promise.resolve(Response.json({ alert, backup: null })),
  );
  views.push(
    mount(BackupNotice, {
      target: document.body,
      props: { api: { fetch }, account: "a", onopen },
    }),
  );
  flushSync();
  return { onopen, fetch };
}

const button = (name: string): HTMLButtonElement => {
  const found = [...document.querySelectorAll("button")].find(
    (b) => (b.ariaLabel ?? b.textContent.trim()) === name,
  );
  if (!found) throw new Error(`no button ${name}`);
  return found;
};
const said = () => document.querySelector('[role="status"]')?.textContent;

describe("backup notice", () => {
  it("opens_the_backups_and_closes", async () => {
    const { onopen } = show("full");
    await vi.waitFor(() => {
      expect(said()).toContain("The backup destination is full.");
    });
    await userEvent.click(button("Open Backups"));
    expect(onopen).toHaveBeenCalledOnce();
    await userEvent.click(button("Close backup notice"));
    expect(said()?.trim()).toBe("");
  });

  it("rechecking_clears_a_revoked_notice", async () => {
    const { fetch } = show("full");
    await vi.waitFor(() => {
      expect(said()).toContain("destination is full");
    });
    fetch.mockResolvedValueOnce(new Response(null, { status: 403 }));
    window.dispatchEvent(new Event("stube:backup-recheck"));
    flushSync();
    expect(said()?.trim()).toBe("");
    await vi.waitFor(() => {
      expect(fetch).toHaveBeenCalledTimes(2);
    });
  });

  it("shows_nothing_without_an_alert", async () => {
    const { fetch } = show(null);
    await vi.waitFor(() => {
      expect(fetch).toHaveBeenCalledOnce();
    });
    expect(said()?.trim()).toBe("");
  });
});
