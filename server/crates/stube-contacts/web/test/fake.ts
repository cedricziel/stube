import "../../../../../web/packages/tokens/dist/tokens.css";
import { createTestContext } from "@stube/sdk/testing";
import { fireEvent, render, waitFor, within } from "@testing-library/svelte";
import axe from "axe-core";
import { expect } from "vitest";
import type { Address, Book, Card, Fields, Row, Schemas } from "../src/api.ts";
import { follows } from "../src/form.ts";
import Root from "../src/Root.svelte";

const none: Fields = {
  name: "",
  prefix: "",
  first_name: "",
  middle_name: "",
  last_name: "",
  suffix: "",
  phones: [],
  emails: [],
  addresses: [],
  birthday: null,
  company: null,
  job_title: null,
  notes: null,
  has_photo: false,
  extras: [],
  unreadable: [],
};
export const person = (fields: Partial<Fields>): Fields => ({
  ...none,
  ...fields,
});
export const entry = (value: string, label: string | null = null, id = 0) => ({
  id,
  value,
  label,
  readable: true,
});
export const place = (fields: Partial<Address>): Address => ({
  id: 0,
  label: null,
  po_box: "",
  extended: "",
  street: "",
  city: "",
  region: "",
  postal_code: "",
  country: "",
  readable: true,
  ...fields,
});
export const ada = person({
  name: "Dr. Ada Example",
  prefix: "Dr.",
  first_name: "Ada",
  last_name: "Example",
  phones: [
    entry("+1 (202) 555-0100", "mobile", 0),
    entry("+1 202 555 0101", "work", 1),
    entry("+1 202 555 0102", "Ski hut", 2),
  ],
  emails: [
    entry("ada@example.test", "Choir"),
    entry("work@example.test", "work", 1),
  ],
  addresses: [
    place({
      label: "home",
      street: "1 Example Street\nHouse B",
      city: "Springfield",
      region: "IL",
      postal_code: "62701",
      country: "USA",
    }),
  ],
  birthday: "--04-12",
  company: "Example Works",
  job_title: "Engineer",
  notes: "Likes tea, not coffee.\nCall after 6.",
  has_photo: true,
  extras: [{ kind: "website", label: null, value: "https://example.test/ada" }],
});
export const shop = person({
  name: "Corner shop",
  phones: [entry("+1 202 555 0110")],
});

export const problem = (
  status: number,
  title = "Refused",
  more: Record<string, unknown> = {},
) =>
  Response.json(
    { type: "urn:stube:problem:x", title, status, ...more },
    { status, headers: { "Content-Type": "application/problem+json" } },
  );

export const shared = "stube:contacts:book:0000";
export const own = "stube:contacts:book:1111";
export const added = "stube:contacts:added:2222";
/** The route of a contact in the shared book. */
export const route = (href: string, end = "") => `/contact/0000/${href}${end}`;

/** An address book, where what is left out is as in one that nobody shared. */
export type Shelf = Omit<Book, "can_change" | "seen_by"> &
  Partial<Pick<Book, "can_change" | "seen_by">>;

/** A kept contact, with what the fake puts back when it is restored. */
export type Kept = Schemas["ContactDeletion"] & { card?: Card };

/** The address books as the server keeps them. The keys are names, unique across both here. */
export class Fake {
  readonly cards = new Map<string, Card>();
  readonly requests: {
    method: string;
    url: string;
    body: unknown;
    key: string | null;
  }[] = [];
  books: Shelf[] = [
    { id: shared, kind: "shared", name: "Household", contacts: 0 },
    { id: own, kind: "private", name: "Private", contacts: 0 },
  ];
  /** The address books that can be restored. */
  readonly deleted: Shelf[] = [];
  /** The contacts and earlier versions that can be restored, by address book. */
  readonly deletions = new Map<string, Kept[]>();
  /** How many kept rows one page of the fake answers. */
  deletionPageSize = 50;
  /** Answers for the core, whose shares and members are none otherwise. */
  core?: (path: string, method: string, body: unknown) => Response | undefined;
  /** Answers the next requests in its place. */
  readonly next: (() => Response | Promise<Response>)[] = [];
  /** Every answer from now on. */
  refuses: number | undefined;
  /** What an `img` loads for the address of a picture. */
  pictures = (path: string) =>
    `data:image/svg+xml,<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9"/>#${path}`;
  private revisions = 0;
  readonly ctx;

