<script lang="ts">
  import { onMount, tick } from "svelte";
  import type { ModuleContext, ProblemError } from "@stube/sdk";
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
    denied,
    photoOf,
    problemOf,
    request,
    type Card,
    type Row,
  } from "./api.ts";
  import Contact from "./Contact.svelte";
  import List from "./List.svelte";
  import PhoneForm from "./PhoneForm.svelte";

  let { ctx }: { ctx: ModuleContext } = $props();
  const CONTACT = "/contact/";
  const PAGE = 200;

  let rows = $state.raw<Row[]>();
  let cursor = $state.raw<string | null>(null);
  let query = $state("");
  /** The search that `rows` answers. */
  let shown = $state("");
  let problem = $state.raw<ProblemError>();
  let notice = $state("");
  /** The contact that the route names. */
  let selected = $state<string>();
  let form = $state.raw<{
    contact?: { href: string; revision: string; name: string; phone: string };
  }>();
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
    cursor = null;
    query = "";
    shown = "";
    notice = "";
    form = undefined;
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
      const found: Row[] = [];
      let after: string | null = null;
      do {
        const next = await page(q, after);
        if (current !== generation) return;
        found.push(...next.items);
        after = next.next_cursor;
      } while (after && found.length < wanted);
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
    const [name] = path.startsWith(CONTACT)
      ? path.slice(CONTACT.length).split("/")
      : [];
    try {
      selected = name ? decodeURIComponent(name) : undefined;
    } catch {
      selected = undefined;
    }
  }

  function open(href: string, moved = false) {
    // In a narrow window the contact replaces the list, so an arrow key only moves.
    if ((moved && !beside) || href === selected) return;
    notice = "";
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

  async function saved(words = "") {
    form = undefined;
    notice = words;
    if (words) {
      if (!selected) query = "";
      void refresh();
    }
    await tick();
    root?.querySelector<HTMLElement>("[data-new] button")?.focus();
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
    <div class="panes" class:open={selected !== undefined} class:beside>
      <div class="people">
        <header>
          <h2>Contacts</h2>
          <span data-new>
            <Button
              variant="primary"
              onclick={() => {
                notice = "";
                form = {};
              }}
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
        {#if notice}<p role="status">{notice}</p>{/if}
        {#if form && !form.contact}
          <PhoneForm
            {ctx}
            contact={undefined}
            done={(words?: string) => void saved(words)}
            refused={refuse}
          />
        {:else}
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
              {selected}
              letters={shown === ""}
              photo={(row: Row) => photoOf(ctx, row)}
              {open}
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
        {/if}
      </div>
      <div class="person" data-beside={beside || undefined}>
        {#if selected !== undefined}
          {#key selected}
            {#if form?.contact}
              <PhoneForm
                {ctx}
                contact={form.contact}
                done={(words?: string) => void saved(words)}
                refused={refuse}
              />
            {:else}
              <Contact
                {ctx}
                href={selected}
                {version}
                back={() => void back()}
                refused={refuse}
              >
                {#snippet actions({ href, revision, contact }: Card)}
                  <Button
                    onclick={() => {
                      const phone = contact.phones[0]?.value ?? "";
                      const { name } = contact;
                      form = { contact: { href, revision, name, phone } };
                    }}
                  >
                    Edit number
                  </Button>
                {/snippet}
              </Contact>
            {/if}
          {/key}
        {:else if rows?.length}
          <EmptyState icon="user" title="Choose a contact" />
        {/if}
      </div>
    </div>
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
