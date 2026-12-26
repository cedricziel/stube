<script lang="ts">
  import { onMount } from "svelte";
  import type { ModuleContext } from "@stube/sdk";
  import { Button, TextField } from "@stube/ui";
  let { ctx }: { ctx: ModuleContext } = $props();
  interface Contact {
    href: string;
    revision: string;
    name: string;
    phone: string | null;
  }
  const base = "/api/contacts/v1/cards";
  let contacts = $state.raw<Contact[]>([]);
  let query = $state("");
  let status = $state<"loading" | "ready" | "failed" | "denied">("loading");
  let generation = 0;
  const digits = (s: string) => s.replace(/\D/g, "");
  const results = $derived.by(() => {
    const term = query.trim().toLocaleLowerCase();
    const number = digits(term);
    return contacts.filter(
      (c) =>
        c.name.toLocaleLowerCase().includes(term) ||
        (number && digits(c.phone ?? "").includes(number)),
    );
  });
  function clear() {
    generation++;
    contacts = [];
    query = "";
    status = "denied";
  }
  async function refresh() {
    if (status === "denied") return;
    const current = ++generation;
    status = "loading";
    contacts = [];
    const rows: Contact[] = [];
    try {
      let path = base;
      while (path) {
        const res = await ctx.api.fetch(path, { signal: ctx.signal });
        if ([401, 403, 404].includes(res.status)) {
          clear();
          return;
        }
        if (!res.ok) throw new Error();
        const page = (await res.json()) as {
          items: Contact[];
          next_cursor: string | null;
        };
        if (current !== generation) return;
        rows.push(...page.items);
        path = page.next_cursor
          ? base + "?cursor=" + encodeURIComponent(page.next_cursor)
          : "";
      }
      contacts = rows.sort((a, b) => a.name.localeCompare(b.name));
      status = "ready";
    } catch {
      if (current === generation) status = "failed";
    }
  }
  onMount(() => {
    ctx.signal.addEventListener("abort", clear);
    let focused = ctx.window.focused;
    const stop = ctx.window.onStateChange((win) => {
      if (!focused && win.focused) void refresh();
      focused = win.focused;
    });
    void refresh();
    return () => {
      stop();
      ctx.signal.removeEventListener("abort", clear);
      clear();
    };
  });
</script>

<svelte:document
  onvisibilitychange={() => {
    if (!document.hidden) void refresh();
  }}
/>
<section aria-label="Household contacts">
  <header>
    <h2>Contacts</h2>
    {#if status !== "denied"}<Button onclick={() => void refresh()}>
        Refresh
      </Button>{/if}
  </header>
  {#if status === "denied"}
    <p role="alert">You no longer have access to these contacts.</p>
  {:else}
    <p>Shared with everyone in this household except guests.</p>
    <TextField
      type="search"
      label="Find by name or number"
      bind:value={query}
      autocomplete="off"
    />
    {#if status === "failed"}<p role="alert">
        Couldn’t load contacts. Try Refresh.
      </p>
    {:else if status === "loading"}<p role="status">Loading contacts…</p>
    {:else if !results.length}<p role="status">
        {contacts.length ? "No matching contacts." : "No shared contacts yet."}
      </p>
    {:else}
      <ul>
        {#each results as contact (contact.href)}
          <li>
            <strong><bdi>{contact.name}</bdi></strong><bdi>
              {contact.phone ?? "No phone number"}
            </bdi>
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
</section>

<style>
  section {
    box-sizing: border-box;
    height: 100%;
    overflow: auto;
    padding: var(--space-4);
    font: var(--type-body);
    color: var(--ink);
    background: var(--surface);
    overflow-wrap: anywhere;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    flex-wrap: wrap;
  }
  h2 {
    margin: 0;
    font: var(--type-title);
  }
  ul {
    list-style: none;
    padding: 0;
  }
  li {
    border-top: 1px solid var(--line);
    padding-block: var(--space-3);
  }
  strong {
    display: block;
  }
</style>
