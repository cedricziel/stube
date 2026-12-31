import { screen, waitFor } from "@testing-library/svelte";
import axe from "axe-core";
import { afterEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import "../../../packages/tokens/dist/tokens.css";
import script from "../../../../server/crates/stube-identity/static/device-setup.js?raw";
import styles from "../../../../server/crates/stube-identity/static/pages.css?raw";
import template from "../../../../server/crates/stube-identity/templates/device_setup.html?raw";

const TOKEN = "a-token-that-nobody-else-sees";
const details = {
  server: "https://home.example",
  household: "Example family",
  username: "ada",
  device: "iPhone",
  apps: ["Calendar", "Contacts", "Tasks"],
};

/** Opens the server's page with `hash`, as identity renders it. */
function open(hash: string, answer: () => Response) {
  const fetch = vi.fn<typeof globalThis.fetch>(() => Promise.resolve(answer()));
  vi.stubGlobal("fetch", fetch);
  history.replaceState(null, "", location.pathname + location.search + hash);
  const content = template.split("{% block content %}")[1] ?? "";
  document.body.innerHTML = `<style>${styles}</style><main class="card">${content.replace("{% endblock %}", "")}</main>`;
  const run = document.createElement("script");
  run.textContent = script;
  document.body.append(run);
  return fetch;
}

const visible = (id: string) => !document.getElementById(id)?.hidden;

afterEach(() => {
  vi.unstubAllGlobals();
  document.body.replaceChildren();
});

describe("Device setup page", () => {
  it("the_token_leaves_the_address", async () => {
    const entries = history.length;
    const fetch = open(`#${TOKEN}`, () => Response.json(details));

    expect(location.href).not.toContain(TOKEN);
    expect(history.length).toBe(entries);
    await screen.findByText("Example family");

    const [url, init] = fetch.mock.calls[0] ?? [];
    expect(url).toBe("/device-setup/details");
    expect(String(init?.body as URLSearchParams)).toBe(`token=${TOKEN}`);
    expect(document.body.textContent).toContain("https://home.example");
    expect(document.body.textContent).not.toContain(TOKEN);
    const form = document.querySelector("form");
    expect(form?.getAttribute("action")).toBe("/device-setup");
    expect(new FormData(form ?? undefined).get("token")).toBe(TOKEN);
  });

  it("sends the form once", async () => {
    open(`#${TOKEN}`, () => Response.json(details));
    const sent = vi.fn((event: Event) => {
      const prevented = event.defaultPrevented;
      event.preventDefault();
      return prevented;
    });
    addEventListener("submit", sent);

    const button = await screen.findByRole("button", {
      name: "Download setup file",
    });
    await userEvent.click(button);
    await userEvent.click(button);

    removeEventListener("submit", sent);
    expect(sent.mock.results.map((r) => r.value as boolean)).toEqual([
      false,
      true,
    ]);
    expect(screen.getByText(/The file is on its way/)).toBeTruthy();
  });

  it("says where the link went after a reload", () => {
    const fetch = open("", () => Response.json(details));

    expect(visible("setup-missing")).toBe(true);
    expect(visible("setup-dead")).toBe(false);
    expect(screen.getByText(/Open the link again from Stube/)).toBeTruthy();
    expect(fetch).not.toHaveBeenCalled();
  });

  it("warns whose data a foreign link takes", async () => {
    open(`#${TOKEN}`, () => Response.json(details));
    await screen.findByText("Example family");

    expect(document.body.textContent).toContain(
      "With someone else’s link, what you add to Calendar, Contacts and Tasks on this device goes to them.",
    );
    expect(document.body.textContent).toContain("remove those accounts first");
    expect(document.body.textContent).toContain(
      "Adds Calendar, Contacts and Tasks of Example family",
    );
  });

  it("lets a person try again when no file arrived", async () => {
    let answer = () => Response.json(details);
    open(`#${TOKEN}`, () => answer());
    const sent = vi.fn((event: Event) => {
      const prevented = event.defaultPrevented;
      event.preventDefault();
      return prevented;
    });
    addEventListener("submit", sent);
    const download = { name: "Download setup file" };
    const again = { name: "No file arrived" };
    await userEvent.click(await screen.findByRole("button", download));

    await userEvent.click(screen.getByRole("button", again));
    await waitFor(() => {
      expect(screen.queryByRole("button", again)).toBeNull();
    });
    await userEvent.click(await screen.findByRole("button", download));

    expect(sent.mock.results.map((r) => r.value as boolean)).toEqual([
      false,
      false,
    ]);

    answer = () => Response.json({ message: "" }, { status: 404 });
    await userEvent.click(screen.getByRole("button", again));
    await waitFor(() => {
      expect(visible("setup-used")).toBe(true);
    });
    expect(visible("setup-dead")).toBe(false);
    removeEventListener("submit", sent);
  });

  it("says when a link does not work", async () => {
    open("#dead", () => Response.json({ message: "" }, { status: 404 }));
    await waitFor(() => {
      expect(visible("setup-dead")).toBe(true);
    });
    expect(visible("setup-ready")).toBe(false);
  });

  it("keeps the link for another try after a failure", async () => {
    let up = false;
    open(`#${TOKEN}`, () =>
      up
        ? Response.json(details)
        : Response.json({ message: "Try later." }, { status: 503 }),
    );
    await screen.findByText("Try later.");

    up = true;
    await userEvent.click(screen.getByRole("button", { name: "Try again" }));

    await screen.findByText("Example family");
  });

  it.each([
    ["iPhone", "", 5, "On an iPhone or iPad", "Download setup file"],
    ["MacIntel", "", 5, "On an iPhone or iPad", "Download setup file"],
    ["MacIntel", "", 0, "On a Mac", "Download setup file"],
    ["Linux armv8l", "Android 16", 5, "On Android", "Continue with DAVx5"],
  ])("shows the steps of a %s %s with %i touches", async (...device) => {
    const [platform, agent, touches, own, action] = device;
    vi.spyOn(navigator, "userAgent", "get").mockReturnValue(agent);
    vi.spyOn(navigator, "platform", "get").mockReturnValue(platform);
    vi.spyOn(navigator, "maxTouchPoints", "get").mockReturnValue(touches);
    open(`#${TOKEN}`, () => Response.json(details));

    await screen.findByText("Example family");
    expect(
      screen
        .getAllByRole("heading", { name: /^On / })
        .map((h) => h.textContent),
    ).toEqual([own]);
    expect(
      Array.from(
        document.querySelectorAll<HTMLElement>("form button"),
        (b) => !b.hidden && b.textContent,
      ).filter(Boolean),
    ).toEqual([action]);
    vi.restoreAllMocks();
  });

  it("names the app that shows the lists, only with Tasks", async () => {
    const step = () => document.getElementById("setup-own");
    open(`#${TOKEN}`, () => Response.json({ ...details, own: ["Tasks"] }));
    await screen.findByText("Example family");
    expect(step()?.hidden).toBe(false);
    expect(step()?.textContent).toBe(
      "For Tasks, also install Tasks.org. DAVx5 syncs your lists, and Tasks.org shows them.",
    );
    document.body.replaceChildren();
    open(`#${TOKEN}`, () =>
      Response.json({ ...details, apps: ["Calendar"], own: [] }),
    );
    await screen.findByText("Example family");
    expect(step()?.hidden).toBe(true);
  });

  it("asks for the Android link with its own button", async () => {
    open(`#${TOKEN}`, () => Response.json(details));
    await screen.findByText("Example family");
    const button = screen.getByRole("button", { name: "Continue with DAVx5" });
    const sent = new Promise<FormData>((resolve) => {
      addEventListener(
        "submit",
        (event) => {
          event.preventDefault();
          resolve(
            new FormData(event.target as HTMLFormElement, event.submitter),
          );
        },
        { once: true },
      );
    });

    await userEvent.click(button);

    expect([...(await sent)]).toEqual([
      ["token", TOKEN],
      ["to", "davx5"],
    ]);
  });

  it.each(["light", "dark"])("is readable on a phone in %s", async (theme) => {
    await page.viewport(390, 844);
    document.documentElement.dataset["theme"] = theme;
    open(`#${TOKEN}`, () => Response.json(details));
    await screen.findByText("Example family");

    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(390);
    const found = await axe.run(document.querySelector("main") ?? document);
    expect(found.violations).toEqual([]);
  });
});