  constructor(
    people: Record<string, Fields>,
    route = "/",
    locale?: string,
    timeZone?: string,
  ) {
    // Another person in a new browser, where nothing is hidden yet.
    localStorage.clear();
    for (const [href, contact] of Object.entries(people))
      this.put(href, contact);
    const context = createTestContext({
      route,
      ...(locale || timeZone
        ? {
            session: {
              ...(locale ? { locale } : {}),
              ...(timeZone ? { timeZone } : {}),
            },
          }
        : {}),
      module: { id: "contacts", version: "0" },
    });
    this.ctx = Object.create(context, {
      api: {
        value: {
          ...context.api,
          fetch: this.fetch,
          mediaUrl: (path: string) => this.pictures(path),
        },
      },
    }) as typeof context;
  }

  put(
    href: string,
    contact: Fields,
    book = this.cards.get(href)?.book ?? shared,
  ) {
    const revision = "r" + String(++this.revisions);
    const card = { book, href, revision, contact };
    this.cards.set(href, card);
    return card;
  }

  private listed = (book: Shelf): Book => ({
    can_change: true,
    seen_by: book.kind === "shared" ? "household" : "you",
    ...(book.kind === "added" && !book.can_take_over
      ? { owner: this.ctx.session.accountId ?? "" }
      : {}),
    ...book,
  });

  row({ book, href, revision, contact }: Card): Row {
    const { name, phones, emails, company, has_photo } = contact;
    const numbers = phones.map((phone) => phone.value);
    return {
      book,
      href,
      revision,
      name,
      sort_name: name.replace(contact.prefix, "").trim() || name,
      phone: numbers[0] ?? null,
      phones: numbers,
      emails: emails.map((email) => email.value),
      company,
      has_photo,
    };
  }

  fetch = async (path: string, init: RequestInit = {}) => {
    const url = new URL(path, "http://stube.test");
    const method = init.method ?? "GET";
    if (method === "GET" && url.pathname.endsWith("/books") && !this.refuses)
      return Response.json({
        items: (url.searchParams.has("deleted")
          ? this.deleted
          : this.books
        ).map(this.listed),
      });
    const body =
      typeof init.body === "string"
        ? (JSON.parse(init.body) as unknown)
        : (init.body ?? null);
    if (url.pathname.startsWith("/api/v1/"))
      return (
        this.core?.(path, method, body) ??
        Response.json({ items: [], next_cursor: null })
      );
    const key = new Headers(init.headers).get("Idempotency-Key");
    this.requests.push({ method, url: path, body, key });
    init.signal?.throwIfAborted();
    const answer = this.next.shift();
    if (answer) return answer();
    if (this.refuses) return problem(this.refuses);
    const kept =
      /^\/api\/contacts\/v1\/books\/([^/]+)\/deletions(?:\/([^/]+)\/restore)?$/.exec(
        url.pathname,
      );
    if (kept)
      return this.kept(method, kept[1] ?? "", kept[2], url.searchParams);
    const place = /\/books(?:\/([^/]+))?(\/restore|\/take-over)?$/.exec(
      url.pathname,
    );
    if (place) return this.changeBook(method, place[1], body, place[2]);
    const name = decodeURIComponent(
      url.pathname.replace(/^\/api\/contacts\/v1\/cards\/?/, ""),
    );
    const book = url.searchParams.get("book") ?? shared;
    if (name.endsWith("/move"))
      return this.move(name.slice(0, -"/move".length), book, body);
    const id = /^stube:contacts:card:(.+)$/.exec(name)?.[1];
    if (method === "GET" && id && !url.searchParams.has("book")) {
      const card = this.cards.get(id + ".vcf");
      return card ? Response.json(card) : problem(404, "Not found");
    }
    if (method === "GET" && name) {
      const card = this.cards.get(name);
      return card?.book === book
        ? Response.json(card)
        : problem(404, "Not found");
    }
    if (method === "GET") return this.list(url.searchParams);
    return this.write(
      method,
      name,
      body as Record<string, unknown> | null,
      new Headers(init.headers).get("If-Match"),
    );
  };

