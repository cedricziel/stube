import { expect, it } from "vitest";
import { filesContext, folderId } from "../../test/fixtures.ts";
import { deviceDraft } from "../../src/device-draft.ts";

it("isolates_draft across sessions, households, folders and stale windows", async () => {
  const ctx = filesContext();
  const scope = (accountId: string, householdId: string, folder = 1) =>
    deviceDraft(
      {
        ...ctx,
        session: { ...ctx.session, kind: "user", accountId, householdId },
      },
      folderId(folder),
      ctx.signal,
    );
  const a = await scope("alice", "home");
  const stale = await scope("alice", "home");
  const note = { name: "Trip.md", text: "# Detour" };
  const phrase = "a separate synthetic test phrase";
  try {
    await a.save(note, phrase);
    expect((await scope("bob", "home")).saved).toBeNull();
    expect((await scope("alice", "work")).saved).toBeNull();
    expect((await scope("alice", "home", 2)).saved).toBeNull();
    await expect(a.unlock("wrong")).rejects.toThrow();
    await expect(stale.save(note, phrase)).rejects.toThrow();
    const second = await scope("alice", "home");
    await a.remove();
    await a.save(note, phrase);
    await expect(second.remove()).rejects.toThrow();
    expect(await a.unlock(phrase)).toEqual(note);
    await a.remove();
    expect((await scope("alice", "home")).saved).toBeNull();
  } finally {
    if (a.saved) await a.remove();
  }
}, 60000);

it("drops a pending save on sign-out", async () => {
  const ctx = filesContext();
  const session = new AbortController();
  const draft = await deviceDraft(
    { ...ctx, signal: session.signal },
    folderId(9),
    ctx.signal,
  );
  const saving = draft.save(
    { name: "trip.md", text: "private" },
    "synthetic unique passphrase",
  );
  session.abort();
  await expect(saving).rejects.toThrow();
  expect((await deviceDraft(ctx, folderId(9), ctx.signal)).saved).toBeNull();
}, 30000);
