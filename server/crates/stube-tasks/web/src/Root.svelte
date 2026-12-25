<script lang="ts">
  import { onMount } from "svelte";
  import type { ModuleContext } from "@stube/sdk";
  import { Button, TextField } from "@stube/ui";

  let { ctx }: { ctx: ModuleContext } = $props();
  interface Item {
    id: string;
    label: string;
    checked: boolean;
    revision: number;
  }
  interface Write {
    path: string;
    init: RequestInit;
    item: Item | undefined;
  }
  const base = "/api/tasks/v1/shopping";
  let rows = $state<Item[]>();
  let label = $state("");
  let denied = $state(false);
  let stale = $state(false);
  let conflict = $state(false);
  let saving = $state(false);
  let retry = $state.raw<Write>();
  let reading = $state(false);
  let generation = 0;
  const blocked = $derived(!rows || reading || saving || !!retry || stale);

  function clear() {
    generation++;
    denied = true;
    rows = undefined;
    label = "";
    retry = undefined;
  }
  async function request(path: string, init?: RequestInit) {
    const response = await ctx.api.fetch(path, { ...init, signal: ctx.signal });
    if ([401, 403, 404].includes(response.status)) clear();
    if (!response.ok)
      throw new Error(response.statusText, { cause: response.status });
    return response;
  }
  async function refresh() {
    if (denied) return;
    const current = ++generation;
    reading = true;
    const items: Item[] = [];
    try {
      let path = base;
      while (path) {
        const response = await request(path);
        const page = (await response.json()) as {
          items: Item[];
          next_cursor: string | null;
        };
        if (current !== generation) return;
        items.push(...page.items);
        path = page.next_cursor
          ? base + "?cursor=" + encodeURIComponent(page.next_cursor)
          : "";
      }
      rows = items;
      stale = false;
    } catch {
      if (current === generation) stale = true;
    } finally {
      if (current === generation) reading = false;
    }
  }
  function submit(item?: Item) {
    if (blocked) return;
    void save({
      item,
      path: item ? base + "/" + item.id + "/checked" : base,
      init: {
        method: item ? "PUT" : "POST",
        headers: {
          "Content-Type": "application/json",
          "Idempotency-Key": '"' + crypto.randomUUID() + '"',
        },
        body: JSON.stringify(
          item
            ? { checked: !item.checked, revision: item.revision }
            : { label: label.trim() },
        ),
      },
    });
  }
  async function save(write: Write) {
    saving = true;
    retry = undefined;
    conflict = false;
    try {
      await request(write.path, write.init);
      if (write.path === base) label = "";
    } catch (error) {
      if (denied) return;
      if (
        write.path === base ||
        !(error instanceof Error && error.cause === 409)
      ) {
        retry = write;
        return;
      }
      // A keyed request still in flight and a stale revision both return 409.
      retry = write;
      await refresh();
      const original = write.item;
      if (
        !denied &&
        !stale &&
        !reading &&
        original &&
        rows?.some(
          (row) => row.id === original.id && row.revision !== original.revision,
        )
      ) {
        retry = undefined;
        conflict = true;
      }
      return;
    } finally {
      saving = false;
    }
    await refresh();
  }
  onMount(() => {
    ctx.signal.addEventListener("abort", clear);
    let focused = ctx.window.focused;
    const unsubscribe = ctx.window.onStateChange((win) => {
      if (!focused && win.focused) void refresh();
      focused = win.focused;
    });
    void refresh();
    return () => {
      unsubscribe();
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
<section aria-label="Shopping">
  <header>
    <h2>Shopping</h2>
    {#if !denied}<Button onclick={() => void refresh()}>Refresh</Button>{/if}
  </header>
  {#if denied}
    <p role="alert">You no longer have access to this list.</p>
  {:else}
    <p>Everyone in this household except guests can see and edit this list.</p>
    <form
      onsubmit={(event) => {
        event.preventDefault();
        if (label.trim()) submit();
      }}
    >
      <TextField
        label="Item"
        maxlength={200}
        disabled={blocked}
        bind:value={label}
      />
      <Button
        type="submit"
        variant="primary"
        disabled={blocked || !label.trim()}
      >
        Add
      </Button>
    </form>
    <div role="status">
      {#if retry && !saving}Couldn’t confirm the change. <Button
          onclick={() => {
            if (retry) void save(retry);
          }}
        >
          Retry
        </Button>
      {:else if saving}Saving…{:else if reading}Refreshing…
      {:else if conflict}This item changed. Check the latest list before trying
        again.
      {:else if rows?.length === 0}Your list is empty.{/if}
    </div>
    {#if stale}<p role="alert">
        Couldn’t refresh. The list may be out of date.
      </p>{/if}
    <ul>
      {#each rows ?? [] as item (item.id)}
        {@const action = item.checked ? "Undo" : "Buy"}
        <li>
          <span>{item.label}</span>
          {#if item.checked}<strong>Bought</strong>{/if}
          <Button
            disabled={blocked}
            aria-label={action + " " + item.label}
            onclick={() => {
              submit(item);
            }}
          >
            {action}
          </Button>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  section {
    box-sizing: border-box;
    height: 100%;
    overflow: auto;
    padding: var(--space-4);
    color: var(--ink);
    font: var(--type-body);
    overflow-wrap: anywhere;
  }
  header,
  li,
  form {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }
  form {
    align-items: end;
    margin-block: var(--space-4);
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
    padding-block: var(--space-2);
  }
  span {
    flex: 1;
    min-width: 0;
  }
  strong {
    font: var(--type-label);
  }
</style>