  private kept(
    method: string,
    id: string,
    deletion: string | undefined,
    query: URLSearchParams,
  ) {
    const book = this.books.find((one) => one.id.endsWith(":" + id));
    if (!book) return problem(404);
    if (book.can_change === false) return problem(403);
    const list = this.deletions.get(book.id) ?? [];
    if (deletion) {
      if (method !== "POST") return problem(404);
      const at = list.findIndex((row) => row.id === deletion);
      if (at < 0) return problem(404);
      const [row] = list.splice(at, 1);
      this.deletions.set(book.id, list);
      if (row?.card) this.cards.set(row.card.href, row.card);
      return Response.json(row?.card ?? {});
    }
    if (method !== "GET") return problem(404);
    const from = Number(query.get("cursor") ?? 0);
    const limit = Math.min(
      Number(query.get("limit") ?? 50),
      this.deletionPageSize,
    );
    const end = from + limit;
    const items = list.slice(from, end).map((row) => ({
      id: row.id,
      name: row.name,
      reason: row.reason,
      kept_at: row.kept_at,
      restorable_until: row.restorable_until,
    }));
    return Response.json({
      items,
      next_cursor: end < list.length ? String(end) : null,
    });
  }

  private changeBook(
    method: string,
    id: string | undefined,
    body: unknown,
    step?: string,
  ) {
    const { name } = (body ?? {}) as { name: string };
    const at = (books: Shelf[]) =>
      books.findIndex((book) => book.id.endsWith(":" + String(id)));
    if (method === "DELETE") {
      const [book] = this.books.splice(at(this.books), 1);
      if (!book) return problem(404);
      this.deleted.push({ ...book, restorable_until: "2027-01-28T10:00:00Z" });
      return new Response(null, { status: 204 });
    }
    if (step === "/take-over") {
      const book = this.books[at(this.books)];
      if (!book) return problem(404);
      book.owner = this.ctx.session.accountId ?? "";
      delete book.can_take_over;
      return Response.json(this.listed(book));
    }
    if (method === "POST") {
      const [back] = id ? this.deleted.splice(at(this.deleted), 1) : [];
      if (id && !back) return problem(404);
      const book: Shelf = back
        ? {
            id: back.id,
            kind: back.kind,
            name: back.name,
            contacts: back.contacts,
          }
        : { id: added, kind: "added", name, contacts: 0 };
      this.books.push(book);
      return Response.json(this.listed(book), { status: id ? 200 : 201 });
    }
    const book = this.books[at(this.books)];
    if (!book) return problem(404);
    book.name = name;
    return Response.json(this.listed(book));
  }

  private move(name: string, from: string, body: unknown) {
    const card = this.cards.get(name);
    if (card?.book !== from) return problem(404);
    const { to } = body as { to: string };
    if ([...this.cards.values()].some(({ href }) => href === "same.vcf"))
      return problem(409);
    this.cards.delete(name);
    const { book, href, revision } = this.put("moved.vcf", card.contact, to);
    return Response.json({ book, href, revision });
  }

  private list(query: URLSearchParams) {
    const book = query.get("book") ?? shared;
    const q = (query.get("q") ?? "").toLowerCase();
    const from = Number(query.get("cursor") ?? 0);
    const to = from + Number(query.get("limit"));
    const found = [...this.cards.values()]
      .filter((card) =>
        book === "all"
          ? !this.deleted.some(({ id }) => id === card.book)
          : card.book === book,
      )
      .map((card) => this.row(card))
      .filter((row) => JSON.stringify(row).toLowerCase().includes(q))
      .sort((a, b) => a.sort_name.localeCompare(b.sort_name));
    return Response.json({
      items: found.slice(from, to),
      next_cursor: to < found.length ? String(to) : null,
    });
  }

