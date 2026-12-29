<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import type { ModuleContext } from "@stube/sdk";
  import {
    Button,
    TextField,
    Select,
    Icon,
    IconButton,
    Checkbox,
    itemMenu,
  } from "@stube/ui";
  import { completeWord, type Menus } from "./item-actions.ts";
  import ItemMenus from "./ItemMenus.svelte";
  import TaskEditor from "./TaskEditor.svelte";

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
    revision: number;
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
    /** The task as it was when the change was made, to recognise a conflict. */
    item?: Row | undefined;
    /** Applies a confirmed reply. Returns true when nothing is left to refresh. */
    done?: ((reply: unknown) => boolean | undefined) | undefined;
    /** What to say when the thing to change is gone. */
    gone?: string | undefined;
    /** An edit: a conflict keeps its form and what was typed. */
    keep?: boolean | undefined;
    /** Selects what to focus once the change is confirmed and read back. */
    focus?: string | undefined;
  }
  interface Draft {
    name: string;
    due: string;
    assignee: string | undefined;
  }
  interface Notice {
    text: string;
    list?: string | undefined;
    undo?: { label: string; deletion: string } | undefined;
  }
  interface List {
    id: string;
    name: string;
    legacy: string | null;
    revision: number;
    deletable?: boolean;
    /** Who sees it. Older servers have only lists of the household and send none. */
    kind?: "shared" | "private";
  }
  const api = "/api/tasks/v1/";
  const gone = "That task was already removed.";
  let route = $state(untrack(() => ctx.route.path));
  let lists = $state<List[]>([]);
  function resolveList(path: string) {
    if (path.startsWith("/lists/")) {
      const id = path.slice(7).replace(/^stube:tasks:list:/, "");
      return lists.find((list) => list.id === id);
    }
    return (
      lists.find(
        (list) => list.legacy === (path === "/chores" ? "chores" : "shopping"),
      ) ??
      // A guest has no list of the household.
      (shared.length === 0 ? lists[0] : undefined)
    );
  }
  const own = $derived(lists.filter((list) => list.kind === "private"));
  const shared = $derived(lists.filter((list) => list.kind !== "private"));
  const groups = $derived(
    own.length
      ? [
          { title: "Only you", lists: own },
          { title: "Shared with the household", lists: shared },
        ].filter((group) => group.lists.length)
      : [{ title: "Lists", lists: shared }],
  );
  const selected = $derived(resolveList(route));
  const mine = $derived(selected?.kind === "private");
  let editing = $state<List | "new">();
  let edited = $state.raw<Row>();
  /** The group the open task was in: it stays there, so its form isn't rebuilt. */
  let editedDone = false;
  let changed = $state("");
  let focusNext = $state<string>();
  let notice = $state.raw<Notice>();
  let message = $state("");
  let root: HTMLElement | undefined = $state();
  let title = $state("");
  const nameTooLong = $derived(Array.from(title.trim()).length > 80);
  let weekly = $state(false);
  function openList(id: string) {
    ctx.navigate("/lists/stube:tasks:list:" + id);
  }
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
    editing = undefined;
    edited = undefined;
    changed = "";
    focusNext = undefined;
    message = "";
    title = "";
    weekly = false;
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
  const locked = $derived(saving || !!retry);
  let reading = $state(false);
  const nameBlocked = $derived(
    locked || reading || stale || !title.trim() || nameTooLong,
  );
  let generation = 0;
  const blocked = $derived(!rows || reading || saving || !!retry || stale);
  // The target stays disabled until the read that follows a change ends.
  $effect(() => {
    if (!focusNext || blocked) return;
    root?.querySelector<HTMLElement>(focusNext)?.focus();
    focusNext = undefined;
  });
  const isDone = (row: Row) => "checked" in row && row.checked;
  const described = (row: Row) =>
    "title" in row
      ? "“" +
        row.title +
        "”, " +
        (mine ? "" : name(row.assignee) + ", ") +
        row.due_on
      : "“" + row.label + "”" + (row.checked ? ", completed" : "");

  function clear() {
    generation++;
    denied = true;
    lists = [];
    notice = undefined;
    reset();
    retry = undefined;
  }
  interface Failure {
    status: number;
    type?: string | undefined;
  }
  async function request(path: string, init?: RequestInit, read?: number) {
    const response = await ctx.api.fetch(path, { ...init, signal: ctx.signal });
    if (read !== undefined && read !== generation)
      throw new Error("Superseded read");
    const { status } = response;
    // A missing task or list is not lost access; only the lists themselves are.
    if (status === 401 || status === 403) clear();
    else if (status === 404 && path.startsWith(api + "lists") && !init) clear();
    if (!response.ok) {
      const problem = (await response.json().catch(() => ({}))) as {
        type?: string;
      };
      const failure: Failure = { status, type: problem.type };
      throw new Error(response.statusText, { cause: failure });
    }
    return response;
  }
  async function pages<T>(base: string, current: number) {
    const items: T[] = [];
    let path = base;
    while (path) {
      const response = await request(path, undefined, current);
      const page = (await response.json()) as {
        items: T[];
        next_cursor: string | null;
      };
      if (current !== generation) throw new Error("Superseded read");
      items.push(...page.items);
      path = page.next_cursor
        ? base +
          (base.includes("?") ? "&" : "?") +
          "cursor=" +
          encodeURIComponent(page.next_cursor)
        : "";
    }
    return items;
  }
  async function refresh() {
    if (denied) return;
    const current = ++generation;
    reading = true;
    try {
      const loaded = await pages<List>(api + "lists", current);
      if (current !== generation) return;
      lists = loaded;
      if (!selected) {
        rows = undefined;
        stale = false;
        return;
      }
      // The most rows the server gives at once.
      const filter =
        "?list_id=" + encodeURIComponent(selected.id) + "&limit=200";
      const [simple, recurring, roster] = await Promise.all([
        pages<Item>(api + "shopping" + filter, current),
        pages<Chore>(api + "chores" + filter, current),
        // Nobody else can do a task in a list that only its owner sees.
        mine
          ? { items: [] }
          : request("/api/v1/household/members", undefined, current).then(
              async (response) =>
                (await response.json()) as { items: Member[] },
            ),
      ]);
      if (current !== generation) return;
      const items = [...simple, ...recurring];
      members = roster.items.filter((m) =>
        ["owner", "admin", "member"].includes(m.role),
      );
      const eligible = new Set(members.map((m) => m.id));
      if (assignee && !eligible.has(assignee)) assignee = undefined;
      // A member may have left between the chore and roster reads.
      for (const row of items) {
        if (
          !mine &&
          "assignee" in row &&
          row.assignee &&
          !eligible.has(row.assignee)
        )
          row.assignee = null;
      }
      rows = items;
      stale = false;
      // Removed elsewhere while being edited: there is no row left to hold the form.
      if (edited && !items.some((row) => row.id === edited?.id)) {
        edited = undefined;
        message = gone;
      }
    } catch {
      if (current === generation) stale = true;
    } finally {
      if (current === generation) reading = false;
    }
  }
  function submit(item?: Row) {
    if (blocked || !selected) return;
    const base =
      api + ((item ? "title" in item : weekly) ? "chores" : "shopping");
    const person = mine ? ctx.session.accountId : assignee;
    if (!item && (!label.trim() || (weekly && (!due || !person)))) return;
    const purchase = item && "checked" in item;
    let body;
    if (item) {
      body =
        "checked" in item
          ? { checked: !item.checked, revision: item.revision }
          : { due_on: item.due_on, take_over: item.assignee === null };
    } else {
      body = weekly
        ? {
            title: label.trim(),
            due_on: due,
            assignee: person,
            list_id: selected.id,
          }
        : { label: label.trim(), list_id: selected.id };
    }
    if (item)
      send(
        base + "/" + item.id + (purchase ? "/checked" : "/complete"),
        purchase ? "PUT" : "POST",
        body,
        { item, gone },
      );
    else
      send(base, "POST", body, {
        gone: "That list was removed.",
        done: () => {
          weekly = false;
          label = "";
          due = "";
          assignee = undefined;
          return false;
        },
      });
  }
  const taskPath = (row: Row) =>
    api + ("title" in row ? "chores/" : "shopping/") + row.id;
  const taskName = (row: Row) => ("title" in row ? row.title : row.label);
  async function closeEditor() {
    const id = edited?.id;
    edited = undefined;
    await tick();
    root?.querySelector<HTMLElement>(`[data-edit="${id ?? ""}"]`)?.focus();
  }
  function saveTask(row: Row, draft: Draft) {
    const revision = row.revision;
    const body =
      "title" in row
        ? {
            title: draft.name,
            due_on: draft.due,
            assignee: draft.assignee,
            revision,
          }
        : { label: draft.name, revision };
    send(taskPath(row), "PUT", body, {
      item: row,
      gone,
      keep: true,
      focus: '[data-edit="' + row.id + '"]',
      done: () => {
        edited = undefined;
        return false;
      },
    });
  }
  function removed(
    text: string,
    label: string,
    list: string,
    gone: (row: Row) => boolean,
  ) {
    return (reply: unknown) => {
      const { deletion_id } = reply as { deletion_id: string };
      edited = undefined;
      rows = rows?.filter((row) => !gone(row));
      notice = { text, list, undo: { label, deletion: deletion_id } };
      return false;
    };
  }
  function deleteTask(row: Row) {
    if (!selected) return;
    const path = taskPath(row) + "?revision=" + String(row.revision);
    send(path, "DELETE", undefined, {
      item: row,
      gone,
      focus: "[data-undo]",
      done: removed(
        "Deleted “" + taskName(row) + "”.",
        "Undo delete",
        selected.id,
        (other) => other.id === row.id,
      ),
    });
  }
  function editTask(row: Row) {
    edited = row;
    editedDone = isDone(row);
    changed = "";
  }
  function editList(list: List) {
    editing = list;
    title = list.name;
    changed = "";
  }
  let menus = $state<Menus>();
  function clearCompleted() {
    if (!selected) return;
    const list = selected.id;
    send(
      api + "shopping/clear-completed",
      "POST",
      { list_id: list },
      {
        gone: "That list was removed.",
        focus: "[data-undo]",
        done: (reply) => {
          // Others may have changed the list since this screen read it.
          const { count } = reply as { count: number };
          if (!count) {
            notice = { text: "There was nothing left to clear.", list };
            return false;
          }
          const text =
            "Cleared " +
            String(count) +
            (count === 1 ? " completed task." : " completed tasks.");
          return removed(
            text,
            "Undo clear",
            list,
            (row) => "checked" in row && row.checked,
          )(reply);
        },
      },
    );
  }
  function undo(deletion: string) {
    send(api + "deletions/" + deletion + "/restore", "POST", undefined, {
      gone: "Undo is no longer possible.",
      done: () => false,
    });
  }
  function deleteList(list: List) {
    const path = api + "lists/" + list.id + "?revision=";
    send(path + String(list.revision), "DELETE", undefined, {
      gone: "That list was already removed.",
      done: () => {
        editing = undefined;
        lists = lists.filter((other) => other.id !== list.id);
        notice = { text: "Deleted the list “" + list.name + "”." };
        ctx.navigate("/shopping");
        return true;
      },
    });
  }
  function saveName() {
    if (!editing || nameBlocked) return;
    const name = title.trim();
    if (editing === "new")
      send(
        api + "lists",
        "POST",
        { name },
        {
          done: (reply) => {
            openList((reply as List).id);
            return true;
          },
        },
      );
    else
      send(
        api + "lists/" + editing.id,
        "PUT",
        { name, revision: editing.revision },
        {
          gone: "That list was already removed.",
          keep: true,
          done: () => {
            editing = undefined;
            return false;
          },
        },
      );
  }
  function send(
    path: string,
    method: string,
    body: unknown,
    write: Omit<Write, "path" | "init">,
  ) {
    notice = undefined;
    focusNext = undefined;
    void save({
      ...write,
      path,
      init: {
        method,
        headers: {
          "Content-Type": "application/json",
          "Idempotency-Key": '"' + crypto.randomUUID() + '"',
        },
        ...(body === undefined ? {} : { body: JSON.stringify(body) }),
      },
    });
  }
  async function save(write: Write) {
    saving = true;
    retry = undefined;
    conflict = false;
    // Nothing said about an earlier attempt holds for this one.
    invalid = false;
    message = "";
    changed = "";
    let reply: unknown;
    try {
      const response = await request(write.path, write.init);
      if (write.done) reply = await response.json();
    } catch (error) {
      if (denied) return;
      const failure =
        error instanceof Error ? (error.cause as Failure | undefined) : null;
      const status = failure?.status;
      if (status === 404 && write.gone) {
        message = write.gone;
        editing = undefined;
        edited = undefined;
        await refresh();
        return;
      }
      if (failure?.type === "urn:stube:problem:tasks:list-not-empty") {
        message =
          "This list still has tasks. Delete or clear them, then try again.";
        editing = undefined;
        await refresh();
        return;
      }
      if (
        status !== undefined &&
        status >= 400 &&
        status < 500 &&
        ![408, 409, 425, 429].includes(status)
      ) {
        invalid = true;
        await refresh();
        return;
      }
      const list = write.path.startsWith(api + "lists/");
      if ((!write.item && !list) || status !== 409) {
        retry = write;
        return;
      }
      // A keyed request still in flight and a stale revision both return 409.
      retry = write;
      await refresh();
      if (
        editing &&
        editing !== "new" &&
        selected &&
        selected.revision !== editing.revision
      ) {
        retry = undefined;
        if (write.keep) {
          editing = selected;
          changed =
            "Someone else changed this list. It is now “" +
            selected.name +
            "”.";
          focusNext = "[data-editor] input";
        } else {
          editing = undefined;
          conflict = true;
        }
        return;
      }
      const original = write.item;
      const latest = rows?.find((row) => row.id === original?.id);
      if (
        !stale &&
        !reading &&
        write.keep &&
        original &&
        latest &&
        latest.revision !== original.revision
      ) {
        edited = latest;
        retry = undefined;
        changed =
          "Someone else changed this task. It is now " + described(latest) + ".";
        focusNext = "[data-editor] input";
        return;
      }
      if (
        !stale &&
        !reading &&
        original &&
        !rows?.some(
          (row) =>
            row.id === original.id && row.revision === original.revision,
        )
      ) {
        edited = undefined;
        retry = undefined;
        conflict = true;
      }
      return;
    } finally {
      saving = false;
    }
    if (denied) return;
    focusNext = write.focus;
    if (write.done?.(reply)) return;
    await refresh();
  }
  onMount(() => {
    const stop = ctx.onRouteChange((nextRoute) => {
      const next = nextRoute.path;
      if (next === route || denied) return;
      if (selected && resolveList(next)?.id === selected.id) {
        route = next;
        return;
      }
      if (saving || retry) {
        ctx.navigate(route, { replace: true });
        return;
      }
      reset();
      route = next;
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
<section aria-label="Household tasks" bind:this={root}>
  {#if denied}
    <p role="alert">You no longer have access to this list.</p>
  {:else}
    <div
      class="workspace"
      use:itemMenu={{
        items: "[data-item]",
        ask: (item, at) => menus?.ask(item, at) ?? false,
      }}
    >
      <nav aria-label="Household lists">
        <div class="wide">
          {#each groups as group (group.title)}
            <h3>{group.title}</h3>
            {#each group.lists as list (list.id)}
              <Button
                variant="quiet"
                data-item={mine && list.id === selected?.id
                  ? undefined
                  : list.id}
                aria-current={list.id === selected?.id ? "page" : undefined}
                disabled={locked}
                onclick={() => {
                  openList(list.id);
                }}
              >
                <Icon name={list.kind === "private" ? "lock" : "list"} /><span
                >
                  {list.name}
                </span>
              </Button>
            {/each}
          {/each}
        </div>
        <div class="compact">
          {#key route}
            <Select
              label="Lists"
              hideLabel
              options={[...own, ...shared].map((l) => ({
                value: l.id,
                label: l.kind === "private" ? l.name + " · Only you" : l.name,
              }))}
              value={selected?.id}
              disabled={locked}
              onchange={openList}
            />
          {/key}
        </div>
        {#if shared.length || !own.length}
          <Button
            variant="quiet"
            disabled={locked || reading || stale || !!editing || !!edited}
            onclick={() => {
              editing = "new";
              title = "";
              changed = "";
            }}
          >
            New list
          </Button>
        {/if}
      </nav>
      <article>
        <header>
          <h2 data-item={mine ? undefined : selected?.id}>
            {selected?.name ?? "Tasks"}
          </h2>
          {#if selected && !mine}<Button
              variant="quiet"
              size="sm"
              disabled={blocked || !!editing || !!edited}
              onclick={() => {
                editList(selected);
              }}
            >
              Edit list
            </Button>{/if}
          <Button
            variant="quiet"
            size="sm"
            disabled={saving}
            onclick={() => void refresh()}
          >
            Refresh
          </Button>
        </header>
        <p>
          {#if mine && !editing}
            <Icon name="lock" size="sm" /> Only you can see and edit the tasks in this
            list.
          {:else if selected ?? editing}
            <Icon name="household" size="sm" /> Everyone in this household except guests
            can see and edit {own.length ? "this list" : "these lists"}.
          {/if}
        </p>
        {#if editing}
          {#if changed}<p role="alert">{changed}</p>{/if}
          <form
            data-editor
            onsubmit={(e) => {
              e.preventDefault();
              saveName();
            }}
          >
            <div class="grow">
              <TextField
                label="List name"
                error={nameTooLong ? "Use 80 characters or fewer." : undefined}
                disabled={locked}
                bind:value={title}
              />
            </div>
            {#if editing !== "new" && editing.deletable}
              <Button
                variant="quiet"
                disabled={locked || reading || stale}
                onclick={() => {
                  if (editing && editing !== "new") deleteList(editing);
                }}
              >
                Delete list
              </Button>
            {/if}
            <Button disabled={locked} onclick={() => (editing = undefined)}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={nameBlocked}>
              {editing === "new" ? "Create" : "Save"}
            </Button>
          </form>
        {:else if selected}
          <form
            onsubmit={(e) => {
              e.preventDefault();
              submit();
            }}
          >
            <div class="grow">
              <TextField
                label="Task"
                placeholder="What needs doing?"
                maxlength={200}
                disabled={blocked}
                bind:value={label}
              />
            </div>
            <Button
              type="submit"
              variant="primary"
              disabled={blocked ||
                !label.trim() ||
                (weekly && (!due || (!mine && !assignee)))}
            >
              Add
            </Button>
            <div class="details">
              <Checkbox
                label="Repeat weekly"
                disabled={blocked}
                bind:checked={weekly}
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
                {#if !mine}
                  <Select
                    label="Assigned to"
                    {options}
                    disabled={blocked}
                    bind:value={assignee}
                  />
                {/if}
              {/if}
            </div>
          </form>
        {:else if !reading && !stale}
          <p>Choose a list to see its tasks.</p>
        {/if}
        <div role="status">
          {#if notice && (!notice.list || notice.list === selected?.id)}
            <p>
              {notice.text}
              {#if notice.undo}
                {@const offer = notice.undo}
                <Button
                  variant="quiet"
                  size="sm"
                  data-undo
                  disabled={blocked}
                  onclick={() => {
                    undo(offer.deletion);
                  }}
                >
                  {offer.label}
                </Button>
              {/if}
            </p>
          {/if}
          {#if retry && !saving}Couldn’t confirm the change. <Button
              onclick={() => {
                if (retry) void save(retry);
              }}
            >
              Retry
            </Button>
          {:else if saving}Saving…{:else if reading}Refreshing…
          {:else if invalid}Check the details and try again.
          {:else if message}{message}
          {:else if conflict}This list changed. Check the latest version before
            trying again.
          {:else if rows?.length === 0 && !editing}Your list is empty.{/if}
        </div>
        {#if stale}<p role="alert">
            Couldn’t refresh. The list may be out of date.
          </p>{/if}
        {#each [false, true] as done (done)}
          {@const group =
            rows?.filter(
              (row) =>
                (row.id === edited?.id ? editedDone : isDone(row)) === done,
            ) ?? []}
          {#if group.length}
            {#if done}
              <div class="completed">
                <h3>Completed ({group.length})</h3>
                {#if group.some((row) => "checked" in row)}
                  <Button
                    variant="quiet"
                    size="sm"
                    disabled={blocked || !!editing || !!edited}
                    onclick={clearCompleted}
                  >
                    Clear completed
                  </Button>
                {/if}
              </div>
            {/if}
            <ul>
              {#each group as item (("title" in item ? "weekly" : "once") + item.id)}
                {@const title = "title" in item ? item.title : item.label}
                {@const action = completeWord(item)}
                <li data-item={edited?.id === item.id ? undefined : item.id}>
                  {#if edited?.id === item.id}
                    <TaskEditor
                      initial={{
                        name: title,
                        due: "due_on" in edited ? edited.due_on : "",
                        assignee:
                          "assignee" in edited
                            ? (edited.assignee ?? undefined)
                            : undefined,
                      }}
                      weekly={"title" in edited}
                      options={mine ? undefined : options}
                      note={changed}
                      disabled={locked}
                      saveDisabled={blocked}
                      onsave={(draft: Draft) => {
                        if (edited) saveTask(edited, draft);
                      }}
                      ondelete={() => {
                        if (edited) deleteTask(edited);
                      }}
                      oncancel={() => void closeEditor()}
                    />
                  {:else}
                    <span class:done>
                      {title}
                      {#if "title" in item}<small>
                          Weekly · {mine ? "" : name(item.assignee) + " · "}{item.due_on}
                        </small>{/if}
                    </span>
                    <Button
                      variant="quiet"
                      disabled={blocked || !!editing || !!edited}
                      aria-label={action + " " + title}
                      onclick={() => {
                        submit(item);
                      }}
                    >
                      <Icon name={done ? "restore" : "check"} size="sm" />{action}
                    </Button>
                    <IconButton
                      icon="more"
                      label={"Edit " + title}
                      data-edit={item.id}
                      disabled={blocked || !!editing || !!edited}
                      onclick={() => {
                        editTask(item);
                      }}
                    />
                  {/if}
                </li>
              {/each}
            </ul>
          {/if}
        {/each}
      </article>
    </div>
    <ItemMenus
      bind:this={menus}
      tasks={rows ?? []}
      {lists}
      current={selected}
      busy={locked || !!editing || !!edited}
      ready={!blocked}
      complete={submit}
      edit={editTask}
      remove={deleteTask}
      open={openList}
      {editList}
      removeList={(list: List) => {
        editing = list;
        deleteList(list);
      }}
    />
  {/if}
</section>

<style>
  section {
    height: 100%;
    container-type: inline-size;
    color: var(--ink);
    font: var(--type-body);
    overflow-wrap: anywhere;
    overflow: auto;
    background: var(--surface);
  }
  .workspace {
    display: grid;
    grid-template-columns: minmax(12rem, 24%) minmax(0, 1fr);
    height: 100%;
  }
  nav {
    padding: var(--space-3);
    background: var(--surface-sunken);
    overflow: auto;
  }
  .wide {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-1);
    margin-bottom: var(--space-3);
  }
  .wide :global(button) {
    justify-content: start;
    height: auto;
    min-height: var(--control-md);
    text-align: left;
  }
  .wide :global([aria-current]) {
    background: var(--accent-soft);
    color: var(--accent-ink);
  }
  .compact {
    display: none;
  }
  article {
    padding: var(--space-6);
    overflow: auto;
  }
  header,
  form,
  li,
  .details,
  p {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  header,
  form,
  .details {
    flex-wrap: wrap;
  }
  h2,
  h3,
  p,
  ul {
    margin: 0;
  }
  h2 {
    font: var(--type-title);
    flex: 1;
  }
  h3 {
    font: var(--type-label);
    padding: var(--space-3);
    color: var(--ink-muted);
  }
  p,
  small,
  [role="status"] {
    font: var(--type-label);
    color: var(--ink-muted);
    margin-block: var(--space-2);
  }
  form {
    align-items: end;
    margin-block: var(--space-5);
  }
  .grow {
    flex: 1 1 9rem;
    min-width: 0;
  }
  .details {
    flex-basis: 100%;
    gap: var(--space-3);
    margin-top: var(--space-1);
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
  small {
    display: block;
  }
  .completed {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
  }
  .done {
    text-decoration: line-through;
    color: var(--ink-muted);
  }
  @container (max-width: 40rem) {
    .workspace {
      display: block;
    }
    .wide {
      display: none;
    }
    nav {
      display: flex;
      align-items: center;
      gap: var(--space-2);
      overflow: visible;
    }
    .compact {
      display: block;
      flex: 1;
      min-width: 0;
    }
    article {
      padding: var(--space-4);
      overflow: visible;
    }
    li {
      flex-wrap: wrap;
    }
  }
</style>
