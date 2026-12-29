<script lang="ts">
  import { onMount, tick } from "svelte";
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import {
    Button,
    Checkbox,
    EmptyState,
    itemMenu,
    Menu,
    MenuButton,
    ProblemView,
    Spinner,
    TextField,
    type MenuItem,
    type Point,
  } from "@stube/ui";
  import {
    base,
    books,
    denied,
    isId,
    names,
    photoOf,
    problemOf,
    read,
    request,
    signedOut,
    type Book,
    type Card,
    type Outcome,
    type Ref,
    type Row,
  } from "./api.ts";
  import Contact from "./Contact.svelte";
  import ContactForm from "./ContactForm.svelte";
  import Delete from "./Delete.svelte";
  import type { Result } from "./form.ts";
  import Import from "./Import.svelte";
  import List from "./List.svelte";
  import Move from "./Move.svelte";
  import { saveBook } from "./save.ts";

  let { ctx }: { ctx: ModuleContext } = $props();
  const CONTACT = "/contact/";
  const NEW = "/new";
  const EDIT = "/edit";
  const IMPORT = "/import";
  const PAGE = 200;
  const BOOK = "stube:contacts:book:";

  let rows = $state.raw<Row[]>();
  let cursor = $state.raw<string | null>(null);
  /** The address books that this person can use. */
  let places = $state.raw<Book[]>();
  const own = $derived(places?.find(({ kind }) => kind === "private")?.id);
  /** The books that the person does not want to see now. */
  let hidden = $state.raw<Book["kind"][]>([]);
  const visible = $derived(
    places?.filter(({ kind }) => !hidden.includes(kind)),
  );
  let query = $state("");
  /** The search that `rows` answers. */
  let shown = $state("");
  let problem = $state.raw<ProblemError>();
  let notice = $state("");
  /** The contact that the route names. */
  let selected = $state.raw<Ref>();
  /** The contact that a link by its ID led to. */
  let linked = $state.raw<Ref>();
  /** A link from before there were private books names only the contact. */
  const marked = $derived(
    selected && isId(selected.href)
      ? linked
      : selected && {
          book: places?.find(({ kind }) => kind === "shared")?.id,
          ...selected,
        },
  );
  /** The form is open on its own route, for a new contact, for this one or for a file. */
  let form = $state.raw<{ card?: Card; route: string }>();
  let view = $state<{ mayLeave: () => Promise<boolean> }>();
  /** Asked again after a wait, in which it may have opened or closed. */
  const isOpen = () => form !== undefined;
  /** The route behind the form. */
  let home = "/";
  /** A load behind the form found that the sign-in ended. */
  let out = $state(false);
  /** The question that is open: whether to delete this contact, or to move it there. */
  let asking = $state.raw<{ card: Card; to?: Book }>();
  /** The answer was yes, and the server has not confirmed it yet. */
  let sending = $state(false);
  /** The contact or the address book whose menu is open, and where. */
  let asked = $state.raw<{ of: Row | Book; at: Point }>();
  const menuId = $props.id();
  /** Puts the person on the contact after its form closed. */
  let returned = $state(false);
  /** Reads the open contact again when it changes. */
  let version = $state(0);
  let width = $state(0);
  let root = $state<HTMLElement>();
  let generation = 0;
  let loading = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const beside = $derived(width >= 720);

  /** Everything that a person without access must not see any more. */
  function clear() {
    generation++;
    clearTimeout(timer);
    rows = undefined;
    places = undefined;
    hidden = [];
    cursor = null;
    query = "";
    shown = "";
    notice = "";
    asking = undefined;
    asked = undefined;
    if (form) void leaveForm();
    selected = undefined;
  }

  async function page(q: string, after: string | null) {
    const [only, ...others] = visible ?? [];
    const query = new URLSearchParams({
      book: only && !others.length ? only.id : "all",
      limit: String(PAGE),
      ...(q ? { q } : {}),
      ...(after ? { cursor: after } : {}),
    });
    const answer = await request(ctx, base + "?" + query.toString());
    return (await answer.json()) as {
      items: Row[];
      next_cursor: string | null;
    };
  }

  /** Reads the list as far as it was read. What is shown stays until the answer. */
  async function refresh() {
    if (ctx.signal.aborted) return;
    clearTimeout(timer);
    const current = ++generation;
    const q = query.trim();
    const wanted = q === shown ? (rows?.length ?? 0) : 0;
    problem = undefined;
    loading = true;
    version++;
    try {
      const mine = books(ctx);
      // The list may fail first. Then nobody waits for this one.
      mine.catch(() => undefined);
      const found: Row[] = [];
      let after: string | null = null;
      // With every book hidden there is nothing to ask for.
      while (visible?.length !== 0) {
        const next = await page(q, after);
        if (current !== generation) return;
        found.push(...next.items);
        after = next.next_cursor;
        if (!after || found.length >= wanted) break;
      }
      const all = await mine;
      if (current !== generation) return;
      places = all;
      rows = found;
      cursor = after;
      shown = q;
    } catch (error) {
      fail(error, current);
    } finally {
      if (current === generation) loading = false;
    }
  }

  function fail(error: unknown, current: number) {
    if (current !== generation || ctx.signal.aborted) return;
    const status = error instanceof ProblemError ? error.status : 0;
    // What was typed outlives a lost connection. The list loads again afterwards.
    if (form && (signedOut(error) || ![403, 404].includes(status))) {
      out = signedOut(error);
      return;
    }
    clear();
    problem = problemOf(error, "Could not load contacts");
  }

  async function more() {
    if (!cursor || loading) return;
    const current = generation;
    loading = true;
    try {
      const next = await page(shown, cursor);
      if (current !== generation) return;
      rows = [...(rows ?? []), ...next.items];
      cursor = next.next_cursor;
    } catch (error) {
      fail(error, current);
    } finally {
      if (current === generation) loading = false;
    }
  }

  function search() {
    clearTimeout(timer);
    timer = setTimeout(() => void refresh(), 200);
  }

  /** The route of a contact. */
  const routeOf = ({ book, href }: Ref) =>
    CONTACT +
    (book ? book.slice(BOOK.length) + "/" : "") +
    encodeURIComponent(href);

  /** The route says which contact is open, so that Back and a link lead there. */
  function follow(path: string) {
    // A form that was open before a reload, or that Forward leads to, is empty now.
    const edits = path.startsWith(CONTACT) && path.endsWith(EDIT);
    if (path === NEW || path === IMPORT || edits) {
      const behind = edits ? path.slice(0, -EDIT.length) : "/";
      ctx.navigate(behind, { replace: true });
      path = behind;
    }
    const parts = path.startsWith(CONTACT)
      ? path.slice(CONTACT.length).split("/")
      : [];
    const name = parts.at(-1);
    linked = undefined;
    try {
      selected = name
        ? {
            href: decodeURIComponent(name),
            ...(parts.length > 1 ? { book: BOOK + (parts[0] ?? "") } : {}),
          }
        : undefined;
    } catch {
      selected = undefined;
    }
  }

  async function open(contact: Ref, moved = false) {
    // In a narrow window the contact replaces the list, so an arrow key only moves.
    if (moved && !beside) return;
    const route = routeOf(contact);
    if (!(await closeForm()) || (marked && route === routeOf(marked))) return;
    notice = "";
    returned = false;
    ctx.navigate(route, {
      // Beside the list, Back leaves the app instead of going through every contact.
      replace: beside && selected !== undefined,
    });
    follow(ctx.route.path);
  }

  async function back() {
    selected = undefined;
    // The host takes a replacing navigation to the route before as a step back.
    ctx.navigate("/", { replace: true });
    await tick();
    root?.querySelector<HTMLElement>("[role=listbox]")?.focus();
  }

  function refuse(refusal: ProblemError) {
    if (denied(refusal)) {
      clear();
      problem = refusal;
      return;
    }
    notice = "This contact is not in the address book any more.";
    void back();
    void refresh();
  }

  async function openForm(card?: Card, empty = NEW) {
    if (!(await closeForm())) return;
    notice = "";
    home = ctx.route.path;
    out = false;
    const route = card ? routeOf(card) + EDIT : empty;
    form = card ? { card, route } : { route };
    ctx.navigate(route);
  }

  const isShown = (contact: Ref) =>
    marked !== undefined && routeOf(marked) === routeOf(contact);

  /** Does it with the contact as it is now. The list only knows a part of it. */
  async function act(contact: Ref, then: (card: Card) => void) {
    if (!(await closeForm())) return;
    try {
      const card = await read(ctx, contact);
      if (!ctx.signal.aborted) then(card);
    } catch (error) {
      if (ctx.signal.aborted) return;
      const refusal = problemOf(error, "Could not load this contact");
      if (denied(error) || (refusal.status === 404 && isShown(contact)))
        refuse(refusal);
      else if (refusal.status === 404) {
        notice = "This contact is not in the address book any more.";
        void refresh();
      } else ctx.toast(refusal.title, { kind: "error" });
    }
  }

  /** What can be done with a contact: its page and its menu draw the same. */
  function actionsOf(contact: Ref, card?: Card): MenuItem[] {
    const on = (then: (card: Card) => void) => () => {
      if (card) then(card);
      else void act(contact, then);
    };
    const to = places?.find(({ id }) => id !== contact.book);
    return [
      { id: "edit", label: "Edit", onselect: on((card) => void openForm(card)) },
      ...(to
        ? [
            {
              id: "move",
              label: `Move to ${names[to.kind]}`,
              onselect: on((card) => (asking = { card, to })),
            },
          ]
        : []),
      {
        id: "delete",
        label: "Delete",
        danger: true,
        onselect: on((card) => (asking = { card })),
      },
    ];
  }

  function setShown(kind: Book["kind"], show: boolean) {
    hidden = show
      ? hidden.filter((other) => other !== kind)
      : [...hidden, kind];
    void refresh();
  }
  const saveOf = (place: Book): MenuItem => ({
    id: "save-" + place.kind,
    label: `Save ${names[place.kind]} as a file`,
    onselect: () => void saveBook(ctx, place),
  });

  const menuItems = $derived.by((): MenuItem[] => {
    const of = asked?.of;
    if (!of) return [];
    if ("href" in of)
      return [
        {
          id: "open",
          label: "Open",
          hint: "Enter",
          onselect: () => void open(of),
        },
        ...actionsOf(of),
      ];
    const off = hidden.includes(of.kind);
    return [
      {
        id: "show",
        label: off ? "Show" : "Hide",
        onselect: () => {
          setShown(of.kind, off);
        },
      },
      saveOf(of),
    ];
  });
  const menuName = $derived(
    asked && ("href" in asked.of ? asked.of.name : names[asked.of.kind]),
  );

  /**
   * The form listens for Back until it is gone from the page. The host takes the route behind it
   * as a step back.
   */
  async function leaveForm(to = home) {
    const route = form?.route;
    form = undefined;
    await tick();
    if (ctx.signal.aborted || isOpen()) return;
    if (ctx.route.path === route) ctx.navigate(to, { replace: true });
    else follow(ctx.route.path);
  }

  /** Whether another view may open. What was typed is only dropped when the person says so. */
  async function closeForm() {
    if (!form || !view) return true;
    if (!(await view.mayLeave())) return false;
    if (isOpen()) await leaveForm();
    return !ctx.signal.aborted;
  }

  async function closed(result: Result, about?: Ref | ProblemError) {
    const changed = form?.card;
    if (about instanceof ProblemError) {
      clear();
      problem = about;
      return;
    }
    returned = true;
    // A contact that does not match the search would not be in the list.
    if (result === "imported" || (about && !changed)) {
      query = "";
      hidden = [];
    }
    // One that is gone is read once more behind the form, which then leads back to the list.
    await leaveForm(about && routeOf(about));
    if (result !== "closed") void refresh();
    if (result === "saved") ctx.toast("Contact saved");
    if (selected !== undefined) return;
    await tick();
    root
      ?.querySelector<HTMLElement>(
        changed ? "[role=listbox]" : "[data-new] button",
      )
      ?.focus();
  }

  async function answered(outcome: Outcome) {
    const to = asking?.to;
    // A menu also asks about a contact that is not the open one, which then stays.
    const here = asking !== undefined && isShown(asking.card);
    asking = undefined;
    if (ctx.signal.aborted || outcome.result === "cancelled") return;
    if (outcome.result === "denied") {
      clear();
      problem = outcome.problem;
      return;
    }
    if (outcome.result === "changed") {
      notice = `Someone else changed this contact in the meantime, so it was not ${to ? "moved" : "deleted"}. ${here ? "This is the newer version." : "Look at it before you try again."}`;
      void refresh();
      return;
    }
    if (!to) {
      void refresh();
      if (here) await back();
      ctx.toast("Contact deleted");
      return;
    }
    if (outcome.result === "gone") {
      void refresh();
      if (here) await back();
      notice = "This contact or its new address book is not there any more.";
      return;
    }
    const moved = (await outcome.answer.json()) as Ref;
    // What a person just put somewhere is never hidden from them.
    hidden = [];
    if (here) {
      returned = true;
      ctx.navigate(routeOf(moved), { replace: true });
      follow(ctx.route.path);
    }
    void refresh();
    ctx.toast(`Contact moved to ${names[to.kind]}`);
  }

  /** Who sees what is in the list. */
  const seen = $derived(
    !visible?.some(({ kind }) => kind === "private")
      ? "Everyone in your household except guests sees these contacts."
      : visible.length === 1
        ? "Only you see these contacts in Stube."
        : beside
          ? "Only you see the contacts marked Private. Everyone in your household except guests sees the others."
          : "Only you see contacts marked Private.",
  );

  /** Settings owns app passwords, so this window never handles one. */
  function connectPhone() {
    ctx
      .openModule("system:settings", "/app-passwords?connect=contacts")
      .catch((error: unknown) => {
        // The host already told the person about its window limit.
        if ((error as Error).name === "QuotaExceededError") return;
        ctx.toast(
          "Open Settings on the web and choose App passwords and tokens.",
          { kind: "error" },
        );
      });
  }

  onMount(() => {
    function end() {
      clear();
      problem = undefined;
    }
    ctx.signal.addEventListener("abort", end);
    let focused = ctx.window.focused;
    const offs = [
      ctx.window.onStateChange((win) => {
        if (!focused && win.focused && !form) void refresh();
        focused = win.focused;
      }),
      ctx.onRouteChange(({ path }) => {
        // The form decides itself, because it may have to ask first.
        if (form) return;
        if (asking && selected && path !== routeOf(selected)) {
          // Back closes the question first, as Escape does. It never hides a running answer.
          if (!sending) asking = undefined;
          ctx.navigate(routeOf(selected));
          return;
        }
        follow(path);
      }),
    ];
    follow(ctx.route.path);
    void refresh();
    return () => {
      for (const off of offs) off();
      ctx.signal.removeEventListener("abort", end);
      end();
    };
  });
