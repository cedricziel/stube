import { afterEach, describe, expect, it } from "vitest";
import { adminTexts, loadAdminTexts } from "../src/texts/admin/index.ts";
import { loadTexts, texts } from "../src/texts/index.ts";

afterEach(async () => {
  await loadTexts("en");
  await loadAdminTexts("en");
});

/** What a button shows, without the dots of one that opens a dialog. */
const shown = (words: string) => words.replace(/\s*…$/u, "").toLowerCase();

describe.each(["en", "de", "de-x-formal"])("Buttons in %s", (locale) => {
  it("are_named_with_the_words_they_show", async () => {
    await loadTexts(locale);
    await loadAdminTexts(locale);
    const a = adminTexts();
    const s = texts();
    const pairs: [string, string][] = [
      [a.members.signOut, a.members.signOutOne("Ada")],
      [a.members.remove, a.members.removeOne("Ada")],
      [a.invitations.revoke, a.invitations.revokeOne("Ada", "1.1.")],
      [a.joinRules.remove, a.joinRules.removeOne("Ada")],
      [a.recoveryLinks.make, a.recoveryLinks.makeOne("Ada")],
      [a.recoveryLinks.revoke, a.recoveryLinks.revokeOne("Ada")],
      [a.apps.deleteData, a.apps.deleteDataOf("Ada")],
      [a.storage.change, a.storage.changeOf("Ada")],
      [a.providers.edit, a.providers.editOne("Ada")],
      [a.modules.review, a.modules.reviewOne("Ada")],
      [a.modules.discard, a.modules.discardOne("Ada")],
      [a.modules.startAgainMenu, a.modules.startAgainOne("Ada")],
      [a.modules.goBackMenu, a.modules.goBackTo("Ada")],
      [a.modules.stop, a.modules.stopOne("Ada")],
      [a.serverFolders.use, a.serverFolders.useFolder("Ada")],
      [a.serverFolders.choose, a.serverFolders.chooseFor("Ada")],
      [s.sessions.signOut, s.sessions.signOutOf("Ada")],
      [s.passkeys.remove, s.passkeys.removeOne("Ada")],
      [s.access.revoke, s.access.revokeOne("Ada")],
      [s.phone.copy, s.phone.copyOne("Ada")],
      [s.households.switch, s.households.switchTo("Ada")],
      [s.households.leave, s.households.leaveOne("Ada")],
    ];
    const missing = pairs.filter(
      ([button, name]) => !name.toLowerCase().includes(shown(button)),
    );
    expect(missing).toEqual([]);
    for (const [, name] of pairs) expect(name.toLowerCase()).toContain("ada");
  });
});
