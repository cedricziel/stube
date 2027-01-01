import { cleanup, fireEvent, waitFor, within } from "@testing-library/svelte";
import { tick } from "svelte";
import { page, userEvent } from "vitest/browser";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import type { BoundFunctions, queries } from "@testing-library/dom";
import type { Calendar } from "../src/api.ts";
import { loadTexts, texts } from "../src/texts/index.ts";
import { club, Fake, id, newEvent, occurrence, own, place } from "./fake.ts";

const SECRET = "https://secret.example/private-feed.ics?token=very-secret";
const NEW = "/api/calendar/v1/subscriptions";

type Subscription = NonNullable<Calendar["subscription"]>;
const sub = (more: Partial<Subscription> = {}): Subscription => ({
  state: "current",
  refreshed_at: new Date(2027, 2, 16, 14, 7).toISOString(),
  ...more,
});
const school = (more: Partial<Calendar> = {}) =>
  place(club, "added", "School", "pink", {
    can_change: false,
    subscription: sub({ server: "school.example" }),
    ...more,
  });

const items = (fake: Fake, list: Calendar[]) =>
  Response.json({
    items: list.map((one) => ({
      ...(one.kind === "added" ? { owner: fake.accountId } : {}),
      ...one,
      hidden: false,
    })),
  });

const nativeTimeout = window.setTimeout.bind(window);
async function settle(ms = 0) {
  await vi.advanceTimersByTimeAsync(ms);
  for (let round = 0; round < 6; round++) {
    for (let n = 0; n < 20; n++) {
      await Promise.resolve();
      await tick();
    }
    await new Promise<void>((resolve) => {
      nativeTimeout(resolve, 0);
    });
    await vi.advanceTimersByTimeAsync(0);
    await tick();
  }
}

function household() {
  const fake = new Fake();
  fake.calendars = [
    place(own, "private", "Private", "teal"),
    place(
      "stube:calendar:calendar:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b13",
      "shared",
      "Household",
      "blue",
    ),
  ];
  return fake;
}

async function choose(view: ReturnType<Fake["open"]>) {
  await fireEvent.click(await view.findByRole("button", { name: "Calendars" }));
  await fireEvent.click(
    await view.findByRole("button", { name: "Subscribe to a calendar" }),
  );
  return view.findByRole("form", { name: "Subscribe to a calendar" });
}

async function open(fake: Fake, locale = "en-GB") {
  const view = fake.open(locale, "/subscribe");
  const form = within(
    await view.findByRole("form", { name: "Subscribe to a calendar" }),
  );
  return { view, form };
}

async function fill(
  form: BoundFunctions<typeof queries>,
  values: { address?: string; name?: string; colour?: string } = {},
) {
  const address = values.address ?? SECRET;
  const name = values.name ?? "School";
  await fireEvent.input(form.getByLabelText("Address"), {
    target: { value: address },
  });
  await fireEvent.input(form.getByLabelText("Name"), {
    target: { value: name },
  });
  await fireEvent.click(
    form.getByRole("radio", { name: values.colour ?? "Pink" }),
  );
  return { address, name, colour: values.colour ?? "Pink" };
}

const submit = (view: ReturnType<Fake["open"]>) =>
  fireEvent.click(view.getByRole("button", { name: "Subscribe" }));

beforeEach(async () => {
  await page.viewport(360, 740);
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-17T10:00:00") });
});
afterEach(async () => {
  cleanup();
  await loadTexts("en");
  vi.useRealTimers();
  await page.viewport(360, 740);
});

test("subscribes and shows the first events", async () => {
  const fake = household();
  let created = false;
  let polls = 0;
  fake.event = (path, init) => {
    if (path !== NEW || init?.method !== "POST") return undefined;
    created = true;
    return Response.json(
      place(club, "added", "School", "pink", {
        can_change: false,
        subscription: { state: "waiting", refreshed_at: null },
      }),
      { status: 201 },
    );
  };
  fake.calendarList = () => {
    if (!created) return undefined;
    polls++;
    if (polls === 1)
      return items(fake, [
        place(own, "private", "Private", "teal"),
        place(
          "stube:calendar:calendar:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b13",
          "shared",
          "Household",
          "blue",
        ),
        place(club, "added", "School", "pink", {
          can_change: false,
          subscription: { state: "waiting", refreshed_at: null },
        }),
      ]);
    fake.days = [
      occurrence("School trip", "2027-03-17T11:00:00", "2027-03-17T12:00:00", {
        id: "stube:calendar:event:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b20",
        calendar: club,
      }),
    ];
    return items(fake, [place(own, "private", "Private", "teal"), school()]);
  };
  const view = fake.open();
  const form = within(await choose(view));
  const sent = await fill(form);
  vi.useFakeTimers({
    toFake: ["Date", "setTimeout", "clearTimeout"],
    now: new Date("2027-03-17T10:00:00"),
  });
  await submit(view);
  await settle();
  expect(
    view.getAllByRole("alert").map((alert) => alert.textContent),
  ).toContain("Stube is reading “School”.");
  await settle(2_000);
  expect(fake.ctx.route.path).toBe("/");
  expect(view.getByRole("button", { name: /School trip/ })).toBeTruthy();
  const notices = view.getAllByRole("alert");
  expect(notices.map((alert) => alert.textContent)).toContain(
    "“School” was updated.",
  );
  const alert = notices.find(
    (one) => one.textContent === "“School” was updated.",
  );
  expect(alert?.checkVisibility()).toBe(true);
  expect(polls).toBeGreaterThanOrEqual(2);
  expect(fake.sent).toHaveLength(1);
  expect(fake.sent[0]?.path).toBe(NEW);
  expect(fake.sent[0]?.init.method).toBe("POST");
  expect(JSON.parse(fake.sent[0]?.init.body as string)).toEqual({
    address: sent.address,
    name: sent.name,
    colour: "pink",
  });
  expect(
    new Headers(fake.sent[0]?.init.headers).get("Idempotency-Key"),
  ).toBeTruthy();
  expect(view.container.textContent).not.toContain(sent.address);
  for (const storage of [localStorage, sessionStorage])
    for (let n = 0; n < storage.length; n++) {
      const key = storage.key(n) ?? "";
      expect(key).not.toContain("secret.example");
      expect(storage.getItem(key)).not.toContain("secret.example");
    }
  vi.useFakeTimers({
    toFake: ["Date"],
    now: new Date("2027-03-17T10:00:00"),
  });
  expect(await axeViolations(view.container)).toEqual([]);
});

test("says at the address what is wrong", async () => {
  const fake = household();
  fake.event = (path, init) =>
    path === NEW && init?.method === "POST"
      ? Response.json(
          {
            type: "urn:stube:problem:validation",
            title: "Check the entry",
            status: 400,
            errors: [{ pointer: "/address", detail: `Refused ${SECRET}` }],
          },
          {
            status: 400,
            headers: { "Content-Type": "application/problem+json" },
          },
        )
      : undefined;
  const { view, form } = await open(fake);
  await fill(form);
  await submit(view);
  const field = form.getByLabelText<HTMLInputElement>("Address");
  await waitFor(() => {
    expect(field.getAttribute("aria-invalid")).toBe("true");
    expect(document.activeElement).toBe(field);
  });
  expect(
    form.getByText(
      "Give the HTTPS address of a public calendar. It must not need a user name or password, and it must not be in the home network.",
    ),
  ).toBeTruthy();
  expect(field.value).toBe(SECRET);
  expect(form.getByLabelText<HTMLInputElement>("Name").value).toBe("School");
  expect(
    form.getByRole<HTMLInputElement>("radio", { name: "Pink" }).checked,
  ).toBe(true);
  expect(view.container.textContent).not.toContain(SECRET);
  expect(view.container.textContent).not.toContain("Refused");
  expect(fake.ctx.route.path).toBe("/subscribe");
  expect(await axeViolations(view.container)).toEqual([]);
});

test("keeps what was typed when the limit is reached", async () => {
  const fake = household();
  fake.event = (path, init) =>
    path === NEW && init?.method === "POST"
      ? Response.json(
          {
            type: "urn:stube:problem:rate-limited",
            title: "Too many requests",
            status: 429,
          },
          {
            status: 429,
            headers: {
              "Content-Type": "application/problem+json",
              "Retry-After": "90",
            },
          },
        )
      : undefined;
  const { view, form } = await open(fake);
  await fill(form);
  await submit(view);
  expect((await form.findByRole("alert")).textContent).toBe(
    "You asked Stube to read calendars too often. You can ask again in 2 minutes.",
  );
  const address = form.getByLabelText<HTMLInputElement>("Address");
  const name = form.getByLabelText<HTMLInputElement>("Name");
  expect(address.value).toBe(SECRET);
  expect(name.value).toBe("School");
  expect(
    form.getByRole<HTMLInputElement>("radio", { name: "Pink" }).checked,
  ).toBe(true);
  expect(address.disabled).toBe(false);
  expect(name.disabled).toBe(false);
  expect(view.container.textContent).not.toContain(SECRET);
  expect(fake.ctx.route.path).toBe("/subscribe");
  expect(await axeViolations(view.container)).toEqual([]);
});

