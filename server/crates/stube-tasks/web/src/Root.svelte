<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import { createApiClient, type ApiAnswer } from "@stube/sdk/client";
  import type { components, paths } from "@stube/sdk/openapi";
  import {
    Button,
    TextField,
    Select,
    Icon,
    IconButton,
    Checkbox,
    Dialog,
    formAboveKeyboard,
    RadioGroup,
    RestoreDialog,
    ShareDialog,
    itemMenu,
    listMembers,
    sharesWithMe,
    youAnd,
  } from "@stube/ui";
  import { changes, completeWord, onPhone, type Menus } from "./item-actions.ts";
  import ItemMenus from "./ItemMenus.svelte";
  import Recent from "./Recent.svelte";
  import TaskEditor from "./TaskEditor.svelte";
  import { pastedItems, refusal } from "./pasted.ts";

  let { ctx }: { ctx: ModuleContext } = $props();
  const uid = $props.id();
  type Schemas = components["schemas"];
  type Item = Schemas["ShoppingItem"];
  type Chore = Schemas["WeeklyChore"];
  type Member = Schemas["HouseholdMember"];
  type Row = Item | Chore;
  /** A retry with the same key is the same request. */
  interface Once {
    "Idempotency-Key": string;
  }
  interface Write {
    /** Sends it; what it answers applies the reply, and is true when nothing is left to refresh. */
    send: () => Promise<() => boolean | undefined>;
    /** The task as it was when the change was made, to recognise a conflict. */
    item?: Row | undefined;
    /** What to say when the thing to change is gone. */
    gone?: string | undefined;
    /** What to say when somebody else was faster to get it. */
    taken?: string | undefined;
    /** An edit: a conflict keeps its form and what was typed. */
    keep?: boolean | undefined;
    /** It changes a list, not a task. */
    list?: boolean | undefined;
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
  type List = Schemas["TaskList"];
  const client = untrack(() => createApiClient<paths>(ctx.api));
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
  /** Whether only the person themselves sees a list. */
  const isMine = (list?: List) => list?.seen_by === "you";
  const isChosen = (list?: List) => list?.seen_by === "people";
  /** Whether the person added it, and shares, renames and deletes it. */
  const owns = (list?: List) =>
    list?.kind === "added" && list.owner === ctx.session.accountId;
  /** Somebody else added it and lets this person see it. */
  const ofOther = (list?: List) => list?.kind === "added" && !owns(list);
  /** Its owner has left, and the others go on using it. */
  const ownerless = (list?: List) => list?.kind === "added" && !list.owner;
  const own = $derived(lists.filter(isMine));
  const chosen = $derived(lists.filter(isChosen));
  const shared = $derived(
    lists.filter((list) => !isMine(list) && !isChosen(list)),
  );
  const ordered = $derived([...own, ...chosen, ...shared]);
  const groups = $derived(
    own.length || chosen.length
      ? [
          { title: "Only you", lists: own },
          { title: "Shared with some people", lists: chosen },
          { title: "Shared with the household", lists: shared },
        ].filter((group) => group.lists.length)
      : [{ title: "Lists", lists: shared }],
  );
  const selected = $derived(resolveList(route));
  const mine = $derived(isMine(selected));
  /** Somebody else only lets the person see it. */
  const looks = $derived(!changes(selected));
  /** Private keeps its name and stays, and one of somebody else is theirs to name. */
  const fixed = $derived(selected?.kind === "private" || ofOther(selected));
  /** The people of the household, once a list is about more than this person. */
  let names = $state.raw<ReadonlyMap<string, string>>(new Map());
  /** The shares that name this person, by list. */
  let shares = $state.raw<ReadonlyMap<string, string>>(new Map());
  let sharing = $state.raw<List>();
  let leaving = $state.raw<List>();
  let taking = $state.raw<List>();
  const idOf = (list: List) => "stube:tasks:added:" + list.id;
  const ownerOf = (list: List) =>
    (list.owner && names.get(list.owner)) ?? "Its owner";
  const peopleOf = ({ people }: List) =>
    youAnd(
      people?.length,
      (people ?? []).flatMap((id) => names.get(id) ?? []),
    );
  /** Without an answer the page counts the others, and does not offer to leave a list. */
  async function learn(all: List[]) {
    const { api, signal } = ctx;
    const ids = all.flatMap((list) => [
      ...(ofOther(list) && list.owner ? [list.owner] : []),
      ...(list.people ?? []),
    ]);
    const known = () => !denied && !signal.aborted;
    if (!ids.every((id) => names.has(id)))
      listMembers(api, signal).then(
        (all) => {
          if (known())
            names = new Map(all.map((one) => [one.id, one.display_name]));
        },
        () => undefined,
      );
    if (!all.some(ofOther)) return;
    try {
      const mine = (await sharesWithMe(api, signal)).filter(
        ({ subject }) => subject === ctx.session.accountId,
      );
      if (known())
        shares = new Map(mine.map(({ id, object }) => [object.id, id]));
    } catch {
      // The next refresh asks again.
    }
  }
  let editing = $state<List | "new">();
  /** Who will see the new list. */
  let kind = $state<"added" | "shared">("added");
  /** An added list that is about to be deleted with its tasks. */
  let deleting = $state.raw<List>();
  /** What the person can restore, and whether they are choosing from it. */
  let deleted = $state.raw<List[]>([]);
  let restoring = $state(false);
  /** Whether the person looks at what was deleted from the open list. */
  let recent = $state(false);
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
    deleting = undefined;
    restoring = false;
    recent = false;
    sharing = undefined;
    leaving = undefined;
    edited = undefined;
    moving = undefined;
    changed = "";
    focusNext = undefined;
    message = "";
    title = "";
    weekly = false;
    members = [];
    due = "";
    assignee = undefined;
    label = "";
    many = undefined;
    stale = false;
    conflict = false;
    invalid = false;
  }
  let rows = $state<Row[]>();
  let label = $state("");
  /** Several tasks pasted at once, one on each line. */
  let many = $state<string>();
  const items = $derived(many === undefined ? [] : pastedItems(many));
  const tooMuch = $derived(refusal(items));
  async function paste(event: ClipboardEvent) {
    const text = event.clipboardData?.getData("text/plain") ?? "";
    const found = pastedItems(text);
    if (many !== undefined || found.length < 2) return;
    event.preventDefault();
    many = [...pastedItems(label), ...found].join("\n");
    label = "";
    weekly = false;
    await tick();
    root?.querySelector<HTMLElement>("[data-new] textarea")?.focus();
  }
  async function keepOne() {
    many = undefined;
    await tick();
    root?.querySelector<HTMLElement>("[data-new] input")?.focus();
  }
  function addMany() {
    if (blocked || !selected || !items.length || tooMuch) return;
    const { signal } = ctx;
    const body = { labels: items, list_id: selected.id };
    send(
      (header) =>
        client.POST("/api/tasks/v1/shopping/batch", {
          params: { header },
          body,
          signal,
        }),
      {
        gone: "That list was removed.",
        focus: "[data-new] input",
        done: () => {
          many = undefined;
          return false;
        },
      },
    );
  }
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
    deleted = [];
    names = new Map();
    shares = new Map();
    notice = undefined;
    reset();
    retry = undefined;
  }
  /** What was answered. `read` is the generation of a read; an older one says nothing. */
  async function answered<T>(
    asked: Promise<ApiAnswer<T>>,
    read?: number,
    ofLists = false,
  ) {
    const superseded = () => read !== undefined && read !== generation;
    try {
      const { data } = await asked;
      if (superseded()) throw new Error("Superseded read");
      return data;
    } catch (error) {
      if (superseded()) throw new Error("Superseded read", { cause: error });
      const status = error instanceof ProblemError ? error.status : 0;
      // A missing task or list is not lost access; only the lists themselves are.
      // A refused change can be about a list of somebody else. The next read tells.
      const partly = status === 403 && read === undefined && lists.some(ofOther);
      if (
        ([401, 403].includes(status) && !partly) ||
        (status === 404 && ofLists)
      )
        clear();
      throw error;
    }
  }
  async function pages<T>(
    read: (
      after: { cursor?: string },
    ) => Promise<ApiAnswer<{ items: T[]; next_cursor: string | null }>>,
    current: number,
    ofLists = false,
  ) {
    const items: T[] = [];
    let after: { cursor?: string } | undefined = {};
    while (after) {
      const page: { items: T[]; next_cursor: string | null } = await answered(
        read(after),
        current,
        ofLists,
      );
      items.push(...page.items);
      after = page.next_cursor ? { cursor: page.next_cursor } : undefined;
    }
    return items;
  }
  async function refresh() {
    if (denied) return;
    const current = ++generation;
    reading = true;
    try {
      const { signal } = ctx;
      const [loaded, removed] = await Promise.all([
        pages(
          (query) =>
            client.GET("/api/tasks/v1/lists", { params: { query }, signal }),
          current,
          true,
        ),
        pages(
          (after) =>
            client.GET("/api/tasks/v1/lists", {
              params: { query: { ...after, deleted: true } },
              signal,
            }),
          current,
          true,
        ),
      ]);
      if (current !== generation) return;
      lists = loaded;
      deleted = removed;
      void learn(loaded);
      if (!selected) {
        rows = undefined;
        stale = false;
        return;
      }
      // The most rows the server gives at once.
      const query = { list_id: selected.id, limit: 200 };
      const [simple, recurring, roster] = await Promise.all([
        pages(
          (after) =>
            client.GET("/api/tasks/v1/shopping", {
              params: { query: { ...query, ...after } },
              signal,
            }),
          current,
        ),
        pages(
          (after) =>
            client.GET("/api/tasks/v1/chores", {
              params: { query: { ...query, ...after } },
              signal,
            }),
          current,
        ),
        // Nobody else can do a task in a list that only its owner sees.
        mine
          ? { items: [] }
          : answered(
              client.GET("/api/v1/household/members", { signal }),
              current,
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
    const { signal } = ctx;
    const list_id = selected.id;
    if (item && "checked" in item) {
      const body = { checked: !item.checked, revision: item.revision };
      send(
        (header) =>
          client.PUT("/api/tasks/v1/shopping/{id}/checked", {
            params: { path: { id: item.id }, header },
            body,
            signal,
          }),
        { item, gone },
      );
      return;
    }
    if (item) {
      const body = { due_on: item.due_on, take_over: item.assignee === null };
      send(
        (header) =>
          client.POST("/api/tasks/v1/chores/{id}/complete", {
            params: { path: { id: item.id }, header },
            body,
            signal,
          }),
        { item, gone },
      );
      return;
    }
    const text = label.trim();
    const person = mine ? ctx.session.accountId : assignee;
    if (!text) return;
    const write = {
      gone: "That list was removed.",
      focus: "[data-new] input",
      done: () => {
        weekly = false;
        label = "";
        due = "";
        assignee = undefined;
        return false;
      },
    };
    if (!weekly) {
      const body = { label: text, list_id };
      send(
        (header) =>
          client.POST("/api/tasks/v1/shopping", {
            params: { header },
            body,
            signal,
          }),
        write,
      );
      return;
    }
    if (!due || !person) return;
    const body = { title: text, due_on: due, assignee: person, list_id };
    send(
      (header) =>
        client.POST("/api/tasks/v1/chores", {
          params: { header },
          body,
          signal,
        }),
      write,
    );
  }
  const taskName = (row: Row) => ("title" in row ? row.title : row.label);
  async function closeEditor() {
    const id = edited?.id;
    edited = undefined;
    await tick();
    root?.querySelector<HTMLElement>(`[data-edit="${id ?? ""}"]`)?.focus();
  }
  function saveTask(row: Row, draft: Draft) {
    const { signal } = ctx;
    const revision = row.revision ?? 0;
    const params = { path: { id: row.id } };
    const write = {
      item: row,
      gone,
      keep: true,
      focus: '[data-edit="' + row.id + '"]',
      done: () => {
        edited = undefined;
        return false;
      },
    };
    if ("title" in row) {
      const body = {
        title: draft.name,
        due_on: draft.due,
        // Only a list that nobody else sees has a form without this field.
        assignee: draft.assignee ?? ctx.session.accountId ?? "",
        revision,
      };
      send(
        (header) =>
          client.PUT("/api/tasks/v1/chores/{id}", {
            params: { ...params, header },
            body,
            signal,
          }),
        write,
      );
    } else {
      const body = { label: draft.name, revision };
      send(
        (header) =>
          client.PUT("/api/tasks/v1/shopping/{id}", {
            params: { ...params, header },
            body,
            signal,
          }),
        write,
      );
    }
  }
  function removed(
    text: string,
    label: string,
    list: string,
    gone: (row: Row) => boolean,
  ) {
    return ({ deletion_id }: Schemas["TaskDeletion"]) => {
      edited = undefined;
      rows = rows?.filter((row) => !gone(row));
      notice = { text, list, undo: { label, deletion: deletion_id } };
      return false;
    };
  }
  function deleteTask(row: Row) {
    if (!selected) return;
    const { signal } = ctx;
    const params = {
      path: { id: row.id },
      query: { revision: row.revision ?? 0 },
    };
    const remove = (header: Once) =>
      "title" in row
        ? client.DELETE("/api/tasks/v1/chores/{id}", {
            params: { ...params, header },
            signal,
          })
        : client.DELETE("/api/tasks/v1/shopping/{id}", {
            params: { ...params, header },
            signal,
          });
    send(remove, {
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
  /** A move that changes who sees a task or whose it is, until the person agreed. */
  let moving = $state.raw<{ row: Row; to: List }>();
  function movesTo(row: Row, id: string) {
    const to = lists.find((list) => list.id === id);
    if (!to) return;
    const others = [to, selected].some((list) => isMine(list) || isChosen(list));
    if ((others && !(mine && isMine(to))) || becomesMine(row, to))
      moving = { row, to };
    else moveTask(row, to);
  }
  /** Whether the person of a weekly task cannot use the new list. */
  const becomesMine = (row: Row, to: List) =>
    "title" in row &&
    !mine &&
    row.assignee !== ctx.session.accountId &&
    (row.assignee === null ||
      isMine(to) ||
      (isChosen(to) &&
        ![to.owner, ...(to.people ?? [])].includes(row.assignee)));
  /** Who gains and who loses sight of a task that moves there. */
  const seenIn = (to: List) =>
    isMine(to)
      ? "Only you will see it. It disappears for the others."
      : isChosen(to)
        ? peopleOf(to) +
          " will see it." +
          (mine ? "" : " It disappears for everyone else.")
        : mine || isChosen(selected)
          ? "Everyone in your household except guests will see" +
            (to.kind === "added" ? " it." : " and can change it.")
          : "";
  function moveTask(row: Row, to: List) {
    moving = undefined;
    const { signal } = ctx;
    const params = { path: { id: row.id } };
    const body = { list_id: to.id, revision: row.revision ?? 0 };
    const write = {
      item: row,
      gone: "That task or list was removed.",
      focus: "[data-new] input",
      done: () => {
        edited = undefined;
        rows = rows?.filter((other) => other.id !== row.id);
        notice = {
          text: "Moved “" + taskName(row) + "” to " + to.name + ".",
          list: selected?.id,
        };
        return false;
      },
    };
    if ("title" in row)
      send(
        (header) =>
          client.POST("/api/tasks/v1/chores/{id}/move", {
            params: { ...params, header },
            body,
            signal,
          }),
        write,
      );
    else
      send(
        (header) =>
          client.POST("/api/tasks/v1/shopping/{id}/move", {
            params: { ...params, header },
            body,
            signal,
          }),
        write,
      );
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
      (header) =>
        client.POST("/api/tasks/v1/shopping/clear-completed", {
          params: { header },
          body: { list_id: list },
          signal: ctx.signal,
        }),
      {
        gone: "That list was removed.",
        focus: "[data-undo]",
        done: (reply) => {
          // Others may have changed the list since this screen read it.
          const { count } = reply;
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
    const restore = (header: Once) =>
      client.POST("/api/tasks/v1/deletions/{id}/restore", {
        params: { path: { id: deletion }, header },
        signal: ctx.signal,
      });
    send(restore, {
      gone: "Undo is no longer possible.",
      done: () => false,
    });
  }
  /** An added list goes with its tasks, so the person agrees first. */
  function removeList(list: List) {
    if (list.kind === "added") deleting = list;
    else {
      editing = list;
      deleteList(list);
    }
  }
  function restoreList(list: List) {
    restoring = false;
    send(
      (header) =>
        client.POST("/api/tasks/v1/lists/{id}/restore", {
          params: { path: { id: list.id }, header },
          signal: ctx.signal,
        }),
      {
        gone: "“" + list.name + "” cannot be restored any more.",
        done: (back) => {
          notice = { text: "Restored the list “" + back.name + "”." };
          if (selected?.id === back.id) return false;
          openList(back.id);
          return true;
        },
      },
    );
  }
  function closeRecent(restored?: string) {
    recent = false;
    if (restored === undefined) return;
    notice = { text: "Restored “" + restored + "”.", list: selected?.id };
    focusNext = "[data-recent]";
    void refresh();
  }
  function lostRecent({ status }: ProblemError) {
    if (status !== 404) {
      clear();
      return;
    }
    recent = false;
    notice = undefined;
    message = "That list was removed.";
    void refresh();
  }
  function deleteList(list: List) {
    const { id, revision } = list;
    const remove = (header: Once) =>
      client.DELETE("/api/tasks/v1/lists/{id}", {
        params: { path: { id }, query: { revision }, header },
        signal: ctx.signal,
      });
    send(remove, {
      list: true,
      gone: "That list was already removed.",
      done: () => {
        editing = undefined;
        lists = lists.filter((other) => other.id !== list.id);
        notice = {
          text:
            "Deleted the list “" +
            list.name +
            "”." +
            (list.kind === "added" ? " You can restore it under Deleted lists." : ""),
        };
        ctx.navigate("/shopping");
        return true;
      },
    });
  }
  /** The share that names this person ends, and only its owner can give the list back. */
  function leaveList(list: List) {
    leaving = undefined;
    const id = shares.get(idOf(list));
    if (!id) return;
    const end = (header: Once) =>
      client.DELETE("/api/v1/shares/{id}", {
        params: { path: { id }, header },
        signal: ctx.signal,
      });
    send(end, {
      gone: "This list is not shared with you any more.",
      done: () => {
        notice = { text: "Left the list “" + list.name + "”." };
        if (selected?.id !== list.id || !isChosen(list)) return false;
        ctx.navigate("/shopping");
        return true;
      },
    });
  }
  function takeOver({ id, name }: List) {
    taking = undefined;
    send(
      (header) =>
        client.POST("/api/tasks/v1/lists/{id}/take-over", {
          params: { path: { id }, header },
          signal: ctx.signal,
        }),
      {
        gone: "That list was removed.",
        taken: "This list has an owner now.",
        done: () => {
          notice = { text: "The list “" + name + "” is yours now." };
          return false;
        },
      },
    );
  }
  function saveName() {
    if (!editing || nameBlocked) return;
    const name = title.trim();
    const made = kind;
    if (editing === "new")
      send(
        (header) =>
          client.POST("/api/tasks/v1/lists", {
            params: { header },
            body: { name, kind: made },
            signal: ctx.signal,
          }),
        {
          done: (made) => {
            openList(made.id);
            return true;
          },
        },
      );
    else {
      const { id, revision } = editing;
      send(
        (header) =>
          client.PUT("/api/tasks/v1/lists/{id}", {
            params: { path: { id }, header },
            body: { name, revision },
            signal: ctx.signal,
          }),
        {
          list: true,
          gone: "That list was already removed.",
          keep: true,
          done: () => {
            editing = undefined;
            return false;
          },
        },
      );
    }
  }
  function send<T>(
    ask: (header: Once) => Promise<ApiAnswer<T>>,
    {
      done,
      ...write
    }: Omit<Write, "send"> & {
      /** Applies a confirmed reply. Returns true when nothing is left to refresh. */
      done?: (reply: ApiAnswer<T>["data"]) => boolean | undefined;
    },
  ) {
    notice = undefined;
    focusNext = undefined;
    const header = { "Idempotency-Key": '"' + crypto.randomUUID() + '"' };
    void save({
      ...write,
      send: async () => {
        const reply = await answered(ask(header));
        return () => done?.(reply);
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
    let apply: () => boolean | undefined;
    try {
      apply = await write.send();
    } catch (error) {
      if (denied) return;
      const failure = error instanceof ProblemError ? error : undefined;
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
      if (status === 403) {
        message = "You cannot do this any more, so nothing was changed.";
        editing = undefined;
        edited = undefined;
        await refresh();
        return;
      }
      if (status === 409 && write.taken) {
        message = write.taken;
        await refresh();
        return;
      }
      if (status === 507) {
        message =
          "You have 20 lists of your own, which is the most that one person can have. A deleted one counts for 30 days.";
        await refresh();
        return;
      }
      if (
        status !== undefined &&
        status >= 400 &&
        status < 500 &&
        ![408, 409, 425, 429].includes(status)
      ) {
        const why = editing && failure?.errors[0]?.detail;
        if (why) message = why;
        else if (failure?.errors[0]?.pointer === "/assignee")
          message =
            "This person cannot change this list. Choose someone who can.";
        else invalid = true;
        await refresh();
        return;
      }
      if ((!write.item && !write.list) || status !== 409) {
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
    if (apply()) return;
    await refresh();
  }
  /** Settings owns app passwords, so this window never handles one. */
  function connectPhone() {
    ctx
      .openModule("system:settings", "/app-passwords?connect=tasks")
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
<section
  aria-label="Household tasks"
  bind:this={root}
  {@attach formAboveKeyboard}
>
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
                data-item={list.kind === "private" && list.id === selected?.id
                  ? undefined
                  : list.id}
                aria-current={list.id === selected?.id ? "page" : undefined}
                disabled={locked}
                onclick={() => {
                  openList(list.id);
                }}
              >
                <Icon
                  name={isMine(list)
                    ? "lock"
                    : isChosen(list)
                      ? "people"
                      : "list"}
                /><span>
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
              options={ordered.map((l) => ({
                value: l.id,
                label:
                  l.name +
                  (isMine(l)
                    ? " · Only you"
                    : ownerless(l)
                      ? " · Its owner has left"
                    : ofOther(l)
                      ? " · From " + (names.get(l.owner ?? "") ?? "someone else")
                      : isChosen(l)
                        ? " · Shared"
                        : ""),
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
              kind = "added";
              title = "";
              changed = "";
            }}
          >
            New list
          </Button>
        {/if}
        {#if deleted.length}
          <Button
            variant="quiet"
            disabled={locked || reading || stale || !!editing || !!edited}
            onclick={() => (restoring = true)}
          >
            Deleted lists
          </Button>
        {/if}
      </nav>
      <article>
        <header>
          <h2 data-item={selected?.kind === "private" ? undefined : selected?.id}>
            {selected?.name ?? "Tasks"}
          </h2>
          {#if selected && !fixed}<Button
              variant="quiet"
              size="sm"
              disabled={blocked || !!editing || !!edited}
              onclick={() => {
                editList(selected);
              }}
            >
              Edit list
            </Button>{/if}
          {#if owns(selected)}<Button
              variant="quiet"
              size="sm"
              disabled={blocked || !!editing || !!edited}
              onclick={() => (sharing = selected)}
            >
              Share
            </Button>{/if}
          {#if selected?.can_take_over}<Button
              variant="quiet"
              size="sm"
              disabled={blocked || !!editing || !!edited}
              onclick={() => (taking = selected)}
            >
              Take over list
            </Button>{/if}
          {#if selected && shares.has(idOf(selected))}<Button
              variant="quiet"
              size="sm"
              disabled={blocked || !!editing || !!edited}
              onclick={() => (leaving = selected)}
            >
              Leave list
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
          {#if editing === "new"}
            <!-- The form asks who sees it. -->
          {:else if mine}
            <Icon name="lock" size="sm" /> Only you can see {looks ? "" : "and edit "}the tasks in this
            list.
          {:else if selected?.kind === "added"}
            <Icon name={isChosen(selected) ? "people" : "household"} size="sm" />
            {isChosen(selected)
              ? peopleOf(selected)
              : "Everyone in this household except guests"} can see the tasks in this
            list.
            {#if ownerless(selected)}
              {looks ? "You can only look at it." : ""}
            {:else if looks}
              {ownerOf(selected)} lets you only look at it.
            {:else if ofOther(selected)}
              {ownerOf(selected)} can share it with more people.
            {/if}
          {:else if selected}
            <Icon name="household" size="sm" /> Everyone in this household except guests
            can see and edit {own.length || chosen.length
              ? "this list"
              : "these lists"}.
          {/if}
          {#if editing !== "new" && ownerless(selected)}
            Its owner has left.
            {selected?.can_take_over ? "You can take it over." : ""}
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
            {#if editing === "new"}
              <div class="details">
                <RadioGroup
                  legend="Who sees it"
                  options={[
                    {
                      value: "added",
                      label: "Only you",
                      disabled: locked,
                    },
                    {
                      value: "shared",
                      label: "Everyone in your household",
                      description:
                        "Except guests. They can also change the tasks and the list.",
                      disabled: locked,
                    },
                  ]}
                  bind:value={kind}
                />
              </div>
            {:else if editing.deletable}
              <Button
                variant="quiet"
                disabled={locked || reading || stale}
                onclick={() => {
                  if (editing && editing !== "new") removeList(editing);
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
        {:else if selected && !looks}
          <form
            data-new
            onpaste={(e) => void paste(e)}
            onsubmit={(e) => {
              e.preventDefault();
              if (many === undefined) submit();
              else addMany();
            }}
          >
            {#if many !== undefined}
              <div class="many">
                <TextField
                  label="Tasks, one on each line"
                  rows={8}
                  error={tooMuch}
                  disabled={blocked}
                  bind:value={many}
                />
              </div>
              <Button disabled={blocked} onclick={() => void keepOne()}>
                Cancel
              </Button>
              <Button
                type="submit"
                variant="primary"
                disabled={blocked || !items.length || !!tooMuch}
              >
                Add {items.length}
                {items.length === 1 ? "task" : "tasks"}
              </Button>
            {:else}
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
            {/if}
          </form>
        {:else if !selected && !reading && !stale}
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
                {#if !looks && group.some((row) => "checked" in row)}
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
                <li
                  data-item={looks || edited?.id === item.id
                    ? undefined
                    : item.id}
                >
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
                      lists={ordered.filter(
                        (list) => list.id !== selected?.id && changes(list),
                      )}
                      note={changed}
                      disabled={locked}
                      saveDisabled={blocked}
                      onsave={(draft: Draft) => {
                        if (edited) saveTask(edited, draft);
                      }}
                      onmove={(id: string) => {
                        if (edited) movesTo(edited, id);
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
                        </small>{:else if item.repeats_on_phone}<small
                          id="{uid}-phone-{item.id}"
                        >
                          {onPhone(item)}
                        </small>{/if}
                    </span>
                    {#if !looks}
                    <Button
                      variant="quiet"
                      disabled={blocked ||
                        !!editing ||
                        !!edited ||
                        ("checked" in item && !!item.repeats_on_phone)}
                      aria-label={action + " " + title}
                      aria-describedby={"checked" in item && item.repeats_on_phone
                        ? `${uid}-phone-${item.id}`
                        : undefined}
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
                  {/if}
                </li>
              {/each}
            </ul>
          {/if}
        {/each}
        {#if selected && rows && !editing && !edited}
          {#if !looks}
            <Button
              variant="quiet"
              size="sm"
              data-recent
              disabled={blocked}
              onclick={() => (recent = true)}
            >
              Recently deleted
            </Button>
          {/if}
          <Button variant="quiet" size="sm" onclick={connectPhone}>
            Connect a phone
          </Button>
        {/if}
      </article>
    </div>
    {#if moving}
      {@const { row, to } = moving}
      <Dialog
        bind:open={
          () => true,
          (open) => {
            if (!open) moving = undefined;
          }
        }
        title="Move “{taskName(row)}” to {to.name}?"
        description={seenIn(to) +
          ((mine || isChosen(selected) || isChosen(to)) &&
          !isMine(to) &&
          row.has_phone_notes
            ? " What you added on your phone, such as notes, goes with it."
            : "") +
          (becomesMine(row, to) ? " It becomes your task." : "")}
      >
        {#snippet actions()}
          <Button onclick={() => (moving = undefined)}>Cancel</Button>
          <Button
            variant="primary"
            onclick={() => {
              moveTask(row, to);
            }}
          >
            Move to {to.name}
          </Button>
        {/snippet}
      </Dialog>
    {/if}
    {#if deleting}
      {@const list = deleting}
      <Dialog
        bind:open={
          () => true,
          (open) => {
            if (!open) deleting = undefined;
          }
        }
        title="Delete “{list.name}”?"
        description={(list.tasks
          ? "This deletes the list with its " +
            (list.tasks === 1 ? "1 task" : String(list.tasks) + " tasks") +
            "."
          : "This deletes the list. It has no tasks.") +
          (isMine(list) ? "" : " The others no longer see it.") +
          " You can restore it for 30 days under Deleted lists." +
          (isMine(list) ? "" : " Then only you see it.")}
      >
        {#snippet actions()}
          <Button onclick={() => (deleting = undefined)}>Cancel</Button>
          <Button
            variant="danger"
            onclick={() => {
              // Closing the dialog ends `list`.
              const agreed = list;
              deleting = undefined;
              editing = agreed;
              deleteList(agreed);
            }}
          >
            Delete list
          </Button>
        {/snippet}
      </Dialog>
    {/if}
    {#if leaving}
      {@const list = leaving}
      <Dialog
        bind:open={
          () => true,
          (open) => {
            if (!open) leaving = undefined;
          }
        }
        title="Leave “{list.name}”?"
        description={isChosen(list)
          ? `You no longer see “${list.name}” and its tasks, also on your phones. ${ownerless(list) ? "It has no owner now who could share it with you again." : `Only ${list.owner && names.has(list.owner) ? ownerOf(list) : "its owner"} can share it with you again.`}`
          : `This ends only the share with your name. You still see “${list.name}”, because the whole household has it${looks ? "" : ", but you may no longer be able to change it"}.`}
      >
        {#snippet actions()}
          <Button onclick={() => (leaving = undefined)}>Cancel</Button>
          <Button
            variant="danger"
            onclick={() => {
              leaveList(list);
            }}
          >
            Leave list
          </Button>
        {/snippet}
      </Dialog>
    {/if}
    {#if taking}
      {@const list = taking}
      <Dialog
        bind:open={
          () => true,
          (open) => {
            if (!open) taking = undefined;
          }
        }
        title="Take over “{list.name}”?"
        description={`Its owner has left. You become its owner, so you can ${changes(list) ? "" : "change its tasks, and "}share, rename and delete it. Nobody else gets or loses access.`}
      >
        {#snippet actions()}
          <Button onclick={() => (taking = undefined)}>Cancel</Button>
          <Button
            variant="primary"
            onclick={() => {
              takeOver(list);
            }}
          >
            Take over list
          </Button>
        {/snippet}
      </Dialog>
    {/if}
    {#if sharing}
      {@const { id, name } = sharing}
      <ShareDialog
        {ctx}
        object={idOf(sharing)}
        collection={{ name, kind: "list", one: "task", many: "tasks" }}
        count={async () => {
          const { data } = await client.GET("/api/tasks/v1/lists", {
            signal: ctx.signal,
          });
          return data.items.find((list) => list.id === id)?.tasks;
        }}
        done={() => (sharing = undefined)}
        onchange={() => void refresh()}
      />
    {/if}
    {#if restoring}
      <RestoreDialog
        title="Deleted lists"
        description="You can restore a list for 30 days, with all its tasks. Only you see it."
        items={deleted}
        about={({ tasks = 0, restorable_until: day }: List) =>
          (tasks === 1 ? "1 task" : String(tasks) + " tasks") +
          (day
            ? ", until " +
              new Intl.DateTimeFormat(ctx.session.locale, {
                dateStyle: "long",
              }).format(new Date(day))
            : "")}
        none="You have no deleted lists."
        disabled={locked}
        onrestore={restoreList}
        onclose={() => (restoring = false)}
      />
    {/if}
    {#if recent && selected}
      <Recent
        {ctx}
        list={selected.id}
        seen={mine
          ? "Only you see this."
          : owns(selected)
            ? "The others see only what was deleted while they could see the list."
            : ofOther(selected)
              ? "You see what was deleted since the list was shared with you."
              : "Everyone who can use this list sees this."}
        done={closeRecent}
        lost={lostRecent}
      />
    {/if}
    <ItemMenus
      bind:this={menus}
      tasks={rows ?? []}
      {lists}
      current={selected}
      busy={locked || !!editing || !!edited}
      ready={!blocked}
      complete={submit}
      edit={editTask}
      move={movesTo}
      remove={deleteTask}
      open={openList}
      {editList}
      {removeList}
      {owns}
      share={(list: List) => (sharing = list)}
      takeOver={(list: List) => (taking = list)}
      leave={(list: List) =>
        shares.has(idOf(list)) ? () => (leaving = list) : undefined}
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
    flex: 1 1 9rem;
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
  .many {
    flex-basis: 100%;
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
      /* As high as what is in it, or the room for a keyboard would not follow that. */
      height: auto;
    }
    .wide {
      display: none;
    }
    nav {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: var(--space-2);
      overflow: visible;
    }
    .compact {
      display: block;
      flex: 1 1 9rem;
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