  private write(
    method: string,
    name: string,
    body: Record<string, unknown> | null,
    expected: string | null,
  ) {
    const card = this.cards.get(name);
    if (method !== "POST" && !card) return problem(404);
    if (card && expected !== JSON.stringify(card.revision)) return problem(412);
    if (method === "DELETE") {
      this.cards.delete(name);
      return new Response(null, { status: 204 });
    }
    const old = card?.contact ?? none;
    const list = <T extends { id: number }>(key: string, olds: T[], blank: T) =>
      (body?.[key] as Partial<T>[] | undefined)?.map((row, id) => {
        const { label } = row as { label?: string };
        return {
          ...(olds.find((entry) => entry.id === row.id) ?? blank),
          ...row,
          ...(label === "" ? { label: null } : {}),
          id,
        };
      }) ?? olds;
    const contact: Fields = {
      ...old,
      ...body,
      phones: list("phones", old.phones, entry("")),
      emails: list("emails", old.emails, entry("")),
      addresses: list("addresses", old.addresses, place({})),
    };
    if (typeof body?.["photo"] === "string")
      contact.has_photo = body["photo"] !== "";
    // As the server does for a name that is made of its parts.
    if (body?.["name"] === undefined && (!card || follows(old)))
      contact.name =
        [contact.prefix, contact.first_name, contact.last_name]
          .filter(Boolean)
          .join(" ") ||
        (contact.company ?? "");
    const { book, ...fields } = contact as Fields & { book?: string };
    const saved = card
      ? this.put(name, contact)
      : this.put("new.vcf", fields, book);
    return card
      ? Response.json(saved)
      : Response.json(this.row(saved), { status: 201 });
  }

  sent = (method: string) => this.requests.filter((r) => r.method === method);
}

export function show(fake: Fake, width = 360) {
  const target = document.createElement("div");
  target.style.cssText = `inline-size:${String(width)}px;block-size:700px`;
  document.body.append(target);
  const { container } = render(Root, { target, props: { ctx: fake.ctx } });
  const view = within(container);
  return {
    container,
    view,
    /** Presses the control with this name. */
    press: async (name: string | RegExp) => {
      const button = await view.findByRole<HTMLButtonElement>("button", {
        name,
      });
      await waitFor(() => {
        expect(button.disabled).toBe(false);
      });
      await fireEvent.click(button);
    },
    menu: async (name: string) => {
      await fireEvent.click(
        await view.findByRole("button", { name: "More actions" }),
      );
      await fireEvent.click(await view.findByRole("menuitem", { name }));
    },
    /** Deletes the open contact, which its page keeps under its actions. */
    remove: async () => {
      const actions = await view.findByRole("button", {
        name: /^(Actions for|Aktionen für)/,
      });
      // A real press puts the focus there, which the question gives back.
      actions.focus();
      await fireEvent.click(actions);
      await fireEvent.click(
        await view.findByRole("menuitem", { name: /^(Delete|Löschen)$/ }),
      );
    },
    choose: async (name: string | RegExp) =>
      fireEvent.click(await view.findByRole("option", { name })),
    type: async (label: string | RegExp, value: string) =>
      fireEvent.input(await view.findByLabelText(label), { target: { value } }),
    /** The controls of one entry in the form, such as "Number 2". */
    row: async (name: string) => {
      const row = within(await view.findByRole("group", { name }));
      return {
        type: (label: string, value: string) =>
          fireEvent.input(row.getByLabelText(label), { target: { value } }),
        pick: async (label: string, option: string) => {
          await fireEvent.click(row.getByRole("combobox", { name: label }));
          await fireEvent.click(row.getByRole("option", { name: option }));
        },
        value: (label: string) =>
          row.getByLabelText<HTMLInputElement>(label).value,
      };
    },
    value: (label: string) =>
      view.getByLabelText<HTMLInputElement>(label).value,
  };
}

/** No accessibility problem, and nothing wider than the window. */
export async function sound(container: HTMLElement) {
  // A button that changes its colors has too little contrast on the way.
  await Promise.all(document.getAnimations().map(({ finished }) => finished));
  expect((await axe.run(container)).violations.map((v) => v.id)).toEqual([]);
  expect(container.scrollWidth).toBeLessThanOrEqual(container.clientWidth);
}