</script>

<svelte:document
  onvisibilitychange={() => {
    if (!document.hidden && !form) void refresh();
  }}
/>
<section
  bind:this={root}
  bind:clientWidth={width}
  aria-label="Contacts"
>
  {#if problem}
    <ProblemView {problem} onretry={() => void refresh()} />
  {:else}
    <div class="panes" class:open={form ?? selected} class:beside>
      <div class="people">
        <header>
          <h2>Contacts</h2>
          <span data-new>
            <Button
              variant="primary"
              disabled={!places}
              onclick={() => void openForm()}
            >
              New contact
            </Button>
          </span>
          <MenuButton
            label="More actions"
            icon="more"
            items={[
              {
                id: "connect",
                label: "Connect a phone",
                onselect: connectPhone,
              },
              {
                id: "import",
                label: "Import contacts",
                disabled: !places,
                onselect: () => void openForm(undefined, IMPORT),
              },
              ...(places ?? []).map(saveOf),
              {
                id: "refresh",
                label: "Refresh",
                onselect: () => void refresh(),
              },
            ]}
          />
        </header>
        {#if notice && (beside || selected === undefined)}
          <p role="status">{notice}</p>
        {/if}
        <TextField
          type="search"
          label="Find by name, number, email or company"
          maxlength={200}
          autocomplete="off"
          bind:value={query}
          oninput={search}
        />
        {#if places && places.length > 1}
          <div
            class="books"
            role="group"
            aria-label="Address books to show"
            use:itemMenu={{
              items: "[data-book]",
              ask: (item, at) => {
                const of = places?.find(
                  ({ kind }) => kind === item.getAttribute("data-book"),
                );
                if (of) asked = { of, at };
                return of !== undefined;
              },
            }}
          >
            {#each places as { id, kind } (id)}
              <span data-book={kind}>
                <Checkbox
                  label={names[kind]}
                  bind:checked={
                    () => !hidden.includes(kind),
                    (show) => {
                      setShown(kind, show);
                    }
                  }
                />
              </span>
            {/each}
          </div>
        {/if}
        {#if !rows}
          <Spinner label="Loading contacts" />
        {:else if rows.length}
          <List
            {rows}
            {own}
            selected={form && !form.card ? undefined : marked}
            letters={shown === ""}
            photo={(row: Row) => photoOf(ctx, row)}
            open={(contact: Ref, moved?: boolean) => void open(contact, moved)}
            more={() => void more()}
            menu={(of: Row, at: Point) => {
              asked = { of, at };
              return true;
            }}
          />
          <p class="hint" role="status">
            {shown
              ? `${String(rows.length)}${cursor ? "+" : ""} found`
              : seen}
          </p>
        {:else if !visible?.length}
          <EmptyState icon="contacts" title="No address book is chosen" />
        {:else if shown}
          <EmptyState
            icon="search"
            title="No matching contacts"
            description={`Nobody here has “${shown}” in their name, numbers, emails or company.`}
          />
        {:else}
          <EmptyState
            icon="contacts"
            title="No contacts yet"
            description="Add someone, import a file from another address book, or connect a phone."
          >
            {#snippet actions()}
              <Button onclick={() => void openForm(undefined, IMPORT)}>
                Import contacts
              </Button>
              <Button onclick={connectPhone}>Connect a phone</Button>
            {/snippet}
          </EmptyState>
        {/if}
      </div>
      <div class="person" data-beside={beside || undefined}>
        {#if form?.route === IMPORT}
          <Import
            bind:this={view}
            {ctx}
            places={places ?? []}
            route={IMPORT}
            done={(result: Result, about?: ProblemError) =>
              void closed(result, about)}
          />
        {:else if form}
          {#key form}
            <ContactForm
              bind:this={view}
              {ctx}
              card={form.card}
              places={places ?? []}
              route={form.route}
              lost={out}
              done={(result: Result, about?: Ref | ProblemError) =>
                void closed(result, about)}
            />
          {/key}
        {:else if selected !== undefined}
          {#if notice && !beside}<p role="status">{notice}</p>{/if}
          {#key routeOf(selected)}
            <Contact
              {ctx}
              shown={selected}
              places={places ?? []}
              {version}
              {returned}
              back={() => void back()}
              refused={refuse}
              move={(card: Card) =>
                actionsOf(card, card).find(({ id }) => id === "move")}
              opened={({ book, href }: Card) => (linked = { book, href })}
            >
              {#snippet actions(card: Card)}
                {#each actionsOf(card, card).reverse() as action (action.id)}
                  {#if action.id !== "move"}
                    <Button
                      variant={action.danger ? "quiet" : "secondary"}
                      onclick={action.onselect}
                    >
                      {action.label}
                    </Button>
                  {/if}
                {/each}
              {/snippet}
            </Contact>
          {/key}
        {:else if rows?.length}
          <EmptyState icon="user" title="Choose a contact" />
        {/if}
      </div>
    </div>
  {/if}
  <Menu
    id="{menuId}-item"
    label="Actions for {menuName ?? ''}"
    items={menuItems}
    at={asked?.at ?? null}
    ontoggle={(opened: boolean) => {
      if (!opened) asked = undefined;
    }}
  />
  {#if asking?.to}
    <Move
      {ctx}
      card={asking.card}
      to={asking.to}
      bind:busy={sending}
      done={(outcome: Outcome) => void answered(outcome)}
    />
  {:else if asking}
    <Delete
      {ctx}
      card={asking.card}
      own={asking.card.book === own}
      bind:busy={sending}
      done={(outcome: Outcome) => void answered(outcome)}
    />
  {/if}
</section>

<style>
  section {
    box-sizing: border-box;
    block-size: 100%;
    overflow: hidden;
    color: var(--ink);
    background: var(--surface);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
  }
  .panes {
    block-size: 100%;
  }
  .books {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-4);
  }
  .people,
  .person {
    box-sizing: border-box;
    min-inline-size: 0;
    block-size: 100%;
    padding: var(--space-4);
  }
  .people {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }
  /* Large text needs more room than a phone has above the list. */
  .people {
    overflow: hidden auto;
  }
  .person {
    container: person / inline-size;
    overflow: auto;
    /* Keeps the field with the focus above the buttons of the form. */
    scroll-padding-block-end: 5rem;
  }
  .panes:not(.beside, .open) .person,
  .panes.open:not(.beside) .people {
    display: none;
  }
  .beside {
    display: grid;
    grid-template-columns: 22rem minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr);
  }
  .beside .people {
    border-inline-end: 1px solid var(--line);
    background: var(--surface-sunken);
  }
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }
  h2,
  p {
    margin: 0;
  }
  h2 {
    flex: 1;
    font: var(--type-title);
    letter-spacing: var(--type-title-tracking);
  }
  .hint {
    color: var(--ink-muted);
    font: var(--type-meta);
  }
</style>
