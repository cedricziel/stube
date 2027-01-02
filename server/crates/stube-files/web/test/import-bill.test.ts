import { fireEvent, waitFor } from "@testing-library/dom";
import { generateIdentity } from "age-encryption";
import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import ImportBill from "../src/ImportBill.svelte";
import {
  HOME,
  SPACES,
  filesContext,
  node,
  nodePath,
  problem,
} from "./fixtures.ts";
import { jpeg, picture } from "./letter-pictures.ts";

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

const field = (label: string): HTMLInputElement => {
  const found = [...document.body.querySelectorAll("label")].find((candidate) =>
    candidate.textContent.trim().startsWith(label),
  );
  const input =
    found?.querySelector("input, textarea") ??
    document.getElementById(found?.htmlFor ?? "");
  if (!input) throw new Error(`no ${label}`);
  return input as HTMLInputElement;
};
const click = (label: string): void => {
  const found = [...document.body.querySelectorAll("button")].find(
    (candidate) => candidate.textContent.trim() === label,
  );
  if (!found) throw new Error(`no ${label}`);
  fireEvent.click(found);
  flushSync();
};

it("a_scanned_bill_that_finds_no_room_says_which_storage_is_full", async () => {
  const base = filesContext({
    route: `/folder/${HOME}`,
    api: {
      ...SPACES,
      [`${nodePath(HOME)}?private_home_only=true`]: node(HOME, ""),
    },
  });
  const ctx = {
    ...base,
    api: {
      ...base.api,
      fetch: async (path: string, init?: RequestInit) => {
        if (init?.method === "POST" && path === "/api/files/v1/folders")
          return problem(
            507,
            "urn:stube:problem:insufficient-storage",
            "Insufficient storage",
            { scope: "instance" },
          );
        const answer = await base.api.fetch(path, init);
        if (!path.includes("private_home_only")) return answer;
        const headers = new Headers(answer.headers);
        headers.set("Stube-Private-Home", "true");
        return new Response(answer.body, { status: answer.status, headers });
      },
    },
  };
  const target = document.createElement("div");
  document.body.append(target);
  const shown = mount(ImportBill, {
    target,
    props: {
      ctx,
      signal: new AbortController().signal,
      identityFile: new File([await generateIdentity()], "key.txt"),
      finish: () => undefined,
    },
  });
  cleanup.push(() => unmount(shown));
  flushSync();

  const photo = field("Bill photo");
  Object.defineProperty(photo, "files", {
    value: [picture("bill.jpg", jpeg())],
  });
  fireEvent.change(photo);
  fireEvent.input(field("Recognized text"), {
    target: { value: "Water works\n12,50" },
  });
  flushSync();
  click("Review on this device");
  click("Confirm and save encrypted bill");

  await waitFor(() => {
    const said = document.body.querySelector("[role=alert]")?.textContent ?? "";
    expect(said).toContain(
      "The server is out of space. Ask whoever runs it to make room.",
    );
    expect(said).toContain("for an incomplete upload");
  });
});
