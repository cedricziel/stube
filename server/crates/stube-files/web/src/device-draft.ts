import { armor, Decrypter, Encrypter } from "age-encryption";
import type { ModuleContext } from "@stube/sdk";
import { blake3Hex } from "./blake3.ts";

export interface Snapshot {
  text: string;
  copy: string;
}

export interface Note {
  name: string;
  text: string;
  /** The file and version the text is based on; copies locked earlier have none. */
  base?: { file: string; etag: string };
}

function validate({ name, text, base }: Note) {
  if (
    typeof name !== "string" ||
    !/^[^/\\]+\.(md|markdown)$/iu.test(name) ||
    typeof text !== "string" ||
    new Blob([text]).size > 1024 * 1024 ||
    (base !== undefined &&
      (typeof base.file !== "string" || typeof base.etag !== "string"))
  )
    throw new Error("Invalid note");
}

export async function deviceDraft(
  ctx: ModuleContext,
  parent: string,
  signal: AbortSignal,
) {
  function scope() {
    signal.throwIfAborted();
    ctx.signal.throwIfAborted();
    const { kind, accountId, householdId } = ctx.session;
    if (kind !== "user" || !accountId || !householdId || !parent)
      throw new Error("No member");
    return JSON.stringify([accountId, householdId, parent]);
  }
  const owner = scope();
  const key = "stube.files.note." + (await blake3Hex(new Blob([owner])));
  let saved = localStorage.getItem(key);

  function check(expected: string | null) {
    if (scope() !== owner || localStorage.getItem(key) !== expected)
      throw new Error("Draft changed");
  }

  return {
    current: () => localStorage.getItem(key) === saved,
    get saved() {
      return saved;
    },
    async save(note: Note, phrase: string, replace = false) {
      const previous = saved;
      if ((previous !== null) !== replace || !phrase.trim())
        throw new Error("Cannot save");
      check(previous);
      validate(note);
      const writer = new Encrypter();
      writer.setPassphrase(phrase);
      const copy = armor.encode(
        await writer.encrypt(JSON.stringify({ owner, ...note })),
      );
      await navigator.locks.request(key, () => {
        check(previous);
        localStorage.setItem(key, copy);
        saved = copy;
        window.dispatchEvent(new Event("stube-draft"));
      });
    },
    async unlock(phrase: string): Promise<Note> {
      const copy = saved;
      if (!copy) throw new Error("Missing draft");
      check(copy);
      const reader = new Decrypter();
      reader.addPassphrase(phrase);
      const data = JSON.parse(
        await reader.decrypt(armor.decode(copy), "text"),
      ) as Note & { owner: string };
      check(copy);
      if (data.owner !== owner) throw new Error("Wrong folder");
      validate(data);
      const { name, text, base } = data;
      return { name, text, ...(base && { base }) };
    },
    async remove() {
      const copy = saved;
      if (copy === null) throw new Error("Missing draft");
      await navigator.locks.request(key, () => {
        check(copy);
        localStorage.removeItem(key);
        saved = null;
        window.dispatchEvent(new Event("stube-draft"));
      });
    },
  };
}
