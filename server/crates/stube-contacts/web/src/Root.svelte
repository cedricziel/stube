<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import {
    Button,
    Dialog,
    EmptyState,
    formAboveKeyboard,
    itemMenu,
    listMembers,
    Menu,
    MenuButton,
    ProblemView,
    provideUiTexts,
    ShareDialog,
    sharesWithMe,
    Spinner,
    TextField,
    textGrowth,
    type MenuItem,
    type Point,
    type UiTexts,
  } from "@stube/ui";
  import {
    bookOf,
    books,
    clientOf,
    denied,
    isId,
    isMine,
    nameOf,
    ofOther,
    partOf,
    photoOf,
    problemOf,
    read,
    signedOut,
    within,
    withPeople,
    type Book,
    type Card,
    type Outcome,
    type RecentOutcome,
    type Ref,
    type Row,
  } from "./api.ts";
  import Books from "./Books.svelte";
  import Choose from "./Choose.svelte";
  import Contact from "./Contact.svelte";
  import ContactForm from "./ContactForm.svelte";
  import Delete from "./Delete.svelte";
  import DeleteBook from "./DeleteBook.svelte";
  import Deleted from "./Deleted.svelte";
  import type { Result } from "./form.ts";
  import { keepHidden, lastHidden } from "./hiding.ts";
  import Import from "./Import.svelte";
  import LeaveBook from "./LeaveBook.svelte";
  import List from "./List.svelte";
  import Move from "./Move.svelte";
  import Naming from "./Naming.svelte";
  import Recent from "./Recent.svelte";
  import { saveBook } from "./save.ts";
  import TakeOver from "./TakeOver.svelte";
  import { texts } from "./texts/index.ts";

  let {
    ctx,
    uiTexts,
  }: {
    ctx: ModuleContext;
    /** The texts of the shared components, unless they are in English. */
    uiTexts?: UiTexts | undefined;
  } = $props();
  untrack(() => {
    if (uiTexts) provideUiTexts(uiTexts);
  });
  const t = texts();
  const CONTACT = "/contact/";
  const NEW = "/new";
  const EDIT = "/edit";
  const IMPORT = "/import";
  const PAGE = 200;

  let rows = $state.raw<Row[]>();
  let cursor = $state.raw<string | null>(null);
  /** The address books that this person can use, as the server lists them. */
  let listed = $state.raw<Book[]>();
  /** The people of the household, once a book is about more than this person. */
  let names = $state.raw<ReadonlyMap<string, string>>(new Map());
  /** The shares that name this person, by address book. */
  let shares = $state.raw<ReadonlyMap<string, string>>(new Map());
  const places = $derived(
    listed?.map((book) => withPeople(book, names, shares)),
  );
  /** Those that a contact can go into. */
  const writable = $derived(places?.filter(({ can_change }) => can_change));
  /** Two fit above the list. More open in a window of their own. */
  const many = $derived(places !== undefined && places.length > 2);
  /** A guest has no part in the household's book, and adds none. */
  const member = $derived(
    places?.some(({ kind }) => kind === "shared") ?? false,
  );
  /** The IDs of the books that the person does not want to see. */
  let hidden = $state.raw<string[]>(untrack(() => lastHidden(ctx.session)));
  const visible = $derived(places?.filter(({ id }) => !hidden.includes(id)));
  /** The window with all address books is open. */
  let choosing = $state(false);
  /** The address book whose deleted contacts are shown. */
  let recent = $state.raw<Book>();
  /** The address book that gets a name: a new one, or this. */
  let naming = $state.raw<{ book?: Book }>();
  let deleting = $state.raw<Book>();
  let sharing = $state.raw<Book>();
  let leaving = $state.raw<Book>();
  let taking = $state.raw<Book>();
  let restoring = $state(false);
  let query = $state("");
  /** The search that `rows` answers. */
  let shown = $state("");
  let problem = $state.raw<ProblemError>();
  let notice = $state("");
  /** The contact that `notice` says is gone. */
  let missing: Ref | undefined;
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
  /** A contact that is about to move, while the person chooses where to. */
  let moving = $state.raw<{ card: Card; to: string }>();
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
  const beside = $derived(width >= 720 * textGrowth());

  /** Everything that a person without access must not see any more. */
  function clear() {
    generation++;
    clearTimeout(timer);
    rows = undefined;
    listed = undefined;
    names = new Map();
    shares = new Map();
    cursor = null;
    query = "";
    shown = "";
    notice = "";
    asking = undefined;
    moving = undefined;
    asked = undefined;
    choosing = false;
    recent = undefined;
    naming = undefined;
    deleting = undefined;
    sharing = undefined;
    leaving = undefined;
    taking = undefined;
    restoring = false;
    if (form) void leaveForm();
    selected = undefined;
  }

  /** The next contacts that are not hidden, if there are any and nothing newer is asked for. */
  async function page(q: string, after: string | null) {
    const current = generation;
    for (;;) {
      const next = await part(q, after);
      const items = next.items.filter(({ book }) => !hidden.includes(book));
      after = next.next_cursor;
      if (items.length || !after || current !== generation)
        return { items, next_cursor: after };
    }
  }

  async function part(q: string, after: string | null) {
    const [only, ...others] = visible ?? [];
    const { data } = await clientOf(ctx).GET("/api/contacts/v1/cards", {
      params: {
        query: {
          book: only && !others.length ? only.id : "all",
          limit: PAGE,
          ...(q ? { q } : {}),
          ...(after ? { cursor: after } : {}),
        },
      },
      signal: within(ctx),
    });
    return data;
  }

  /** The notice goes when its contact is back. The list may not show that one, so it is read. */
  async function lookAgain() {
    const contact = missing;
    if (!contact || notice !== t.notices.gone) return;
    try {
      await read(ctx, contact);
    } catch {
      return;
    }
    if (contact === missing && notice === t.notices.gone) notice = "";
  }

  /** Reads the list as far as it was read. What is shown stays until the answer. */
  async function refresh() {
    if (ctx.signal.aborted) return;
    void lookAgain();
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
      // When something is hidden, the books say whether there is anything to ask for.
      if (hidden.length && !places) {
        const first = await mine;
        if (current !== generation) return;
        know(first);
      }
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
      know(all);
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
    problem = problemOf(error, t.page.loadFailed);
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
    CONTACT + (book ? partOf(book) + "/" : "") + encodeURIComponent(href);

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
            ...(parts.length > 1 ? { book: bookOf(parts[0] ?? "") } : {}),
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

  /**
   * After a refusal, nothing stays on screen that the person may have lost. When others share
   * address books with them, it may be about one of those only, which the list then shows.
   */
  function lose(refusal: ProblemError) {
    const [some, edited] = [places?.some(ofOther), form !== undefined];
    clear();
    if (!some) {
      problem = refusal;
      return;
    }
    notice = t.notices.denied;
    if (!edited) void back();
    void refresh();
  }

  function refuse(refusal: ProblemError) {
    if (denied(refusal)) {
      lose(refusal);
      return;
    }
    const contact = selected;
    void back();
    lack(contact);
  }

  /** Says that the contact is gone. It was just asked for, so only the next refresh asks again. */
  function lack(contact?: Ref) {
    missing = undefined;
    void refresh();
    missing = contact;
    notice = t.notices.gone;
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
      const refusal = problemOf(error, t.contact.loadFailed);
      if (denied(error) || (refusal.status === 404 && isShown(contact)))
        refuse(refusal);
      else if (refusal.status === 404) lack(contact);
      else ctx.toast(refusal.title, { kind: "error" });
    }
  }

  const placeOf = ({ book }: Ref) => places?.find(({ id }) => id === book);
  /** Where a contact can move to. */
  const placesFor = ({ book }: Ref) =>
    (writable ?? []).filter(({ id }) => id !== book);

  /** What can be done with a contact: its page and its menu draw the same. */
  function actionsOf(contact: Ref, card?: Card): MenuItem[] {
    if (placeOf(contact)?.can_change === false) return [];
    const on = (then: (card: Card) => void) => () => {
      if (card) then(card);
      else void act(contact, then);
    };
    const [to, ...others] = placesFor(contact);
    return [
      {
        id: "edit",
        label: t.menu.edit,
        onselect: on((card) => void openForm(card)),
      },
      ...(to
        ? [
            {
              id: "move",
              label: others.length ? t.menu.move : t.menu.moveTo(nameOf(to)),
              onselect: on((card) => {
                if (others.length) moving = { card, to: to.id };
                else asking = { card, to };
              }),
            },
          ]
        : []),
      {
        id: "delete",
        label: t.delete,
        danger: true,
        onselect: on((card) => (asking = { card })),
      },
    ];
  }

  function hide(ids: string[]) {
    hidden = ids;
    keepHidden(ctx.session, ids);
  }
  /** The address books there are now. One that is gone is no longer hidden either. */
  function know(all: Book[]) {
    listed = all;
    void learnNames(all);
    void learnShares(all);
    const there = hidden.filter((id) => all.some((book) => book.id === id));
    if (there.length < hidden.length) hide(there);
  }
  /** Asked again after a wait, in which the page may have been cleared. */
  const isListed = () => listed !== undefined;
  /** Without names the page says that there are other people, and how many. */
  async function learnNames(all: Book[]) {
    const ids = all.flatMap((book) => [
      ...(ofOther(book) && book.owner ? [book.owner] : []),
      ...(book.people ?? []),
    ]);
    if (ids.every((id) => names.has(id))) return;
    try {
      const members = await listMembers(ctx.api, ctx.signal);
      if (isListed())
        names = new Map(
          members.map(({ id, display_name }) => [id, display_name]),
        );
    } catch {
      // The next refresh asks again.
    }
  }
  /** Until the answer, leaving an address book is not offered. */
  async function learnShares(all: Book[]) {
    if (!all.some(ofOther)) return;
    try {
      const received = await sharesWithMe(ctx.api, ctx.signal);
      if (!isListed()) return;
      const mine = received.filter(
        ({ subject }) => subject === ctx.session.accountId,
      );
      shares = new Map(mine.map(({ id, object }) => [object.id, id]));
    } catch {
      // The next refresh asks again.
    }
  }
  /** What a person just put somewhere is never hidden from them. */
  function reveal(book: string | undefined) {
    if (book && hidden.includes(book))
      hide(hidden.filter((other) => other !== book));
  }
  function setShown({ id }: Book, show: boolean) {
    if (show) reveal(id);
    else hide([...hidden, id]);
    void refresh();
  }
  const saveOf = (place: Book): MenuItem => ({
    id: "save-" + place.id,
    label: t.page.saveAsFile(nameOf(place)),
    onselect: () => void saveBook(ctx, place),
  });

  const menuItems = $derived.by((): MenuItem[] => {
    const of = asked?.of;
    if (!of) return [];
    if ("href" in of)
      return [
        {
          id: "open",
          label: t.menu.open,
          hint: "Enter",
          onselect: () => void open(of),
        },
        ...actionsOf(of),
      ];
    const off = hidden.includes(of.id);
    return [
      {
        id: "show",
        label: off ? t.menu.show : t.menu.hide,
        onselect: () => {
          setShown(of, off);
        },
      },
      ...stepsOf(of),
    ];
  });

  /** One window at a time. */
  async function closeBooks() {
    choosing = false;
    await tick();
  }
  /** What can be done with an address book, apart from hiding it. */
  const stepsOf = (book: Book): MenuItem[] => [
    ...(book.can_change
      ? [
          {
            id: "recent",
            label: t.recent.title,
            onselect: () => void closeBooks().then(() => (recent = book)),
          },
        ]
      : []),
    ...(book.mine
      ? [
          {
            id: "share",
            label: t.menu.share,
            onselect: () => void closeBooks().then(() => (sharing = book)),
          },
          {
            id: "rename",
            label: t.menu.rename,
            onselect: () => void closeBooks().then(() => (naming = { book })),
          },
        ]
      : []),
    ...(book.can_take_over
      ? [
          {
            id: "take-over",
            label: t.menu.takeOver,
            onselect: () => void closeBooks().then(() => (taking = book)),
          },
        ]
      : []),
    saveOf(book),
    ...(book.share !== undefined
      ? [
          {
            id: "leave",
            label: t.menu.leave,
            danger: true,
            onselect: () => void closeBooks().then(() => (leaving = book)),
          },
        ]
      : []),
    ...(book.mine
      ? [
          {
            id: "delete",
            label: t.delete,
            danger: true,
            onselect: () => void closeBooks().then(() => (deleting = book)),
          },
        ]
      : []),
  ];

  /** After a change of an address book. `book` is the one that is there now. */
  function changedBook(
    told: (name: string) => string,
    book?: Book,
    refusal?: ProblemError,
  ) {
    naming = undefined;
    restoring = false;
    if (refusal) lose(refusal);
    else if (book) {
      reveal(book.id);
      ctx.toast(told(nameOf(book)));
      void refresh();
    }
  }

  /** After a question whose yes takes this address book away from the person. */
  async function lostBook(
    book: Book | undefined,
    outcome: Outcome,
    told: (name: string) => string,
  ) {
    deleting = undefined;
    leaving = undefined;
    if (!book || outcome.result === "cancelled") return;
    if (outcome.result === "denied") {
      lose(outcome.problem);
      return;
    }
    const within = marked?.book === book.id;
    void refresh();
    if (within) await back();
    ctx.toast(told(nameOf(book)));
  }
  function tookOver(outcome: Outcome) {
    const book = taking;
    taking = undefined;
    if (!book || outcome.result === "cancelled") return;
    const refusal = outcome.result === "denied" ? outcome.problem : undefined;
    changedBook(
      t.did.bookTaken,
      outcome.result === "done" ? book : undefined,
      refusal,
    );
    if (outcome.result !== "gone") return;
    notice = t.notices.bookGone;
    void refresh();
  }
  const menuName = $derived(
    asked && ("href" in asked.of ? asked.of.name : nameOf(asked.of)),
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

  async function closed(
    result: Result,
    about?: Ref | { book: string } | ProblemError,
  ) {
    const changed = form?.card;
    if (about instanceof ProblemError) {
      lose(about);
      return;
    }
    returned = true;
    // A contact that does not match the search would not be in the list.
    if (about && !changed) {
      query = "";
      reveal(about.book);
    }
    // One that is gone is read once more behind the form, which then leads back to the list.
    await leaveForm(about && "href" in about ? routeOf(about) : undefined);
    if (result !== "closed") void refresh();
    if (result === "saved") ctx.toast(t.did.saved);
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
      lose(outcome.problem);
      return;
    }
    if (outcome.result === "changed") {
      notice = t.notices.changed(to !== undefined, here);
      void refresh();
      return;
    }
    if (!to) {
      void refresh();
      if (here) await back();
      ctx.toast(t.did.deleted);
      return;
    }
    if (outcome.result === "gone") {
      void refresh();
      if (here) await back();
      notice = t.notices.goneOnMove;
      return;
    }
    const { moved } = outcome;
    if (!moved) return;
    reveal(moved.book);
    if (here) {
      returned = true;
      ctx.navigate(routeOf(moved), { replace: true });
      follow(ctx.route.path);
    }
    void refresh();
    ctx.toast(t.did.moved(nameOf(to)));
  }

  /** Their own contacts are told apart by a lock, and not only by the name of the book. */
  const locks = $derived(
    visible?.some(({ kind }) => kind === "added") ?? false,
  );
  /** One that somebody added is shared, so the household is not all there is to say. */
  const mixed = $derived(
    visible?.some((book) => book.kind === "added" && !isMine(book)),
  );
  /** Who sees what is in the list. */
  const seen = $derived(
    mixed
      ? visible?.some(isMine)
        ? t.seen.mixed(locks)
        : t.seen.others
      : !visible?.some(isMine)
        ? t.seen.household
        : visible.every(isMine)
          ? t.seen.you
          : beside
            ? t.seen.some(locks)
            : t.seen.someShort(locks),
  );

  /** Settings owns app passwords, so this window never handles one. */
  function connectPhone() {
    ctx
      .openModule("system:settings", "/app-passwords?connect=contacts")
      .catch((error: unknown) => {
        // The host already told the person about its window limit.
        if ((error as Error).name === "QuotaExceededError") return;
        ctx.toast(t.page.connectElsewhere, { kind: "error" });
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
<section bind:this={root} bind:clientWidth={width} aria-label={t.contacts}>
  {#if problem}
    <ProblemView {problem} onretry={() => void refresh()} />
  {:else}
    <div class={["panes", { open: form ?? selected, beside }]}>
      <div class="people">
        <header>
          <h2>{t.contacts}</h2>
          <span data-new>
            <Button
              variant="primary"
              disabled={!places}
              onclick={() => void openForm()}
            >
              {t.page.newContact}
            </Button>
          </span>
          <MenuButton
            label={t.page.more}
            icon="more"
            items={[
              {
                id: "connect",
                label: t.page.connect,
                onselect: connectPhone,
              },
              {
                id: "import",
                label: t.page.import,
                disabled: !places,
                onselect: () => void openForm(undefined, IMPORT),
              },
              ...(member
                ? [
                    {
                      id: "add",
                      label: t.page.newBook,
                      onselect: () => (naming = {}),
                    },
                    {
                      id: "deleted",
                      label: t.page.deletedBooks,
                      onselect: () => (restoring = true),
                    },
                  ]
                : []),
              // With more, each has a menu of its own beside its name.
              ...(many
                ? []
                : (places ?? [])
                    .filter(({ can_change }) => can_change)
                    .map((book): MenuItem => ({
                      id: "recent-" + book.id,
                      label: t.recent.in(nameOf(book)),
                      onselect: () => (recent = book),
                    }))),
              ...(many ? [] : (places ?? []).map(saveOf)),
              {
                id: "refresh",
                label: t.page.refresh,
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
          label={t.page.find}
          maxlength={200}
          autocomplete="off"
          bind:value={query}
          oninput={search}
        />
        {#if places && many}
          <span>
            <Button size="sm" onclick={() => (choosing = true)}>
              {visible && visible.length < places.length
                ? t.page.someBooks(visible.length, places.length)
                : t.page.allBooks(places.length)}
            </Button>
          </span>
        {:else if places && places.length > 1}
          <div
            {@attach itemMenu({
              items: "[data-book]",
              ask: (item, at) => {
                const of = places.find(
                  ({ id }) => id === item.getAttribute("data-book"),
                );
                if (of) asked = { of, at };
                return of !== undefined;
              },
            })}
          >
            <Books {places} {hidden} show={setShown} />
          </div>
        {/if}
        {#if !rows}
          <Spinner label={t.page.loading} />
        {:else if rows.length}
          <List
            {rows}
            mark={(row: Row) => {
              const book = placeOf(row);
              return book && book.kind !== "shared" ? nameOf(book) : undefined;
            }}
            alone={(row: Row) => {
              const book = placeOf(row);
              return book !== undefined && isMine(book);
            }}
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
            {shown ? t.page.found(rows.length, cursor !== null) : seen}
          </p>
        {:else if !visible?.length}
          <EmptyState icon="contacts" title={t.page.noBook} />
        {:else if shown}
          <EmptyState
            icon="search"
            title={t.page.noMatch}
            description={t.page.nobody(shown)}
          />
        {:else}
          <EmptyState
            icon="contacts"
            title={t.page.none}
            description={t.page.start}
          >
            {#snippet actions()}
              <Button onclick={() => void openForm(undefined, IMPORT)}>
                {t.page.import}
              </Button>
              <Button onclick={connectPhone}>{t.page.connect}</Button>
            {/snippet}
          </EmptyState>
        {/if}
      </div>
      <div
        class="person"
        data-beside={beside || undefined}
        {@attach formAboveKeyboard}
      >
        {#if form?.route === IMPORT}
          <Import
            bind:this={view}
            {ctx}
            places={writable ?? []}
            route={IMPORT}
            done={(result: Result, about?: ProblemError | { book: string }) =>
              void closed(result, about)}
          />
        {:else if form}
          {#key form}
            <ContactForm
              bind:this={view}
              {ctx}
              card={form.card}
              places={(form.card ? places : writable) ?? []}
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
                {const items = $derived(actionsOf(card, card))}
                {const rare = $derived(items.filter(({ danger }) => danger))}
                {#each items as action (action.id)}
                  {#if action.id === "edit"}
                    <Button onclick={action.onselect}>{action.label}</Button>
                  {/if}
                {/each}
                {#if rare.length}
                  <MenuButton
                    label={t.menu.of(card.contact.name || t.contact.unnamed)}
                    icon="more"
                    items={rare}
                  />
                {/if}
              {/snippet}
            </Contact>
          {/key}
        {:else if rows?.length}
          <EmptyState icon="user" title={t.page.choose} />
        {/if}
      </div>
    </div>
  {/if}
  <Menu
    id="{menuId}-item"
    label={t.menu.of(menuName ?? "")}
    items={menuItems}
    at={asked?.at ?? null}
    ontoggle={(opened: boolean) => {
      if (!opened) asked = undefined;
    }}
  />
  {#if choosing && places}
    <Dialog bind:open={choosing} title={t.addressBooks}>
      <Books {places} {hidden} show={setShown} actions={stepsOf} />
      {#snippet actions()}
        {#if member}
          <Button onclick={() => void closeBooks().then(() => (naming = {}))}>
            {t.page.newBook}
          </Button>
        {/if}
        <Button variant="primary" onclick={() => void closeBooks()}>
          {t.done}
        </Button>
      {/snippet}
    </Dialog>
  {/if}
  {#if naming}
    {const { book } = $derived(naming)}
    <Naming
      {ctx}
      {book}
      done={(outcome: Outcome, saved?: Book) => {
        if (outcome.result === "gone") notice = t.notices.bookGone;
        changedBook(
          book ? t.did.bookRenamed : t.did.bookAdded,
          saved,
          outcome.result === "denied" ? outcome.problem : undefined,
        );
        if (outcome.result === "gone") void refresh();
      }}
    />
  {/if}
  {#if deleting}
    <DeleteBook
      {ctx}
      book={deleting}
      done={(outcome: Outcome) =>
        void lostBook(deleting, outcome, t.did.bookDeleted)}
    />
  {/if}
  {#if leaving}
    <LeaveBook
      {ctx}
      book={leaving}
      done={(outcome: Outcome) =>
        void lostBook(leaving, outcome, t.did.bookLeft)}
    />
  {/if}
  {#if taking}
    <TakeOver {ctx} book={taking} done={tookOver} />
  {/if}
  {#if sharing}
    {const { id, name } = $derived(sharing)}
    <ShareDialog
      {ctx}
      object={id}
      collection={{ name, ...t.share.words }}
      description={t.share.about}
      count={async () =>
        (await books(ctx)).find((one) => one.id === id)?.contacts}
      done={() => (sharing = undefined)}
      onchange={() => void refresh()}
    />
  {/if}
  {#if restoring}
    <Deleted
      {ctx}
      done={(back?: Book, refusal?: ProblemError) => {
        changedBook(t.did.bookRestored, back, refusal);
      }}
    />
  {/if}
  {#if recent}
    <Recent
      {ctx}
      book={recent}
      done={(outcome: RecentOutcome) => {
        const book = recent?.id;
        recent = undefined;
        if (outcome.result === "restored") {
          reveal(book);
          ctx.toast(t.did.restored);
          void refresh();
        } else if (outcome.result === "gone") {
          notice = t.notices.bookGone;
          void refresh();
        } else if (outcome.result === "denied") {
          lose(outcome.problem);
        }
      }}
    />
  {/if}
  {#if moving}
    {const { card } = $derived(moving)}
    <Dialog
      bind:open={
        () => true,
        (open) => {
          if (!open) moving = undefined;
        }
      }
      title={t.move.where(card.contact.name)}
    >
      <Choose
        places={placesFor(card)}
        bind:value={
          () => moving?.to ?? "",
          (to) => {
            moving = { card, to };
          }
        }
      />
      {#snippet actions()}
        <Button onclick={() => (moving = undefined)}>{t.cancel}</Button>
        <Button
          variant="primary"
          onclick={() => {
            // Closing the window ends `card`.
            const chosen = moving;
            const to = places?.find(({ id }) => id === chosen?.to);
            moving = undefined;
            if (chosen && to) asking = { card: chosen.card, to };
          }}
        >
          {t.move.continue}
        </Button>
      {/snippet}
    </Dialog>
  {/if}
  {#if asking?.to}
    <Move
      {ctx}
      card={asking.card}
      from={placeOf(asking.card)}
      to={asking.to}
      bind:busy={sending}
      done={(outcome: Outcome) => void answered(outcome)}
    />
  {:else if asking}
    <Delete
      {ctx}
      card={asking.card}
      book={placeOf(asking.card)}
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
    container: person / size;
    overflow: auto;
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
