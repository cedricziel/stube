// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { linkSave } from "../../src/share/save.ts";

const id = "0190aa00-0000-7000-8000-000000000001";
const file = `stube:files:file:${id}`;
const folder = `stube:files:folder:${id}`;

const node = (available = true) =>
  Promise.resolve(Response.json({ available }));

/** Each form as the browser would send it, and the form itself afterwards. */
let sent: { action: string; method: string; type: string; fields: string }[];
let forms: HTMLFormElement[];

beforeEach(() => {
  sent = [];
  forms = [];
  vi.useFakeTimers();
  vi.spyOn(HTMLFormElement.prototype, "submit").mockImplementation(function (
    this: HTMLFormElement,
  ) {
    forms.push(this);
    sent.push({
      action: this.getAttribute("action") ?? "",
      method: this.method,
      type: this.enctype,
      fields: new URLSearchParams(
        [...new FormData(this)].map(([k, v]) => [
          k,
          typeof v === "string" ? v : "a file",
        ]),
      ).toString(),
    });
  });
});

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

function saver(answer: () => Promise<Response> = () => node()) {
  const ask = vi.fn<(path: string) => Promise<Response>>(answer);
  const token = vi.fn(() => Promise.resolve("guest-token"));
  return { save: linkSave({ fetch: ask }, token), ask, token };
}

it.each([
  [file, `/api/files/v1/files/${id}/link-download`],
  [folder, `/api/files/v1/folders/${id}/link-download`],
])("submits a form for %s and reads nothing of it", async (object, action) => {
  const { save, ask } = saver();
  await expect(save(object)).resolves.toEqual({ saved: true });
  expect(sent).toEqual([
    {
      action,
      method: "post",
      type: "application/x-www-form-urlencoded",
      fields: "access_token=guest-token",
    },
  ]);
  expect(ask.mock.calls.map(([path]) => path)).toEqual([
    `/api/files/v1/nodes/${id}`,
  ]);
  // The token stays nowhere in the page.
  expect(document.querySelector("form")).toBeNull();
  expect(forms[0]?.querySelector("input")?.value).toBe("");
});

it.each([
  [
    "a missing file",
    () =>
      Promise.resolve(
        new Response(
          JSON.stringify({ type: "urn:stube:problem:not-found", status: 404 }),
          {
            status: 404,
            headers: { "content-type": "application/problem+json" },
          },
        ),
      ),
  ],
  ["a file that is not available", () => node(false)],
])("tells the page about %s and submits nothing", async (_, answer) => {
  const { save } = saver(answer);
  await expect(save(file)).rejects.toMatchObject({
    name: "ProblemError",
    type: "urn:stube:problem:not-found",
  });
  expect(sent).toEqual([]);
});

it("starts one download for two presses in a row", async () => {
  const { save } = saver();
  const both = await Promise.all([save(file), save(file)]);
  expect(both).toEqual([{ saved: true }, { saved: false }]);
  await expect(save(file)).resolves.toEqual({ saved: false });
  expect(sent).toHaveLength(1);
  vi.advanceTimersByTime(5000);
  await expect(save(file)).resolves.toEqual({ saved: true });
  expect(sent).toHaveLength(2);
});

it("can be pressed again after a failure", async () => {
  let fail = true;
  const { save } = saver(() =>
    fail ? Promise.reject(new TypeError("offline")) : node(),
  );
  await expect(save(file)).rejects.toThrow("offline");
  fail = false;
  await expect(save(file)).resolves.toEqual({ saved: true });
});

it("saves only files and folders", async () => {
  const { save, ask } = saver();
  await expect(save("stube:photos:asset:" + id)).rejects.toThrow();
  expect(ask).not.toHaveBeenCalled();
});
