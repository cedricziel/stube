<script lang="ts">
  import { onMount, untrack } from "svelte";
  import type { ModuleContext } from "@stube/sdk";
  import { Button, TextField, Select } from "@stube/ui";

  let { ctx }: { ctx: ModuleContext } = $props();
  interface Item {
    id: string;
    label: string;
    checked: boolean;
    revision: number;
  }
  interface Chore {
    id: string;
    title: string;
    due_on: string;
    assignee: string | null;
  }
  interface Member {
    id: string;
    display_name: string;
    username: string;
    role: string;
  }
  type Row = Item | Chore;
  interface Write {
    path: string;
    init: RequestInit;
    item: Row | undefined;
  }
  let weekly = $state(untrack(() => ctx.route.path === "/chores"));
  const base = $derived(
    weekly ? "/api/tasks/v1/chores" : "/api/tasks/v1/shopping",
  );
  let members = $state<Member[]>([]);
  let due = $state("");
  let assignee = $state<string>();
  let invalid = $state(false);
  const options = $derived(
    members.map((m) => ({
      value: m.id,
      label: members.some(
        (other) => other.id !== m.id && other.display_name === m.display_name,
      )
        ? m.display_name + " (" + m.username + ")"
        : m.display_name,
    })),
  );
  function name(id: string | null) {
    return options.find((o) => o.value === id)?.label ?? "Unassigned";
  }
  function reset() {
    rows = undefined;
    members = [];
    due = "";
    assignee = undefined;
    label = "";
    stale = false;
    conflict = false;
    invalid = false;
  }
  let rows = $state<Row[]>();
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
    reset();
    retry = undefined;
  }
  async function request(path: string, init?: RequestInit, read?: number) {
    const response = await ctx.api.fetch(path, { ...init, signal: ctx.signal });
    if (read !== undefined && read !== generation)
      throw new Error("Superseded read");
    if ([401, 403, 404].includes(response.status)) clear();
    if (!response.ok)
      throw new Error(response.statusText, { cause: response.status });
    return response;
  }
  async function refresh() {
    if (denied) return;
    const current = ++generation;
    reading = true;
    const items: Row[] = [];
    try {
      let path = base;
      while (path) {
        const response = await request(path, undefined, current);
        const page = (await response.json()) as {
          items: Row[];
          next_cursor: string | null;
        };
        if (current !== generation) return;
        items.push(...page.items);
        path = page.next_cursor
          ? base + "?cursor=" + encodeURIComponent(page.next_cursor)
          : "";
      }
      if (weekly) {
        const response = await request(
          "/api/v1/household/members",
          undefined,
          current,
        );
        const roster = (await response.json()) as { items: Member[] };
        if (current !== generation) return;
        members = roster.items.filter((m) =>
          ["owner", "admin", "member"].includes(m.role),
        );
        const eligible = new Set(members.map((m) => m.id));
        if (assignee && !eligible.has(assignee)) assignee = undefined;
        // A member may have left between the chore and roster reads.
        for (const row of items) {
          if ("assignee" in row && row.assignee && !eligible.has(row.assignee))
            row.assignee = null;
        }
      }
      rows = items;
      stale = false;
    } catch {
      if (current === generation) stale = true;
    } finally {
      if (current === generation) reading = false;
    }
  }
  function changed(original: Row, row: Row) {
    if ("revision" in original && "revision" in row)
      return original.revision !== row.revision;
    return (
      "due_on" in original &&
      "due_on" in row &&
      (original.due_on !== row.due_on || original.assignee !== row.assignee)
    );
  }
  function submit(item?: Row) {
    if (blocked) return;
    if (!item && (!label.trim() || (weekly && (!due || !assignee)))) return;
    invalid = false;
    const purchase = item && "checked" in item;
    let body;
    if (item) {
      body =
        "checked" in item
          ? { checked: !item.checked, revision: item.revision }
          : { due_on: item.due_on, take_over: item.assignee === null };
    } else {
      body = weekly
        ? { title: label.trim(), due_on: due, assignee }
        : { label: label.trim() };
    }
    void save({
      item,
      path: item
        ? base + "/" + item.id + (purchase ? "/checked" : "/complete")
        : base,
      init: {
        method: purchase ? "PUT" : "POST",
        headers: {
          "Content-Type": "application/json",
          "Idempotency-Key": '"' + crypto.randomUUID() + '"',
        },
        body: JSON.stringify(body),
      },
    });
  }
  async function save(write: Write) {
    saving = true;
    retry = undefined;
    conflict = false;
    try {
      await request(write.path, write.init);
      if (write.path === base) {
        label = "";
        due = "";
        assignee = undefined;
      }
    } catch (error) {
      if (denied) return;
      if (error instanceof Error && error.cause === 400) {
        invalid = true;
        await refresh();
        return;
      }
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
        !stale &&
        !reading &&
        original &&
        rows?.some((row) => row.id === original.id && changed(original, row))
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
    const stop = ctx.onRouteChange((route) => {
      const next = route.path === "/chores";
      if (next === weekly || denied) return;
      if (saving || retry) {
        ctx.navigate(weekly ? "/chores" : "/shopping", { replace: true });
        return;
      }
      reset();
      weekly = next;
      void refresh();
    });
    ctx.signal.addEventListener("abort", clear);
    let focused = ctx.window.focused;
    const unsubscribe = ctx.window.onStateChange((win) => {
      if (!focused && win.focused) void refresh();
      focused = win.focused;
    });
    void refresh();
    return () => {
      stop();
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
<section aria-label="Household tasks">
  <header>
    <h2>{weekly ? "Chores" : "Shopping"}</h2>
    {#if !denied}
      <Button
        disabled={saving || !!retry}
        onclick={() => {
          ctx.navigate(weekly ? "/shopping" : "/chores");
        }}
      >
        {weekly ? "Shopping" : "Chores"}
      </Button>
    {/if}
    {#if !denied}<Button onclick={() => void refresh()}>Refresh</Button>{/if}
  </header>
  {#if denied}
    <p role="alert">You no longer have access to this list.</p>
  {:else}
    <p>Everyone in this household except guests can see and edit this list.</p>
    {#snippet entry()}
      <form
        class:weekly
        onsubmit={(event) => {
          event.preventDefault();
          if (label.trim()) submit();
        }}
      >
        <TextField
          label={weekly ? "Chore" : "Item"}
          maxlength={200}
          disabled={blocked}
          bind:value={label}
        />
        {#if weekly}
          <TextField
            type="date"
            label="Due date"
            min="0001-01-01"
            max="9999-12-31"
            required
            disabled={blocked}
            bind:value={due}
          />
          <Select
            label="Assigned to"
            {options}
            disabled={blocked}
            bind:value={assignee}
          />
        {/if}
        <Button
          type="submit"
          variant="primary"
          disabled={blocked || !label.trim() || (weekly && (!due || !assignee))}
        >
          {weekly ? "Assign weekly" : "Add"}
        </Button>
      </form>
    {/snippet}
    {#if !weekly}{@render entry()}{/if}
    <div role="status">
      {#if retry && !saving}Couldn’t confirm the change. <Button
          onclick={() => {
            if (retry) void save(retry);
          }}
        >
          Retry
        </Button>
      {:else if saving}Saving…{:else if reading}Refreshing…
      {:else if invalid}Check the details and try again.
      {:else if conflict}This item changed. Check the latest list before trying
        again.
      {:else if rows?.length === 0}Your list is empty.{/if}
    </div>
    {#if stale}<p role="alert">
        Couldn’t refresh. The list may be out of date.
      </p>{/if}
    <ul>
      {#each rows ?? [] as item (item.id)}
        {#if "title" in item}
          {@const action =
            item.assignee === null ? "Complete and take over" : "Complete"}
          <li class="chore">
            <span>
              {item.title}<small>{name(item.assignee)} · {item.due_on}</small>
            </span>
            <Button
              disabled={blocked}
              aria-label={action + " " + item.title}
              onclick={() => {
                submit(item);
              }}
            >
              {action}
            </Button>
          </li>
        {:else}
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
        {/if}
      {/each}
    </ul>
    {#if weekly}{@render entry()}{/if}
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
  .weekly {
    display: grid;
    align-items: stretch;
    grid-template-columns: minmax(0, 1fr);
  }
  .chore {
    flex-wrap: wrap;
  }
  .chore span {
    flex-basis: 50%;
  }
  small {
    display: block;
    font: var(--type-label);
  }
  header {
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