test("says that a feed can lead to another server", async () => {
  const fake = household();
  const { view, form } = await open(fake);
  const field = form.getByLabelText<HTMLInputElement>("Address");
  expect(field.getAttribute("autocomplete")).toBe("off");
  expect(field.getAttribute("autocapitalize")).toBe("off");
  expect(field.getAttribute("spellcheck")).toBe("false");
  const note = form.getByText(
    "The server can pass Stube on to another public server. Each of them learns your home’s internet address.",
  );
  expect(field.getAttribute("aria-describedby")?.split(/\s+/)).toContain(
    note.id,
  );
  expect(await axeViolations(view.container)).toEqual([]);
});

test("opens empty and with a bare route from a link with a query or a fragment", async () => {
  for (const route of [
    `/subscribe?address=${encodeURIComponent(SECRET)}&name=Secret&colour=red`,
    `/subscribe#address=${encodeURIComponent(SECRET)}&name=Secret&colour=red`,
  ]) {
    const fake = household();
    const linked = fake.open("en-GB", route);
    const linkedForm = within(
      await linked.findByRole("form", { name: "Subscribe to a calendar" }),
    );
    await waitFor(() => {
      expect(fake.ctx.route.query.size).toBe(0);
      expect(fake.ctx.calls.navigate).toContainEqual({
        path: "/subscribe",
        replace: true,
      });
    });
    expect(linkedForm.getByLabelText<HTMLInputElement>("Address").value).toBe(
      "",
    );
    expect(linkedForm.getByLabelText<HTMLInputElement>("Name").value).toBe("");
    expect(
      linkedForm.getByRole<HTMLInputElement>("radio", { name: "Purple" })
        .checked,
    ).toBe(true);
    expect(linked.container.textContent).not.toContain("secret.example");
    expect(fake.sent).toEqual([]);
    for (const call of fake.ctx.calls.navigate)
      expect(call.path).not.toMatch(/[?#]|secret\.example/);
    expect(await axeViolations(linked.container)).toEqual([]);
    cleanup();
  }
});

test("sends nothing before the person does", async () => {
  const fake = household();
  const view = fake.open();
  const form = within(await choose(view));
  await fill(form);
  document.dispatchEvent(new Event("visibilitychange"));
  await new Promise((resolve) => window.setTimeout(resolve, 20));
  expect(fake.sent).toEqual([]);
  expect(fake.ctx.route.path).toBe("/subscribe");
  expect(await axeViolations(view.container)).toEqual([]);
});

test("offers it to no guest", async () => {
  const fake = new Fake();
  fake.calendars = [place(own, "private", "Private", "teal")];
  const view = fake.open();
  await view.findByRole("grid");
  await waitFor(() => {
    const button = view.getByRole("button", { name: "New event" });
    if ((button as HTMLButtonElement).disabled) throw new Error("Loading");
  });
  expect(
    view.queryByRole("button", { name: "Subscribe to a calendar" }),
  ).toBeNull();
  expect(view.queryByRole("button", { name: "New calendar" })).toBeNull();
  cleanup();
  const direct = fake.open("en-GB", "/subscribe");
  expect(
    await direct.findByText(
      "Only members of the household can subscribe to a calendar.",
    ),
  ).toBeTruthy();
  expect(direct.queryByLabelText("Address")).toBeNull();
  expect(direct.queryByRole("button", { name: "Subscribe" })).toBeNull();
  await fireEvent.click(
    direct.getByRole("button", { name: "Back to calendar" }),
  );
  await waitFor(() => {
    expect(fake.ctx.route.path).toBe("/");
  });
  expect(await axeViolations(direct.container)).toEqual([]);
});

test("repeats a lost answer with the same key", async () => {
  const fake = household();
  let attempt = 0;
  fake.event = (path, init) => {
    if (path !== NEW || init?.method !== "POST") return undefined;
    attempt++;
    if (attempt === 1) throw new TypeError("Failed to fetch");
    return Response.json(
      place(club, "added", "School", "pink", {
        can_change: false,
        subscription: { state: "waiting", refreshed_at: null },
      }),
      { status: 201 },
    );
  };
  const { view, form } = await open(fake);
  await fill(form);
  await submit(view);
  expect((await form.findByRole("alert")).textContent).toContain("only once");
  expect(form.getByLabelText<HTMLInputElement>("Address").value).toBe(SECRET);
  expect(form.getByLabelText<HTMLInputElement>("Address").disabled).toBe(true);
  await fireEvent.click(await view.findByRole("button", { name: "Try again" }));
  await waitFor(() => {
    expect(attempt).toBe(2);
  });
  const posts = fake.sent.filter(({ path }) => path === NEW);
  expect(posts).toHaveLength(2);
  expect(new Headers(posts[1]?.init.headers).get("Idempotency-Key")).toBe(
    new Headers(posts[0]?.init.headers).get("Idempotency-Key"),
  );
  expect(posts[1]?.init.body).toBe(posts[0]?.init.body);
});

test("keeps what was typed when the sign-in ended and forgets the address when it closes", async () => {
  const fake = household();
  fake.event = (path, init) =>
    path === NEW && init?.method === "POST"
      ? Response.json(
          {
            type: "urn:stube:problem:unauthenticated",
            title: "Signed out",
            status: 401,
          },
          {
            status: 401,
            headers: { "Content-Type": "application/problem+json" },
          },
        )
      : undefined;
  const { view, form } = await open(fake);
  await fill(form);
  await submit(view);
  expect((await form.findByRole("alert")).textContent).toContain(
    "You are signed out",
  );
  expect(form.getByLabelText<HTMLInputElement>("Address").value).toBe(SECRET);
  expect(form.getByLabelText<HTMLInputElement>("Name").value).toBe("School");
  await fireEvent.click(view.getByRole("button", { name: "Close" }));
  await waitFor(() => {
    expect(
      view.queryByRole("form", { name: "Subscribe to a calendar" }),
    ).toBeNull();
    expect(fake.ctx.route.path).toBe("/");
  });
  expect(view.container.textContent).not.toContain(SECRET);
  expect(location.href).not.toContain("secret.example");
  await choose(view);
  expect((view.getByLabelText("Address") as HTMLInputElement).value).toBe("");
  expect((view.getByLabelText("Name") as HTMLInputElement).value).toBe("");
});

const pause = (ms = 40) =>
  new Promise<void>((resolve) => {
    window.setTimeout(resolve, ms);
  });

const waiting = () =>
  place(club, "added", "School", "pink", {
    can_change: false,
    subscription: { state: "waiting", refreshed_at: null },
  });

const created = () => Response.json(waiting(), { status: 201 });

test("adds the new calendar to the list at once", async () => {
  const fake = household();
  fake.event = (path, init) =>
    path === NEW && init?.method === "POST" ? created() : undefined;
  const view = fake.open();
  const form = within(await choose(view));
  await fill(form);
  await submit(view);
  fake.holdReads = new Promise<void>(() => undefined);
  await waitFor(() => {
    expect(fake.ctx.route.path).toBe("/");
  });
  await fireEvent.click(await view.findByRole("button", { name: "Calendars" }));
  const panel = within(await view.findByRole("dialog", { name: "Calendars" }));
  expect(panel.queryByText("School")).not.toBeNull();
});

test("never calls a new calendar gone while its first read waits", async () => {
  const fake = household();
  fake.event = (path, init) =>
    path === NEW && init?.method === "POST" ? created() : undefined;
  const view = fake.open();
  const form = within(await choose(view));
  await fill(form);
  await submit(view);
  let release: () => void = () => undefined;
  fake.holdReads = new Promise<void>((resolve) => {
    release = resolve;
  });
  await waitFor(() => {
    expect(fake.ctx.route.path).toBe("/");
  });
  await fireEvent.click(await view.findByRole("button", { name: /^Next/ }));
  await pause();
  fake.calendars = [...fake.calendars, waiting()];
  fake.holdReads = undefined;
  release();
  await pause(120);
  const alerts = view.queryAllByRole("alert").map((alert) => alert.textContent);
  expect(alerts.join("|")).not.toMatch(/gone|no longer|not there/i);
});

test("clears the query and keeps typed text when a link arrives during the form", async () => {
  const fake = household();
  const { form } = await open(fake);
  await fill(form, { address: "https://typed.example/a.ics" });
  fake.ctx.navigate(`/subscribe?address=${encodeURIComponent(SECRET)}`);
  await waitFor(() => {
    expect(fake.ctx.route.query.size).toBe(0);
  });
  expect(form.getByLabelText<HTMLInputElement>("Address").value).toBe(
    "https://typed.example/a.ics",
  );
  expect(view_value(form)).not.toContain("secret");
  expect(fake.sent).toEqual([]);
});

function view_value(form: BoundFunctions<typeof queries>) {
  return form.getByLabelText<HTMLInputElement>("Address").value;
}

test("sends the form when Enter is pressed in the name", async () => {
  const fake = household();
  fake.event = (path, init) =>
    path === NEW && init?.method === "POST" ? created() : undefined;
  const { form } = await open(fake);
  await fill(form);
  await userEvent.type(form.getByLabelText("Name"), "{Enter}");
  await pause(80);
  expect(fake.sent.filter(({ path }) => path === NEW)).toHaveLength(1);
});

test("sends one request for a double press", async () => {
  const fake = household();
  fake.event = (path, init) =>
    path === NEW && init?.method === "POST" ? created() : undefined;
  const view = await open(fake);
  await fill(view.form);
  const button = view.view.getByRole("button", { name: "Subscribe" });
  button.click();
  button.click();
  await pause(80);
  expect(fake.sent.filter(({ path }) => path === NEW)).toHaveLength(1);
});

test("sends one request when the form is submitted twice at once", async () => {
  const fake = household();
  fake.event = (path, init) =>
    path === NEW && init?.method === "POST" ? created() : undefined;
  const { view, form } = await open(fake);
  await fill(form);
  const element = view.getByRole("form", { name: "Subscribe to a calendar" });
  element.dispatchEvent(
    new Event("submit", { cancelable: true, bubbles: true }),
  );
  element.dispatchEvent(
    new Event("submit", { cancelable: true, bubbles: true }),
  );
  await pause(80);
  expect(fake.sent.filter(({ path }) => path === NEW)).toHaveLength(1);
});

test("a late success from a left form leaves a newer form open", async () => {
  const fake = household();
  fake.event = (path, init) =>
    path === NEW && init?.method === "POST" ? created() : undefined;
  const view = fake.open();
  const form = within(await choose(view));
  await fill(form);
  let release: () => void = () => undefined;
  fake.hold = new Promise<void>((resolve) => {
    release = resolve;
  });
  await submit(view);
  await pause();
  fake.ctx.navigate("/");
  await pause();
  fake.hold = undefined;
  await fireEvent.click(await view.findByRole("button", { name: "Calendars" }));
  await fireEvent.click(
    await view.findByRole("button", { name: "Subscribe to a calendar" }),
  );
  const second = within(
    await view.findByRole("form", { name: "Subscribe to a calendar" }),
  );
  await fill(second, { address: "https://second.example/b.ics" });
  release();
  await pause(120);
  expect(
    view.queryByRole("form", { name: "Subscribe to a calendar" }),
  ).not.toBeNull();
  expect(second.getByLabelText<HTMLInputElement>("Address").value).toBe(
    "https://second.example/b.ics",
  );
});

test("focuses the heading when the form opens", async () => {
  const fake = household();
  const { view } = await open(fake);
  const heading = view.getByRole("heading", {
    name: "Subscribe to a calendar",
  });
  await waitFor(() => {
    expect(document.activeElement).toBe(heading);
  });
});

test("returns focus to Calendars after Cancel on a narrow window", async () => {
  const fake = household();
  const { view, form } = await open(fake);
  await fill(form);
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  await waitFor(() => {
    expect(document.activeElement).toBe(
      view.getByRole("button", { name: "Calendars" }),
    );
  });
});

test("returns focus to Calendars after success on a narrow window", async () => {
  const fake = household();
  fake.event = (path, init) =>
    path === NEW && init?.method === "POST" ? created() : undefined;
  const view = fake.open();
  const form = within(await choose(view));
  await fill(form);
  await submit(view);
  await waitFor(() => {
    expect(document.activeElement).toBe(
      view.getByRole("button", { name: "Calendars" }),
    );
  });
});

test("returns focus to Subscribe to a calendar after Cancel in a wide window", async () => {
  await page.viewport(1280, 800);
  const fake = household();
  const view = fake.open();
  await fireEvent.click(
    await view.findByRole("button", { name: "Subscribe to a calendar" }),
  );
  await view.findByRole("form", { name: "Subscribe to a calendar" });
  expect(document.activeElement?.tagName).toBe("H2");
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  await waitFor(() => {
    expect(document.activeElement).toBe(
      view.getByRole("button", { name: "Subscribe to a calendar" }),
    );
  });
});

test("closes the Calendars panel when subscribe form closes there", async () => {
  const fake = household();
  const view = fake.open();
  await fireEvent.click(await view.findByRole("button", { name: "Calendars" }));
  const panel = within(await view.findByRole("dialog", { name: "Calendars" }));
  await fireEvent.click(
    panel.getByRole("button", { name: "Subscribe to a calendar" }),
  );
  await view.findByRole("form", { name: "Subscribe to a calendar" });
  expect(view.queryByRole("dialog", { name: "Calendars" })).toBeNull();
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  await pause();
  const route = fake.ctx.route.path;
  const dialog = view.queryByRole("dialog", { name: "Calendars" });
  if (route !== "/") fake.ctx.navigate("/");
  expect(route).toBe("/");
  expect(dialog).toBeNull();
});

test("replaces the route without a history step when Cancel closes the form", async () => {
  const fake = household();
  const { view } = await open(fake);
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  await waitFor(() => {
    expect(fake.ctx.route.path).toBe("/");
  });
  expect(fake.ctx.calls.navigate.at(-1)).toEqual({
    path: "/",
    replace: true,
  });
});

test("closes the form when the route leaves subscribe", async () => {
  const fake = household();
  const { view, form } = await open(fake);
  await fill(form);
  fake.ctx.navigate("/");
  await waitFor(() => {
    expect(
      view.queryByRole("form", { name: "Subscribe to a calendar" }),
    ).toBeNull();
  });
  expect(view.queryByLabelText("Address")).toBeNull();
});

test("reports a lost answer after leaving the form", async () => {
  const fake = household();
  fake.event = (path, init) => {
    if (path !== NEW || init?.method !== "POST") return undefined;
    throw new TypeError("Failed to fetch");
  };
  const view = fake.open();
  const form = within(await choose(view));
  await fill(form);
  let release: () => void = () => undefined;
  fake.hold = new Promise<void>((resolve) => {
    release = resolve;
  });
  await submit(view);
  await pause();
  fake.ctx.navigate("/");
  await pause();
  const before = fake.asked.length;
  fake.hold = undefined;
  release();
  await waitFor(() => {
    expect(
      view.getAllByRole("alert").map((alert) => alert.textContent),
    ).toContain(
      "It is not clear whether the subscription worked. The calendar may already be there. Look at your calendars before you subscribe again.",
    );
  });
  expect(fake.asked.length).toBeGreaterThan(before);
  expect(view.container.textContent).not.toContain(SECRET);
});

test("reports a request limit after leaving the form", async () => {
  const fake = household();
  fake.event = (path, init) =>
    path === NEW && init?.method === "POST"
      ? Response.json(
          {
            type: "urn:stube:problem:rate-limited",
            title: "Too many requests",
            status: 429,
          },
          {
            status: 429,
            headers: {
              "Content-Type": "application/problem+json",
              "Retry-After": "90",
            },
          },
        )
      : undefined;
  const view = fake.open();
  const form = within(await choose(view));
  await fill(form);
  let release: () => void = () => undefined;
  fake.hold = new Promise<void>((resolve) => {
    release = resolve;
  });
  await submit(view);
  await pause();
  fake.ctx.navigate("/");
  await pause();
  fake.hold = undefined;
  release();
  await waitFor(() => {
    expect(
      view.getAllByRole("alert").map((alert) => alert.textContent),
    ).toContain(
      "Nothing was added. You asked Stube to read calendars too often. You can ask again in 2 minutes.",
    );
  });
  expect(view.container.textContent).not.toContain(SECRET);
});

test("reports a full calendar after leaving the form", async () => {
  const fake = household();
  fake.event = (path, init) =>
    path === NEW && init?.method === "POST"
      ? Fake.problem(507, "Full")
      : undefined;
  const view = fake.open();
  const form = within(await choose(view));
  await fill(form);
  let release: () => void = () => undefined;
  fake.hold = new Promise<void>((resolve) => {
    release = resolve;
  });
  await submit(view);
  await pause();
  fake.ctx.navigate("/");
  await pause();
  fake.hold = undefined;
  release();
  await waitFor(() => {
    expect(
      view.getAllByRole("alert").map((alert) => alert.textContent),
    ).toContain(
      "Nothing was added. You have added 20 calendars, which is the most that one person can add. A deleted one counts until it is gone for good.",
    );
  });
});

test("shows why a full calendar cannot be subscribed", async () => {
  const fake = household();
  fake.event = (path, init) =>
    path === NEW && init?.method === "POST"
      ? Fake.problem(507, "Full")
      : undefined;
  const { view, form } = await open(fake);
  await fill(form);
  await submit(view);
  expect((await form.findByRole("alert")).textContent).toBe(
    "You have added 20 calendars, which is the most that one person can add. A deleted one counts until it is gone for good.",
  );
});

test("offers Refresh when the subscribe route cannot load", async () => {
  const fake = household();
  fake.denied = 503;
  const view = fake.open("en-GB", "/subscribe");
  const refresh = await view.findByRole("button", { name: "Refresh" });
  fake.denied = 0;
  await fireEvent.click(refresh);
  expect(
    await view.findByRole("form", { name: "Subscribe to a calendar" }),
  ).toBeTruthy();
});

test("returns to the last page that was neither the form nor subscribe", async () => {
  const fake = household();
  const view = fake.open("en-GB", "/agenda");
  await newEvent(view);
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  await pause();
  fake.ctx.navigate("/?x=1");
  await pause();
  fake.ctx.navigate("/subscribe");
  await view.findByRole("form", { name: "Subscribe to a calendar" });
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  await waitFor(() => {
    expect(fake.ctx.route.path + "?" + fake.ctx.route.query.toString()).toBe(
      "/?x=1",
    );
  });
});

test("returns to the page query when subscribe opens from its link", async () => {
  const fake = household();
  const view = fake.open("en-GB", "/?x=1");
  const form = within(await choose(view));
  await fill(form);
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  await waitFor(() => {
    expect(fake.ctx.route.path + "?" + fake.ctx.route.query.toString()).toBe(
      "/?x=1",
    );
  });
});

test("does not return to an old event link after Cancel", async () => {
  const fake = household();
  const day = "2027-06-15";
  fake.days = [
    occurrence("Old one", day + "T10:00:00", day + "T11:00:00", {
      calendar: own,
    }),
  ];
  const view = fake.open("en-GB", `/event/${id}?day=${day}`);
  await view.findByRole("heading", { level: 2 });
  await newEvent(view);
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  await pause();
  await fireEvent.click(view.getByRole("button", { name: "Today" }));
  await pause();
  fake.ctx.navigate("/subscribe");
  await view.findByRole("form", { name: "Subscribe to a calendar" });
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  await waitFor(() => {
    expect(fake.ctx.route.path).toBe("/");
  });
});

test.each([401, 503, 500])(
  "keeps the form when a background refresh answers %i",
  async (status) => {
    const fake = household();
    const { view, form } = await open(fake);
    await fill(form);
    fake.denied = status;
    document.dispatchEvent(new Event("visibilitychange"));
    await pause(60);
    expect(
      view.queryByRole("form", { name: "Subscribe to a calendar" }),
    ).not.toBeNull();
    expect((view.getByLabelText("Address") as HTMLInputElement).value).toBe(
      SECRET,
    );
    expect((view.getByLabelText("Name") as HTMLInputElement).value).toBe(
      "School",
    );
  },
);

test("keeps the form when a followed read finds the sign-in ended", async () => {
  const fake = household();
  fake.calendars = [...fake.calendars, school()];
  fake.event = (path, init) =>
    path === `/api/calendar/v1/calendars/${club.slice(-36)}/refresh` &&
    init?.method === "POST"
      ? Response.json(school(), { status: 202 })
      : undefined;
  const view = fake.open();
  await fireEvent.click(await view.findByRole("button", { name: "Calendars" }));
  const panel = within(await view.findByRole("dialog", { name: "Calendars" }));
  await fireEvent.click(panel.getByRole("button", { name: "More for School" }));
  await fireEvent.click(view.getByRole("menuitem", { name: "Refresh now" }));
  let release: () => void = () => undefined;
  fake.holdReads = new Promise<void>((resolve) => {
    release = resolve;
  });
  await fireEvent.click(
    panel.getByRole("button", { name: "Subscribe to a calendar" }),
  );
  const form = within(
    await view.findByRole("form", { name: "Subscribe to a calendar" }),
  );
  await fill(form);
  fake.denied = 401;
  fake.holdReads = undefined;
  release();
  await pause(120);
  expect(
    view.queryByRole("form", { name: "Subscribe to a calendar" }),
  ).not.toBeNull();
  expect((view.getByLabelText("Address") as HTMLInputElement).value).toBe(
    SECRET,
  );
});

test("shows the end of the sign-in after Cancel", async () => {
  const fake = household();
  const { view } = await open(fake);
  fake.denied = 401;
  document.dispatchEvent(new Event("visibilitychange"));
  await pause(60);
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  await waitFor(() => {
    expect(view.container.textContent).toMatch(/Access revoked|sign/i);
  });
});

test("asks again after Close when the sign-in ended", async () => {
  const fake = household();
  fake.event = (path, init) =>
    path === NEW && init?.method === "POST"
      ? Fake.problem(401, "Signed out")
      : undefined;
  const { view, form } = await open(fake);
  await fill(form);
  await submit(view);
  await form.findByRole("alert");
  const before = fake.asked.length;
  await fireEvent.click(view.getByRole("button", { name: "Close" }));
  await waitFor(() => {
    expect(fake.asked.length).toBeGreaterThan(before);
  });
});

test("reloads the days after Cancel when they failed behind the form", async () => {
  const fake = household();
  const view = fake.open("en-GB", "/");
  await view.findByRole("button", { name: "Calendars" });
  await pause();
  let release: () => void = () => undefined;
  fake.holdReads = new Promise<void>((resolve) => {
    release = resolve;
  });
  await fireEvent.click(view.getByRole("button", { name: /^Next/ }));
  await fireEvent.click(view.getByRole("button", { name: "Calendars" }));
  await fireEvent.click(
    await view.findByRole("button", { name: "Subscribe to a calendar" }),
  );
  await view.findByRole("form", { name: "Subscribe to a calendar" });
  fake.denied = 503;
  fake.holdReads = undefined;
  release();
  await pause(100);
  fake.denied = 0;
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  await waitFor(() => {
    expect(view.container.querySelector('.view[aria-busy="true"]')).toBeNull();
  });
});

test("follows a subscribe link after discarding a typed event", async () => {
  const fake = household();
  const view = fake.open("en-GB", "/");
  const eventForm = within(await newEvent(view));
  await fireEvent.input(eventForm.getByLabelText("Title"), {
    target: { value: "Dentist" },
  });
  fake.ctx.navigate("/subscribe");
  await pause(60);
  expect((view.getByLabelText("Title") as HTMLInputElement).value).toBe(
    "Dentist",
  );
  await fireEvent.click(view.getByRole("button", { name: /^Discard/ }));
  await waitFor(() => {
    expect(
      view.queryByRole("form", { name: "Subscribe to a calendar" }),
    ).not.toBeNull();
  });
  expect(fake.ctx.route.path).toBe("/subscribe");
});

test("an untouched event form gives way to a subscribe link", async () => {
  const fake = household();
  const view = fake.open("en-GB", "/");
  await newEvent(view);
  fake.ctx.navigate("/subscribe");
  await waitFor(() => {
    expect(
      view.queryByRole("form", { name: "Subscribe to a calendar" }),
    ).not.toBeNull();
  });
  expect(fake.ctx.route.path).toBe("/subscribe");
});

test("clears the old message when the name is missing", async () => {
  const fake = household();
  fake.event = (path, init) =>
    path === NEW && init?.method === "POST"
      ? Fake.problem(429, "Too many")
      : undefined;
  const { view, form } = await open(fake);
  await fill(form);
  await submit(view);
  expect((await form.findByRole("alert")).textContent).toBe("Too many");
  await fireEvent.input(form.getByLabelText("Name"), {
    target: { value: "" },
  });
  await submit(view);
  await pause();
  expect(view.queryByText("Too many")).toBeNull();
  expect(form.getByText("Give the calendar a name.")).toBeTruthy();
  await waitFor(() => {
    expect(form.getByLabelText("Name").getAttribute("aria-invalid")).toBe(
      "true",
    );
  });
  expect(fake.sent.filter(({ path }) => path === NEW)).toHaveLength(1);
});

test("says at the name what is wrong", async () => {
  const fake = household();
  fake.event = (path, init) =>
    path === NEW && init?.method === "POST"
      ? Response.json(
          {
            type: "urn:stube:problem:validation",
            title: "Check the entry",
            status: 400,
            errors: [{ pointer: "/name", detail: "Refused the name" }],
          },
          {
            status: 400,
            headers: { "Content-Type": "application/problem+json" },
          },
        )
      : undefined;
  const { view, form } = await open(fake);
  await fill(form);
  await submit(view);
  const name = form.getByLabelText<HTMLInputElement>("Name");
  await waitFor(() => {
    expect(name.getAttribute("aria-invalid")).toBe("true");
    expect(document.activeElement).toBe(name);
  });
  expect(
    form.getByText(
      "Give the calendar a name of 1 to 60 characters, without invisible characters, and not Private or Household.",
    ),
  ).toBeTruthy();
  expect(view.container.textContent).not.toContain("Refused the name");
});

test("does not repeat a lost subscription after a day", async () => {
  const fake = household();
  let attempts = 0;
  fake.event = (path, init) => {
    if (path !== NEW || init?.method !== "POST") return undefined;
    attempts++;
    throw new TypeError("Failed to fetch");
  };
  const { view, form } = await open(fake);
  await fill(form);
  await submit(view);
  await view.findByRole("button", { name: "Try again" });
  vi.setSystemTime(new Date("2027-03-19T10:00:00"));
  await fireEvent.click(view.getByRole("button", { name: "Try again" }));
  await waitFor(() => {
    expect(form.getByText(/too old to repeat/)).toBeTruthy();
  });
  expect(attempts).toBe(1);
  expect(form.getByLabelText<HTMLInputElement>("Address").value).toBe(SECRET);
});

test("shows a refused subscription and clears the address", async () => {
  const fake = household();
  fake.event = (path, init) =>
    path === NEW && init?.method === "POST"
      ? Fake.problem(403, "Access revoked")
      : undefined;
  const { view, form } = await open(fake);
  await fill(form);
  await submit(view);
  await waitFor(() => {
    expect(
      view.queryByRole("form", { name: "Subscribe to a calendar" }),
    ).toBeNull();
    expect(view.container.textContent).toContain("Access revoked");
  });
  expect(view.container.textContent).not.toContain(SECRET);
  expect(fake.ctx.route.path).toBe("/");
});

test("keeps the subscribe form open while an event read finishes", async () => {
  const fake = household();
  const now = new Date();
  const day = `${String(now.getFullYear())}-${String(now.getMonth() + 1).padStart(2, "0")}-${String(now.getDate()).padStart(2, "0")}`;
  fake.days = [
    occurrence("Dinner", day + "T10:00:00", day + "T11:00:00", {
      calendar: own,
    }),
  ];
  fake.event = (path) =>
    path.includes(id)
      ? Response.json({
          etag: '"t"',
          calendar: own,
          event: {
            title: "Dinner",
            start: { date_time: day + "T10:00:00", time_zone: "UTC" },
            end: { date_time: day + "T11:00:00", time_zone: "UTC" },
          },
        })
      : undefined;
  const view = fake.open("en-GB", "/");
  const row = await view.findByRole("button", { name: /Dinner/ });
  let release: () => void = () => undefined;
  fake.holdReads = new Promise<void>((resolve) => {
    release = resolve;
  });
  await fireEvent.click(row);
  await fireEvent.click(view.getByRole("button", { name: "Calendars" }));
  await fireEvent.click(
    await view.findByRole("button", { name: "Subscribe to a calendar" }),
  );
  const form = within(
    await view.findByRole("form", { name: "Subscribe to a calendar" }),
  );
  await fill(form);
  fake.holdReads = undefined;
  release();
  await pause(150);
  expect(fake.ctx.route.path).toBe("/subscribe");
  expect(
    (view.queryByLabelText("Address") as HTMLInputElement | null)?.value,
  ).toBe(SECRET);
});

test("says in English, German and formal German that only they see it and the address can hold a secret", async () => {
  const cases = [
    {
      locale: "en-GB",
      about:
        "Only you see this calendar in Stube, and you can share it afterwards.",
      secret: "The address can hold a secret. Stube does not show it again.",
      name: "Subscribe to a calendar",
    },
    {
      locale: "de-DE",
      about:
        "Nur du siehst diesen Kalender in Stube, und du kannst ihn danach teilen.",
      secret:
        "Die Adresse kann ein Geheimnis enthalten. Stube zeigt sie danach nicht mehr.",
      name: "Kalender abonnieren",
    },
    {
      locale: "de-x-formal",
      about:
        "Nur Sie sehen diesen Kalender in Stube, und Sie können ihn danach teilen.",
      secret:
        "Die Adresse kann ein Geheimnis enthalten. Stube zeigt sie danach nicht mehr.",
      name: "Kalender abonnieren",
    },
  ];
  for (const { locale, about, secret, name } of cases) {
    await loadTexts(locale);
    const fake = household();
    const view = fake.open(locale, "/subscribe");
    const form = within(await view.findByRole("form", { name }));
    expect(form.getByText(about)).toBeTruthy();
    expect(form.getByText(secret)).toBeTruthy();
    cleanup();
    await loadTexts("en");
  }
});

class DelayedList extends Fake {
  delayLists = false;
  delayedReads = 0;
  listReads = 0;
  delayed: Promise<void> | undefined;
  override host(locale: string, route = "/") {
    const ctx = super.host(locale, route);
    const inner = ctx.api.fetch.bind(ctx.api);
    ctx.api.fetch = async (path: string, init?: RequestInit) => {
      if (
        path.startsWith("/api/calendar/v1/calendars") &&
        (!init?.method || init.method === "GET")
      )
        this.listReads++;
      if (
        this.delayLists &&
        path.startsWith("/api/calendar/v1/calendars") &&
        (!init?.method || init.method === "GET")
      ) {
        this.delayedReads++;
        const answer = await inner(path, init);
        if (this.delayed) await this.delayed;
        return answer;
      }
      return inner(path, init);
    };
    return ctx;
  }
}

const hold = () => {
  let release: () => void = () => undefined;
  const promise = new Promise<void>((resolve) => {
    release = resolve;
  });
  return {
    promise,
    release: () => {
      release();
    },
  };
};

test("Back to the form route during subscribe closes it and goes home", async () => {
  const fake = household();
  const view = fake.open("en-GB", "/");
  await newEvent(view);
  fake.ctx.navigate("/subscribe");
  await view.findByRole("form", { name: "Subscribe to a calendar" });
  fake.ctx.navigate("/form");
  await pause(120);
  expect(
    view.queryByRole("form", { name: "Subscribe to a calendar" }),
  ).toBeNull();
  expect(fake.ctx.route.path).toBe("/");
  let calls = 0;
  const real = fake.ctx.navigate.bind(fake.ctx);
  Object.defineProperty(fake.ctx, "navigate", {
    value: (path: string, options?: { replace?: boolean }) => {
      if (++calls > 50) throw new Error("navigation loop");
      real(path, options);
    },
  });
  await newEvent(view);
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  await pause(120);
  expect(fake.ctx.route.path).toBe("/");
  expect(view.queryByRole("form", { name: "New event" })).toBeNull();
  expect(calls).toBeLessThan(50);
});

test("after leaving with a lost answer a new form uses a new key", async () => {
  const fake = household();
  let made = 0;
  fake.event = (path, init) => {
    if (path !== NEW || init?.method !== "POST") return undefined;
    if (made++ === 0) throw new TypeError("Failed to fetch");
    return created();
  };
  const view = fake.open();
  const form = within(await choose(view));
  await fill(form);
  const gate = hold();
  fake.hold = gate.promise;
  await submit(view);
  await pause();
  fake.ctx.navigate("/");
  await pause();
  fake.hold = undefined;
  gate.release();
  await waitFor(() => {
    expect(
      view.getAllByRole("alert").map((alert) => alert.textContent),
    ).toContain(
      "It is not clear whether the subscription worked. The calendar may already be there. Look at your calendars before you subscribe again.",
    );
  });
  const second = within(await choose(view));
  await fill(second);
  await submit(view);
  await waitFor(() => {
    expect(made).toBe(2);
  });
  const posts = fake.sent.filter(({ path }) => path === NEW);
  expect(posts).toHaveLength(2);
  expect(new Headers(posts[1]?.init.headers).get("Idempotency-Key")).not.toBe(
    new Headers(posts[0]?.init.headers).get("Idempotency-Key"),
  );
});

test("says in every language that a left lost answer may already be there", async () => {
  const cases = [
    {
      locale: "en-GB",
      words:
        "It is not clear whether the subscription worked. The calendar may already be there. Look at your calendars before you subscribe again.",
    },
    {
      locale: "de-DE",
      words:
        "Es ist nicht klar, ob das Abonnieren geklappt hat. Der Kalender ist vielleicht schon da. Sieh in deinen Kalendern nach, bevor du noch einmal abonnierst.",
    },
    {
      locale: "de-x-formal",
      words:
        "Es ist nicht klar, ob das Abonnieren geklappt hat. Der Kalender ist vielleicht schon da. Sehen Sie in Ihren Kalendern nach, bevor Sie noch einmal abonnieren.",
    },
  ];
  for (const { locale, words } of cases) {
    await loadTexts(locale);
    expect(texts().subscription.subscribe.unknownLeft).toBe(words);
  }
});

test("after a lost answer a wait limit keeps the key and never says nothing was added", async () => {
  const fake = household();
  let made = 0;
  fake.event = (path, init) => {
    if (path !== NEW || init?.method !== "POST") return undefined;
    made++;
    if (made === 1) throw new TypeError("Failed to fetch");
    if (made === 2)
      return Response.json(
        {
          type: "urn:stube:problem:rate-limited",
          title: "Too many requests",
          status: 429,
        },
        {
          status: 429,
          headers: {
            "Content-Type": "application/problem+json",
            "Retry-After": "90",
          },
        },
      );
    return created();
  };
  const { view, form } = await open(fake);
  await fill(form);
  await submit(view);
  await form.findByText(/Could not confirm the subscription/);
  await fireEvent.click(view.getByRole("button", { name: "Try again" }));
  await waitFor(() => {
    expect(form.getByRole("alert").textContent).toBe(
      "You asked Stube to read calendars too often. You can ask again in 2 minutes.",
    );
  });
  expect(form.getByRole("alert").textContent).not.toContain(
    "Nothing was added",
  );
  expect(view.getByRole("button", { name: "Try again" })).toBeTruthy();
  await fireEvent.click(view.getByRole("button", { name: "Try again" }));
  await waitFor(() => {
    expect(made).toBe(3);
  });
  const posts = fake.sent.filter(({ path }) => path === NEW);
  expect(posts).toHaveLength(3);
  const keys = posts.map(({ init }) =>
    new Headers(init.headers).get("Idempotency-Key"),
  );
  expect(keys[1]).toBe(keys[0]);
  expect(keys[2]).toBe(keys[0]);
});

test("a wait limit on the first try may use a new key", async () => {
  const fake = household();
  let made = 0;
  fake.event = (path, init) => {
    if (path !== NEW || init?.method !== "POST") return undefined;
    made++;
    if (made === 1)
      return Response.json(
        {
          type: "urn:stube:problem:rate-limited",
          title: "Too many requests",
          status: 429,
        },
        {
          status: 429,
          headers: {
            "Content-Type": "application/problem+json",
            "Retry-After": "90",
          },
        },
      );
    return created();
  };
  const { view, form } = await open(fake);
  await fill(form);
  await submit(view);
  await waitFor(() => {
    expect(form.getByRole("alert").textContent).toContain(
      "You can ask again in 2 minutes.",
    );
  });
  expect(view.getByRole("button", { name: "Subscribe" })).toBeTruthy();
  await submit(view);
  await waitFor(() => {
    expect(made).toBe(2);
  });
  const posts = fake.sent.filter(({ path }) => path === NEW);
  expect(posts).toHaveLength(2);
  expect(new Headers(posts[1]?.init.headers).get("Idempotency-Key")).not.toBe(
    new Headers(posts[0]?.init.headers).get("Idempotency-Key"),
  );
});

test("Back closes subscribe, refreshes the page and keeps focus", async () => {
  const fake = household();
  const view = fake.open();
  await fill(within(await choose(view)));
  const before = fake.asked.length;
  fake.ctx.navigate("/");
  await pause(150);
  expect(
    view.queryByRole("form", { name: "Subscribe to a calendar" }),
  ).toBeNull();
  expect(fake.asked.length).toBeGreaterThan(before);
  expect(document.activeElement).not.toBe(document.body);
});

test("Back after the sign-in ended behind the form shows it", async () => {
  const fake = household();
  const view = fake.open();
  await fill(within(await choose(view)));
  fake.denied = 401;
  document.dispatchEvent(new Event("visibilitychange"));
  await pause();
  fake.ctx.navigate("/");
  await pause(150);
  expect(view.container.textContent).toMatch(/Access revoked/);
  expect(
    view.queryByRole("form", { name: "Subscribe to a calendar" }),
  ).toBeNull();
});

test("a list read that began before the subscription keeps the new calendar", async () => {
  const fake = new DelayedList();
  fake.calendars = [
    place(own, "private", "Private", "teal"),
    place(
      "stube:calendar:calendar:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b13",
      "shared",
      "Household",
      "blue",
    ),
  ];
  const gate = hold();
  fake.delayed = gate.promise;
  const view = fake.open("en-GB", "/");
  await fireEvent.click(await view.findByRole("button", { name: "Calendars" }));
  fake.delayLists = true;
  document.dispatchEvent(new Event("visibilitychange"));
  await pause();
  expect(fake.delayedReads).toBeGreaterThan(0);
  await fireEvent.click(
    await view.findByRole("button", { name: "Subscribe to a calendar" }),
  );
  const form = within(
    await view.findByRole("form", { name: "Subscribe to a calendar" }),
  );
  await fill(form);
  fake.delayLists = false;
  fake.event = (path, init) => {
    if (path !== NEW || init?.method !== "POST") return undefined;
    fake.calendars = [...fake.calendars, waiting()];
    return created();
  };
  const readsBefore = fake.listReads;
  await submit(view);
  await waitFor(() => {
    expect(fake.ctx.route.path).toBe("/");
    expect(fake.listReads).toBeGreaterThanOrEqual(readsBefore + 1);
  });
  await pause(40);
  gate.release();
  await pause(150);
  await fireEvent.click(await view.findByRole("button", { name: "Calendars" }));
  const panel = within(await view.findByRole("dialog", { name: "Calendars" }));
  expect(panel.queryByText("School")).not.toBeNull();
  expect(
    view.queryAllByRole("alert").map((alert) => alert.textContent),
  ).not.toContain("“School” is not there any more.");
});

test("an older followed list read keeps a new calendar", async () => {
  await page.viewport(1100, 800);
  const fake = new DelayedList();
  fake.calendars = [
    place(own, "private", "Private", "teal"),
    place(
      "stube:calendar:calendar:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b13",
      "shared",
      "Household",
      "blue",
    ),
    school(),
  ];
  fake.event = (path, init) => {
    const refresh = /\/calendars\/.{36}\/refresh$/.exec(path)?.[0];
    if (refresh && init?.method === "POST")
      return Response.json(school(), { status: 202 });
    if (path === NEW && init?.method === "POST") {
      fake.calendars = [
        ...fake.calendars,
        place(club.replace(/2$/, "3"), "added", "Music", "green", {
          can_change: false,
          subscription: sub({ state: "waiting", refreshed_at: null }),
        }),
      ];
      return Response.json(fake.calendars.at(-1), { status: 201 });
    }
    return undefined;
  };
  const gate = hold();
  fake.delayed = gate.promise;
  const view = fake.open();
  await view.findByRole("checkbox", { name: "School" });
  const [more] = view.getAllByRole("button", { name: "More for School" });
  if (!more) throw new Error("Missing More for School");
  await fireEvent.click(more);
  fake.delayLists = true;
  await fireEvent.click(view.getByRole("menuitem", { name: "Refresh now" }));
  await pause();
  await fireEvent.click(
    await view.findByRole("button", { name: "Subscribe to a calendar" }),
  );
  const form = within(
    await view.findByRole("form", { name: "Subscribe to a calendar" }),
  );
  await fill(form, { name: "Music" });
  const readsBefore = fake.listReads;
  fake.delayLists = false;
  await submit(view);
  await waitFor(() => {
    expect(
      view.queryByRole("form", { name: "Subscribe to a calendar" }),
    ).toBeNull();
    expect(fake.listReads).toBeGreaterThanOrEqual(readsBefore + 1);
  });
  await pause(40);
  gate.release();
  await pause(150);
  expect(view.queryByText("Music")).not.toBeNull();
  expect(
    view.queryAllByRole("alert").map((alert) => alert.textContent),
  ).not.toContain("“School” is not there any more.");
});

test("a late lost answer waits for an event form to close", async () => {
  const fake = household();
  fake.event = (path, init) => {
    if (path !== NEW || init?.method !== "POST") return undefined;
    throw new TypeError("Failed to fetch");
  };
  const view = fake.open();
  const form = within(await choose(view));
  await fill(form);
  const gate = hold();
  fake.hold = gate.promise;
  await submit(view);
  await pause();
  fake.ctx.navigate("/");
  await pause();
  fake.hold = undefined;
  await newEvent(view);
  gate.release();
  await pause(150);
  expect(view.queryByRole("form", { name: "New event" })).not.toBeNull();
  expect(
    view.queryAllByRole("alert").map((alert) => alert.textContent),
  ).not.toContain(
    "It is not clear whether the subscription worked. The calendar may already be there. Look at your calendars before you subscribe again.",
  );
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  await waitFor(() => {
    expect(
      view.getAllByRole("alert").map((alert) => alert.textContent),
    ).toContain(
      "It is not clear whether the subscription worked. The calendar may already be there. Look at your calendars before you subscribe again.",
    );
  });
});

test("a late lost answer waits for a newer subscribe form", async () => {
  const fake = household();
  let made = 0;
  fake.event = (path, init) => {
    if (path !== NEW || init?.method !== "POST") return undefined;
    if (made++ === 0) throw new TypeError("Failed to fetch");
    return created();
  };
  const view = fake.open();
  const form = within(await choose(view));
  await fill(form);
  const gate = hold();
  fake.hold = gate.promise;
  await submit(view);
  await pause();
  fake.ctx.navigate("/");
  await pause();
  fake.hold = undefined;
  const newer = within(await choose(view));
  await fill(newer, { address: "https://second.example/b.ics" });
  gate.release();
  await pause(150);
  expect(
    view.queryByRole("form", { name: "Subscribe to a calendar" }),
  ).not.toBeNull();
  expect((view.getByLabelText("Address") as HTMLInputElement).value).toBe(
    "https://second.example/b.ics",
  );
  expect(
    view.queryAllByRole("alert").map((alert) => alert.textContent),
  ).not.toContain(
    "It is not clear whether the subscription worked. The calendar may already be there. Look at your calendars before you subscribe again.",
  );
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  await waitFor(() => {
    expect(
      view.getAllByRole("alert").map((alert) => alert.textContent),
    ).toContain(
      "It is not clear whether the subscription worked. The calendar may already be there. Look at your calendars before you subscribe again.",
    );
  });
});

test("a late refusal from an old form waits for a newer form", async () => {
  const fake = household();
  fake.event = (path, init) =>
    path === NEW && init?.method === "POST"
      ? Fake.problem(403, "Access revoked")
      : undefined;
  const view = fake.open();
  const form = within(await choose(view));
  await fill(form);
  const gate = hold();
  fake.hold = gate.promise;
  await submit(view);
  await pause();
  fake.ctx.navigate("/");
  await pause();
  fake.hold = undefined;
  const newer = within(await choose(view));
  await fill(newer, { address: "https://second.example/b.ics" });
  gate.release();
  await pause(150);
  expect(
    view.queryByRole("form", { name: "Subscribe to a calendar" }),
  ).not.toBeNull();
  expect((view.getByLabelText("Address") as HTMLInputElement).value).toBe(
    "https://second.example/b.ics",
  );
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  await waitFor(() => {
    expect(view.container.textContent).toContain("Access revoked");
  });
  expect(
    view.queryByRole("form", { name: "Subscribe to a calendar" }),
  ).toBeNull();
});

test.each([
  [400, "The calendar was not added."],
  [401, "You are signed out, so the calendar cannot be subscribed here."],
  [422, "The calendar was not added."],
] as const)("tells a late %i answer after leaving", async (status, text) => {
  const fake = household();
  fake.event = (path, init) =>
    path === NEW && init?.method === "POST"
      ? Fake.problem(status, "No")
      : undefined;
  const view = fake.open();
  await fill(within(await choose(view)));
  const gate = hold();
  fake.hold = gate.promise;
  await submit(view);
  await pause();
  fake.ctx.navigate("/");
  await pause();
  fake.hold = undefined;
  gate.release();
  await waitFor(() => {
    expect(view.container.textContent).toContain(text);
  });
});

test("an event read that began earlier and answers 401 keeps the subscribe form", async () => {
  const fake = household();
  fake.days = [
    occurrence("Dinner", "2027-03-17T10:00:00", "2027-03-17T11:00:00", {
      calendar: own,
    }),
  ];
  fake.event = (path) =>
    path.includes(id) ? Fake.problem(401, "Signed out") : undefined;
  const view = fake.open();
  const row = await view.findByRole("button", { name: /Dinner/ });
  const gate = hold();
  fake.holdReads = gate.promise;
  await fireEvent.click(row);
  await fill(within(await choose(view)));
  fake.holdReads = undefined;
  gate.release();
  await pause(150);
  expect(fake.ctx.route.path).toBe("/subscribe");
  expect(
    (view.queryByLabelText("Address") as HTMLInputElement | null)?.value,
  ).toBe(SECRET);
});

test("an event read that began earlier and answers 401 keeps a typed event form", async () => {
  const fake = household();
  fake.days = [
    occurrence("Dinner", "2027-03-17T10:00:00", "2027-03-17T11:00:00", {
      calendar: own,
    }),
  ];
  fake.event = (path) =>
    path.includes(id) ? Fake.problem(401, "Signed out") : undefined;
  const view = fake.open();
  const row = await view.findByRole("button", { name: /Dinner/ });
  const gate = hold();
  fake.holdReads = gate.promise;
  await fireEvent.click(row);
  const form = within(await newEvent(view));
  await fireEvent.input(form.getByLabelText("Title"), {
    target: { value: "Typed words" },
  });
  fake.holdReads = undefined;
  gate.release();
  await pause(150);
  expect((view.getByLabelText("Title") as HTMLInputElement).value).toBe(
    "Typed words",
  );
  expect(view.getByText(/You are signed out/)).toBeTruthy();
});

test("an event read that began earlier and answers 403 keeps a typed event form", async () => {
  const fake = household();
  fake.days = [
    occurrence("Dinner", "2027-03-17T10:00:00", "2027-03-17T11:00:00", {
      calendar: own,
    }),
  ];
  fake.event = (path) =>
    path.includes(id) ? Fake.problem(403, "Refused") : undefined;
  const view = fake.open();
  const row = await view.findByRole("button", { name: /Dinner/ });
  const gate = hold();
  fake.holdReads = gate.promise;
  await fireEvent.click(row);
  const form = within(await newEvent(view));
  await fireEvent.input(form.getByLabelText("Title"), {
    target: { value: "Typed words" },
  });
  fake.holdReads = undefined;
  gate.release();
  await pause(150);
  expect((view.getByLabelText("Title") as HTMLInputElement).value).toBe(
    "Typed words",
  );
  expect(view.queryByRole("form", { name: "New event" })).not.toBeNull();
});

test("forgets the subscribe link after Keep editing", async () => {
  const fake = household();
  const view = fake.open();
  const form = within(await newEvent(view));
  await fireEvent.input(form.getByLabelText("Title"), {
    target: { value: "Dentist" },
  });
  fake.ctx.navigate("/subscribe");
  await pause();
  await fireEvent.click(view.getByRole("button", { name: "Keep editing" }));
  await pause();
  await fireEvent.input(form.getByLabelText("Title"), {
    target: { value: "" },
  });
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  await pause();
  const discard = view.queryByRole("button", { name: /^Discard/ });
  if (discard) {
    await fireEvent.click(discard);
    await pause();
  }
  expect(
    view.queryByRole("form", { name: "Subscribe to a calendar" }),
  ).toBeNull();
  expect(fake.ctx.route.path).toBe("/");
});

test("holds a subscribe link until the New calendar dialog closes", async () => {
  const fake = household();
  const view = fake.open();
  await fireEvent.click(await view.findByRole("button", { name: "Calendars" }));
  await fireEvent.click(
    await view.findByRole("button", { name: "New calendar" }),
  );
  const dialog = within(
    await view.findByRole("dialog", { name: "New calendar" }),
  );
  fake.ctx.navigate("/subscribe");
  await pause();
  expect(view.queryByRole("dialog", { name: "New calendar" })).not.toBeNull();
  expect(
    view.queryByRole("form", { name: "Subscribe to a calendar" }),
  ).toBeNull();
  await fireEvent.click(dialog.getByRole("button", { name: "Cancel" }));
  await waitFor(() => {
    expect(
      view.queryByRole("form", { name: "Subscribe to a calendar" }),
    ).not.toBeNull();
  });
  expect(view.queryByRole("dialog", { name: "New calendar" })).toBeNull();
});

test("forgets a held subscribe link when an event form saves", async () => {
  const fake = household();
  let release: () => void = () => undefined;
  fake.event = (path, init) =>
    path === "/api/calendar/v1/events" && init?.method === "POST"
      ? Response.json({ etag: '"new"' }, { status: 201 })
      : undefined;
  const view = fake.open();
  const form = within(await newEvent(view));
  await fireEvent.input(form.getByLabelText("Title"), {
    target: { value: "Dentist" },
  });
  fake.hold = new Promise<void>((resolve) => {
    release = resolve;
  });
  await fireEvent.click(view.getByRole("button", { name: "Save" }));
  await pause();
  fake.ctx.navigate("/subscribe");
  await pause();
  expect(
    view.queryByRole("form", { name: "Subscribe to a calendar" }),
  ).toBeNull();
  fake.hold = undefined;
  release();
  await waitFor(() => {
    expect(fake.ctx.route.path).toBe("/");
  });
  await pause(120);
  expect(
    view.queryByRole("form", { name: "Subscribe to a calendar" }),
  ).toBeNull();
});

test("forgets a held subscribe link when an event save loses access", async () => {
  const fake = household();
  let release: () => void = () => undefined;
  fake.event = (path, init) =>
    path === "/api/calendar/v1/events" && init?.method === "POST"
      ? Fake.problem(403, "Access revoked")
      : undefined;
  const view = fake.open();
  const form = within(await newEvent(view));
  await fireEvent.input(form.getByLabelText("Title"), {
    target: { value: "Dentist" },
  });
  fake.hold = new Promise<void>((resolve) => {
    release = resolve;
  });
  await fireEvent.click(view.getByRole("button", { name: "Save" }));
  await pause();
  fake.ctx.navigate("/subscribe");
  await pause();
  fake.hold = undefined;
  release();
  await waitFor(() => {
    expect(view.container.textContent).toContain("Access revoked");
  });
  await pause(120);
  expect(
    view.queryByRole("form", { name: "Subscribe to a calendar" }),
  ).toBeNull();
  expect(fake.ctx.route.path).toBe("/");
});

test("forgets a held subscribe link on another route change", async () => {
  const fake = household();
  const view = fake.open();
  await fireEvent.click(await view.findByRole("button", { name: "Calendars" }));
  await fireEvent.click(
    await view.findByRole("button", { name: "New calendar" }),
  );
  const dialog = within(
    await view.findByRole("dialog", { name: "New calendar" }),
  );
  fake.ctx.navigate("/subscribe");
  await pause();
  fake.ctx.navigate("/");
  await pause();
  expect(fake.ctx.route.path).toBe("/");
  await fireEvent.click(dialog.getByRole("button", { name: "Cancel" }));
  await pause(150);
  expect(
    view.queryByRole("form", { name: "Subscribe to a calendar" }),
  ).toBeNull();
  expect(fake.ctx.route.path).toBe("/");
});

test("a second subscribe link keeps the open form", async () => {
  const fake = household();
  const { view, form } = await open(fake);
  await fill(form, { address: "https://typed.example/a.ics" });
  fake.ctx.navigate("/subscribe?address=https%3A%2F%2Fother.example%2Fb.ics");
  await pause();
  expect(fake.ctx.route.query.size).toBe(0);
  expect((view.getByLabelText("Address") as HTMLInputElement).value).toBe(
    "https://typed.example/a.ics",
  );
  expect(
    view.getByRole("form", { name: "Subscribe to a calendar" }),
  ).toBeTruthy();
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  await waitFor(() => {
    expect(
      view.queryByRole("form", { name: "Subscribe to a calendar" }),
    ).toBeNull();
  });
  expect(fake.ctx.route.path).toBe("/");
});

test("a late message waits for a dialog to close", async () => {
  const fake = household();
  fake.event = (path, init) => {
    if (path !== NEW || init?.method !== "POST") return undefined;
    throw new TypeError("Failed to fetch");
  };
  const view = fake.open();
  const form = within(await choose(view));
  await fill(form);
  const gate = hold();
  fake.hold = gate.promise;
  await submit(view);
  await pause();
  fake.ctx.navigate("/");
  await pause();
  fake.hold = undefined;
  await fireEvent.click(await view.findByRole("button", { name: "Calendars" }));
  await fireEvent.click(
    await view.findByRole("button", { name: "New calendar" }),
  );
  const dialog = await view.findByRole("dialog", { name: "New calendar" });
  gate.release();
  await pause(150);
  expect(view.container.textContent).not.toContain(
    "It is not clear whether the subscription worked. The calendar may already be there. Look at your calendars before you subscribe again.",
  );
  await fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
  await waitFor(() => {
    expect(
      view.getAllByRole("alert").map((alert) => alert.textContent),
    ).toContain(
      "It is not clear whether the subscription worked. The calendar may already be there. Look at your calendars before you subscribe again.",
    );
  });
});

test("an event read finishing behind a held link does not open a form", async () => {
  const fake = household();
  fake.days = [
    occurrence("Dinner", "2027-03-17T10:00:00", "2027-03-17T11:00:00", {
      calendar: own,
    }),
  ];
  fake.event = (path) =>
    path.includes(id)
      ? Response.json({
          etag: '"t"',
          calendar: own,
          event: {
            title: "Dinner",
            start: { date_time: "2027-03-17T10:00:00", time_zone: "UTC" },
            end: { date_time: "2027-03-17T11:00:00", time_zone: "UTC" },
          },
        })
      : undefined;
  const view = fake.open();
  const row = await view.findByRole("button", { name: /Dinner/ });
  const gate = hold();
  fake.holdReads = gate.promise;
  await fireEvent.click(row);
  await fireEvent.click(await view.findByRole("button", { name: "Calendars" }));
  await fireEvent.click(
    await view.findByRole("button", { name: "New calendar" }),
  );
  await view.findByRole("dialog", { name: "New calendar" });
  fake.ctx.navigate("/subscribe");
  await pause();
  fake.holdReads = undefined;
  gate.release();
  await pause(150);
  expect(view.queryByRole("dialog", { name: "New calendar" })).not.toBeNull();
  expect(view.queryByRole("form", { name: "New event" })).toBeNull();
  expect(fake.ctx.route.path).toBe("/subscribe");
});

test("says in every language that the calendar limit counts added calendars", async () => {
  const cases = [
    {
      locale: "en-GB",
      full: "You have added 20 calendars, which is the most that one person can add. A deleted one counts until it is gone for good.",
    },
    {
      locale: "de-DE",
      full: "Du hast 20 Kalender hinzugefügt. Mehr kann eine Person nicht hinzufügen. Ein gelöschter zählt mit, bis er endgültig weg ist.",
    },
    {
      locale: "de-x-formal",
      full: "Sie haben 20 Kalender hinzugefügt. Mehr kann eine Person nicht hinzufügen. Ein gelöschter zählt mit, bis er endgültig weg ist.",
    },
  ];
  for (const { locale, full } of cases) {
    await loadTexts(locale);
    expect(texts().subscription.subscribe.full).toBe(full);
    expect(texts().takeOver.full).toBe(full);
  }
});

const limited = () =>
  Response.json(
    {
      type: "urn:stube:problem:rate-limited",
      title: "Too many requests",
      status: 429,
    },
    {
      status: 429,
      headers: {
        "Content-Type": "application/problem+json",
        "Retry-After": "90",
      },
    },
  );

test("a limit after a lost answer and leaving says that the calendar may be there", async () => {
  const fake = household();
  let made = 0;
  fake.event = (path, init) => {
    if (path !== NEW || init?.method !== "POST") return undefined;
    if (++made === 1) throw new TypeError("Failed to fetch");
    return limited();
  };
  const view = fake.open();
  const form = within(await choose(view));
  await fill(form);
  await submit(view);
  await form.findByText(/Could not confirm the subscription/);
  const gate = hold();
  fake.hold = gate.promise;
  await fireEvent.click(view.getByRole("button", { name: "Try again" }));
  await pause();
  fake.ctx.navigate("/");
  await pause();
  fake.hold = undefined;
  gate.release();
  await waitFor(() => {
    expect(view.container.textContent).toContain(
      "It is not clear whether the subscription worked.",
    );
  });
  expect(view.container.textContent).toContain(
    "You can ask again in 2 minutes.",
  );
  expect(view.container.textContent).not.toContain("Nothing was added");
});

test("a lost answer is told once the page loads again", async () => {
  const fake = household();
  fake.event = (path, init) => {
    if (path !== NEW || init?.method !== "POST") return undefined;
    throw new TypeError("Failed to fetch");
  };
  const view = fake.open();
  await fill(within(await choose(view)));
  const gate = hold();
  fake.hold = gate.promise;
  await submit(view);
  await pause();
  fake.ctx.navigate("/");
  await pause();
  fake.calendarList = () => Fake.problem(503, "Away");
  fake.hold = undefined;
  gate.release();
  await pause(150);
  const unclear = "It is not clear whether the subscription worked.";
  expect(view.container.textContent).not.toContain(unclear);
  const reads = fake.asked.length;
  await pause(150);
  expect(fake.asked.length).toBe(reads);
  fake.calendarList = () => undefined;
  await fireEvent.click(await view.findByRole("button", { name: "Refresh" }));
  await waitFor(() => {
    expect(view.container.textContent).toContain(unclear);
  });
});

test("loads the days after success when they failed behind the form", async () => {
  const fake = household();
  fake.event = (path, init) =>
    path === NEW && init?.method === "POST" ? created() : undefined;
  const view = fake.open("en-GB", "/");
  await view.findByRole("button", { name: "Calendars" });
  await pause();
  const gate = hold();
  fake.holdReads = gate.promise;
  await fireEvent.click(view.getByRole("button", { name: /^Next/ }));
  const form = within(await choose(view));
  fake.denied = 503;
  fake.holdReads = undefined;
  gate.release();
  await pause(100);
  fake.denied = 0;
  await fill(form);
  await submit(view);
  await waitFor(() => {
    expect(view.container.textContent).toContain("Stube is reading “School”.");
  });
  expect(view.container.querySelector('.view[aria-busy="true"]')).toBeNull();
});

test("leaves the focus where the person moved while the page reloads", async () => {
  const fake = household();
  const view = fake.open("en-GB", "/");
  await choose(view);
  const gate = hold();
  fake.holdReads = gate.promise;
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  await pause();
  const next = view.getByRole("button", { name: /^Next/ });
  next.focus();
  fake.holdReads = undefined;
  gate.release();
  await pause(150);
  expect(document.activeElement).toBe(next);
});
