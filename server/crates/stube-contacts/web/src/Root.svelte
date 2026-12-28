<script lang="ts">
  import { onMount, tick } from "svelte";
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import {
    Button,
    EmptyState,
    MenuButton,
    ProblemView,
    Spinner,
    TextField,
  } from "@stube/ui";
  import {
    base,
    books,
    denied,
    photoOf,
    problemOf,
    request,
    signedOut,
    type Book,
    type Card,
    type Row,
  } from "./api.ts";
  import Contact from "./Contact.svelte";
  import ContactForm from "./ContactForm.svelte";
  import Delete from "./Delete.svelte";
  import type { Result } from "./form.ts";
  import List from "./List.svelte";

  let { ctx }: { ctx: ModuleContext } = $props();
  const CONTACT = "/contact/";
  const NEW = "/new";
  const EDIT = "/edit";
  const PAGE = 200;

  let rows = $state.raw<Row[]>();
  let cursor = $state.raw<string | null>(null);
  /** The address books that this person can use. */
  let places = $state.raw<Book[]>();
  let query = $state("");
  /** The search that `rows` answers. */
  let shown = $state("");
  let problem = $state.raw<ProblemError>();
  let notice = $state("");
  /** The contact that the route names. */
  let selected = $state<string>();
  /** The form is open on its own route, for a new contact or for this one. */
  let form = $state.raw<{ card?: Card; route: string }>();
  let view = $state<{ mayLeave: () => Promise<boolean> }>();
  /** Asked again after a wait, in which it may have opened or closed. */
  const isOpen = () => form !== undefined;
  /** The route behind the form. */
  let home = "/";
  /** A load behind the form found that the sign-in ended. */
  let out = $state(false);
  let deleting = $state.raw<Card>();
  /** The deletion was sent and is not answered yet. */
  let removing = $state(false);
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
    cursor = null;
    query = "";
    shown = "";
    notice = "";
    deleting = undefined;
    if (form) void leaveForm();
    selected = undefined;
  }

  async function page(q: string, after: string | null) {
    const query = new URLSearchParams({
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
      do {
        const next = await page(q, after);
        if (current !== generation) return;
        found.push(...next.items);
        after = next.next_cursor;
      } while (after && found.length < wanted);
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

  /** The route says which contact is open, so that Back and a link lead there. */
  function follow(path: string) {
    // A form that was open before a reload, or that Forward leads to, is empty now.
    if (path === NEW || (path.startsWith(CONTACT) && path.endsWith(EDIT))) {
      const behind = path === NEW ? "/" : path.slice(0, -EDIT.length);
      ctx.navigate(behind, { replace: true });
      path = behind;
    }
    const [name] = path.startsWith(CONTACT)
      ? path.slice(CONTACT.length).split("/")
      : [];
    try {
      selected = name ? decodeURIComponent(name) : undefined;
    } catch {
      selected = undefined;
    }
  }

  async function open(href: string, moved = false) {
    // In a narrow window the contact replaces the list, so an arrow key only moves.
    if (moved && !beside) return;
    if (!(await closeForm()) || href === selected) return;
    notice = "";
    returned = false;
    ctx.navigate(CONTACT + encodeURIComponent(href), {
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

  async function openForm(card?: Card) {
    if (!(await closeForm())) return;
    notice = "";
    home = ctx.route.path;
    out = false;
    const route = card ? CONTACT + encodeURIComponent(card.href) + EDIT : NEW;
    form = card ? { card, route } : { route };
    ctx.navigate(route);
  }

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

  async function closed(result: Result, about?: string | ProblemError) {
    const changed = form?.card;
    if (about instanceof ProblemError) {
      clear();
      problem = about;
      return;
    }
    returned = true;
    // A contact that does not match the search would not be in the list.
    if (about && !changed) query = "";
    // One that is gone is read once more behind the form, which then leads back to the list.
    await leaveForm(about && CONTACT + encodeURIComponent(about));
    if (result !== "closed") void refresh();
    if (result === "saved") ctx.toast("Contact saved");
    if (selected !== undefined) return;
    await tick();
    root?.querySelector<HTMLElement>("[data-new] button")?.focus();
  }

  async function deleted(
    result: "cancelled" | "deleted" | "changed" | "denied",
    denial?: ProblemError,
  ) {
    deleting = undefined;
    if (ctx.signal.aborted || result === "cancelled") return;
    if (denial) {
      clear();
      problem = denial;
      return;
    }
    void refresh();
    if (result === "deleted") {
      await back();
      ctx.toast("Contact deleted");
    } else
      notice =
        "Someone else changed this contact in the meantime, so it was not deleted. This is the newer version.";
  }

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
        if (deleting && path !== CONTACT + encodeURIComponent(deleting.href)) {
          // Back closes the question first, as Escape does. It never hides a running deletion.
          const { href } = deleting;
          if (!removing) deleting = undefined;
          ctx.navigate(CONTACT + encodeURIComponent(href));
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
  aria-label="Household contacts"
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
        {#if !rows}
          <Spinner label="Loading contacts" />
        {:else if rows.length}
          <List
            {rows}
            selected={form && !form.card ? undefined : selected}
            letters={shown === ""}
            photo={(row: Row) => photoOf(ctx, row)}
            open={(href: string, moved?: boolean) => void open(href, moved)}
            more={() => void more()}
          />
          <p class="hint" role="status">
            {shown
              ? `${String(rows.length)}${cursor ? "+" : ""} found`
              : "Everyone in your household except guests sees these contacts."}
          </p>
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
            description="Add someone, or connect a phone to share its contacts with your household."
          >
            {#snippet actions()}
              <Button onclick={connectPhone}>Connect a phone</Button>
            {/snippet}
          </EmptyState>
        {/if}
      </div>
      <div class="person" data-beside={beside || undefined}>
        {#if form}
          {#key form}
            <ContactForm
              bind:this={view}
              {ctx}
              card={form.card}
              places={places ?? []}
              route={form.route}
              lost={out}
              done={(result: Result, about?: string | ProblemError) =>
                void closed(result, about)}
            />
          {/key}
        {:else if selected !== undefined}
          {#if notice && !beside}<p role="status">{notice}</p>{/if}
          {#key selected}
            <Contact
              {ctx}
              href={selected}
              {version}
              {returned}
              back={() => void back()}
              refused={refuse}
            >
              {#snippet actions(card: Card)}
                <Button variant="quiet" onclick={() => (deleting = card)}>
                  Delete
                </Button>
                <Button onclick={() => void openForm(card)}>Edit</Button>
              {/snippet}
            </Contact>
          {/key}
        {:else if rows?.length}
          <EmptyState icon="user" title="Choose a contact" />
        {/if}
      </div>
    </div>
  {/if}
  {#if deleting}
    <Delete
      {ctx}
      card={deleting}
      bind:busy={removing}
      done={(
        result: "cancelled" | "deleted" | "changed" | "denied",
        denial?: ProblemError,
      ) => void deleted(result, denial)}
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
  .person {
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
