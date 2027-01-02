<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { ProblemError, type ModuleContext, type Route } from "@stube/sdk";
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
    EmptyState,
    MenuButton,
    formAboveKeyboard,
    RadioGroup,
    RestoreDialog,
    ShareDialog,
    itemMenu,
    listMembers,
    sharesWithMe,
    provideUiTexts,
    type UiTexts,
  } from "@stube/ui";
  import { changes, listName, onPhone, type Menus } from "./item-actions.ts";
  import ItemMenus from "./ItemMenus.svelte";
  import Recent from "./Recent.svelte";
  import TaskEditor from "./TaskEditor.svelte";
  import { due as dueWords } from "./due.ts";
  import { pastedItems, refusal } from "./pasted.ts";
  import { texts } from "./texts/index.ts";
  import { ticksOf, type Row } from "./ticks.svelte.ts";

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
  const uid = $props.id();
  const t = texts();
  type Schemas = components["schemas"];
  type Member = Schemas["HouseholdMember"];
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
  const gone = t.problems.taskGone;
  const MORE = "[data-more] button";
  let route = $state(untrack(() => ctx.route.path));
  /** The task that an address names beside its list, as `/lists/<list>?task=<id>`. */
  const named = ({ query }: Route) => query.get("task") ?? undefined;
  /** The one to show as soon as its row is there. */
  let wanted = untrack(() => named(ctx.route));
  /** The one that is shown, until the person does something. */
  let marked = $state<string>();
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
          { title: t.groups.you, lists: own },
          { title: t.groups.people, lists: chosen },
          { title: t.groups.household, lists: shared },
        ].filter((group) => group.lists.length)
      : [{ title: t.groups.all, lists: shared }],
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
  const ownerOf = ({ owner }: List) => (owner ? names.get(owner) : undefined);
  const peopleOf = ({ people }: List) =>
    t.audience.people(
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
  /** The list whose sentence about who sees it is open on a phone. */
  let told = $state<string>();
  let message = $state("");
  /** The task that `message` says is gone. */
  let missing: string | undefined;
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
    return options.find((o) => o.value === id)?.label ?? t.task.unassigned;
  }
  function reset() {
    rows = undefined;
    marked = undefined;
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
  /** Somebody is at the field for a new task, which shows its choices. */
  let adding = $state(false);
  let adder: HTMLElement | undefined = $state();
  /** After the click: what it was aimed at does not move away under it. */
  function leaveAdder(event: Event) {
    if (!event.composedPath().includes(adder as EventTarget)) adding = false;
  }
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
    void send(
      (header) =>
        client.POST("/api/tasks/v1/shopping/batch", {
          params: { header },
          body,
          signal,
        }),
      {
        gone: t.problems.listGone,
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
  const host = {
    prepare: completion,
    name: (row: Row) => taskName(row),
    isDone: (row: Row) => isDone(row),
    refusal: whyNot,
    unchanged: async (row: Row, list: string) => {
      const same = (one: Row) =>
        one.id === row.id && one.revision === row.revision;
      if (!denied && list === selected?.id) {
        await refresh(true);
        return stale || !!rows?.some(same);
      }
      // The list is not open any more.
      try {
        return (await rowsOf(list)).some(same);
      } catch {
        return true;
      }
    },
    read: () => refresh(),
    sayRefused: (name: string, why: string) => {
      ctx.toast(t.complete.refused(name, why), { kind: "error" });
    },
    sayLost: (name: string, waiting: number, run: () => void) => {
      ctx.toast(t.complete.lost(name, waiting), {
        kind: "error",
        action: { label: t.state.retry, run },
      });
    },
    denied: t.problems.denied,
  };
  // The windows of a page share their access to the server.
  const ticks = untrack(() => ticksOf(ctx.api, host));
  const ticking = $derived(ticks.moving || !!ticks.lost);
  /** Another list opens only after this. It can open while ticks are sent. */
  const busy = $derived(saving || !!retry);
  const locked = $derived(busy || ticking);
  let reading = $state(false);
  const nameBlocked = $derived(
    locked || reading || stale || !title.trim() || nameTooLong,
  );
  let generation = 0;
  const blocked = $derived(!rows || reading || locked || stale);
  // The target stays disabled until the read that follows a change ends.
  $effect(() => {
    if (!focusNext || blocked) return;
    root?.querySelector<HTMLElement>(focusNext)?.focus();
    focusNext = undefined;
  });
  /** Shows the task of the address. One that is done or not there leaves the list as it is. */
  async function mark() {
    const id = wanted;
    wanted = undefined;
    const row = rows?.find((row) => row.id === id);
    if (!row || isDone(row) || editing || edited || moving) return;
    marked = undefined;
    await tick();
    marked = row.id;
  }
  function arrive(row: HTMLElement) {
    row.tabIndex = -1;
    // Without a tabindex it would lose the focus, and the keyboard its place.
    row.onblur = () => {
      row.removeAttribute("tabindex");
    };
    row.focus({ preventScroll: true });
    row.scrollIntoView({ block: "center" });
  }
  /** The next thing the person does ends the mark, and the address names the list alone. */
  function unmark() {
    wanted = undefined;
    marked = undefined;
    if (named(ctx.route)) ctx.navigate(ctx.route.path, { replace: true });
  }
  const isDone = (row: Row) => "checked" in row && row.checked;
  const described = (row: Row) =>
    "title" in row
      ? t.now.weekly(
          row.title,
          mine ? undefined : name(row.assignee),
          t.day(row.due_on),
        )
      : t.now.once(row.label, row.checked);

  /** The person has no access any more. */
  function lose() {
    ticks.drop();
    clear();
  }
  function leave() {
    ticks.leave();
    clear();
  }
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
    others = lists.some(ofOther),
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
      const partly = status === 403 && read === undefined && others;
      if (
        ([401, 403].includes(status) && !partly) ||
        (status === 404 && ofLists)
      )
        lose();
      throw error;
    }
  }
  async function pages<T>(
    read: (after: {
      cursor?: string;
    }) => Promise<ApiAnswer<{ items: T[]; next_cursor: string | null }>>,
    current?: number,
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
  /** The tasks of a list; `current` is the generation of the read. */
  async function rowsOf(
    list_id: string,
    current?: number,
    signal?: AbortSignal,
  ): Promise<Row[]> {
    // The most rows the server gives at once.
    const query = { list_id, limit: 200 };
    const [simple, recurring] = await Promise.all([
      pages(
        (after) =>
          client.GET("/api/tasks/v1/shopping", {
            params: { query: { ...query, ...after } },
            ...(signal && { signal }),
          }),
        current,
      ),
      pages(
        (after) =>
          client.GET("/api/tasks/v1/chores", {
            params: { query: { ...query, ...after } },
            ...(signal && { signal }),
          }),
        current,
      ),
    ]);
    return [...simple, ...recurring];
  }
  async function refresh(now = false) {
    // The list is read after the last tick. Until then no row moves.
    if (denied || (ticks.moving && !now)) return;
    const current = ++generation;
    const made = ticks.made();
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
      const [items, roster] = await Promise.all([
        rowsOf(selected.id, current, signal),
        // Nobody else can do a task in a list that only its owner sees.
        mine
          ? { items: [] }
          : answered(
              client.GET("/api/v1/household/members", { signal }),
              current,
            ),
      ]);
      if (current !== generation) return;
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
      const stay = placeOfFocus();
      rows = items;
      stale = false;
      ticks.read(made, (id) => items.some((row) => row.id === id), gone);
      await tick();
      stay?.();
      void mark();
      if (current !== generation) return;
      // Removed elsewhere while being edited: there is no row left to hold the form.
      if (edited && !items.some((row) => row.id === edited?.id)) {
        missing = edited.id;
        edited = undefined;
        message = gone;
      } else if (message === gone && items.some(({ id }) => id === missing))
        message = "";
    } catch {
      if (current === generation) stale = true;
    } finally {
      if (current === generation) reading = false;
    }
  }
  /**
   * The change that the box of a task asks for, ready to be sent and sent again. It does not end
   * with the window.
   */
  function completion(row: Row): () => Promise<Row> {
    const others = lists.some(ofOther);
    const params = {
      path: { id: row.id },
      header: { "Idempotency-Key": '"' + crypto.randomUUID() + '"' },
    };
    if ("checked" in row) {
      const body = { checked: !row.checked, revision: row.revision };
      return () =>
        answered(
          client.PUT("/api/tasks/v1/shopping/{id}/checked", { params, body }),
          undefined,
          false,
          others,
        );
    }
    const body = { due_on: row.due_on, take_over: row.assignee === null };
    return () =>
      answered(
        client.POST("/api/tasks/v1/chores/{id}/complete", { params, body }),
        undefined,
        false,
        others,
      );
  }
  function whyNot(error: unknown): string | undefined {
    const { status = 0, errors = [] } =
      error instanceof ProblemError ? error : {};
    if (status === 404) return gone;
    if (status === 403) return t.problems.denied;
    if (status === 409) return t.state.conflict;
    if (status < 400 || status >= 500 || [408, 425, 429].includes(status))
      return undefined;
    return errors[0]?.pointer === "/assignee"
      ? t.problems.assignee
      : t.state.invalid;
  }
  function check(row: Row) {
    if (!selected) return;
    notice = undefined;
    message = "";
    conflict = false;
    invalid = false;
    if (reading) {
      // What it would show is from before this tick.
      generation++;
      reading = false;
    }
    ticks.press(row, selected.id);
  }
  /** A box that has the focus leaves with its row. The one that takes its place gets it. */
  function placeOfFocus() {
    const page = root?.getRootNode() as Document | ShadowRoot | undefined;
    const held = page?.activeElement?.closest<HTMLElement>("li[data-item]");
    const list = held?.parentElement;
    if (!held || !list || !page?.activeElement?.matches("[type=checkbox]"))
      return undefined;
    const ids = [...list.children].map(
      (li) => (li as HTMLElement).dataset["item"],
    );
    const at = ids.indexOf(held.dataset["item"]);
    return () => {
      if (held.isConnected) return;
      const near = [...ids.slice(at + 1), ...ids.slice(0, at).reverse()];
      for (const id of [...near, ids[at]]) {
        const row = root?.querySelector(`li[data-item="${id ?? ""}"]`);
        // The other rows that are left are in the same list as before.
        if (!row || (id !== ids[at] && row.parentElement !== list)) continue;
        row
          .querySelector<HTMLElement>("[type=checkbox]")
          ?.focus({ preventScroll: true });
        return;
      }
    };
  }
  function add() {
    if (blocked || !selected) return;
    const { signal } = ctx;
    const list_id = selected.id;
    const text = label.trim();
    const person = mine ? ctx.session.accountId : assignee;
    if (!text) return;
    const write = {
      gone: t.problems.listGone,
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
      void send(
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
    void send(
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
      void send(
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
      void send(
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
    void send(remove, {
      item: row,
      gone,
      focus: "[data-undo]",
      done: removed(
        t.did.deleted(taskName(row)),
        t.did.undoDelete,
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
    const others = [to, selected].some(
      (list) => isMine(list) || isChosen(list),
    );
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
      ? t.move.seen({ by: "you" })
      : isChosen(to)
        ? t.move.seen({ by: "people", who: peopleOf(to), others: !mine })
        : mine || isChosen(selected)
          ? t.move.seen({ by: "household", change: to.kind !== "added" })
          : "";
  function moveTask(row: Row, to: List) {
    moving = undefined;
    const { signal } = ctx;
    const params = { path: { id: row.id } };
    const body = { list_id: to.id, revision: row.revision ?? 0 };
    const write = {
      item: row,
      gone: t.problems.taskOrListGone,
      focus: "[data-new] input",
      done: () => {
        edited = undefined;
        rows = rows?.filter((other) => other.id !== row.id);
        notice = {
          text: t.move.done(taskName(row), listName(to)),
          list: selected?.id,
        };
        return false;
      },
    };
    if ("title" in row)
      void send(
        (header) =>
          client.POST("/api/tasks/v1/chores/{id}/move", {
            params: { ...params, header },
            body,
            signal,
          }),
        write,
      );
    else
      void send(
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
    title = listName(list);
    changed = "";
    focusNext = "[data-editor] input";
  }
  let menus = $state<Menus>();
  function clearCompleted() {
    if (!selected) return;
    const list = selected.id;
    void send(
      (header) =>
        client.POST("/api/tasks/v1/shopping/clear-completed", {
          params: { header },
          body: { list_id: list },
          signal: ctx.signal,
        }),
      {
        gone: t.problems.listGone,
        focus: "[data-undo]",
        done: (reply) => {
          // Others may have changed the list since this screen read it.
          const { count } = reply;
          if (!count) {
            notice = { text: t.completed.none, list };
            return false;
          }
          return removed(
            t.completed.cleared(count),
            t.completed.undo,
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
    void send(restore, {
      gone: t.problems.undoGone,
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
    void send(
      (header) =>
        client.POST("/api/tasks/v1/lists/{id}/restore", {
          params: { path: { id: list.id }, header },
          signal: ctx.signal,
        }),
      {
        gone: t.problems.tooLate(list.name),
        done: (back) => {
          notice = { text: t.did.listRestored(back.name) };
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
    notice = { text: t.did.restored(restored), list: selected?.id };
    focusNext = MORE;
    void refresh();
  }
  function lostRecent({ status }: ProblemError) {
    if (status !== 404) {
      lose();
      return;
    }
    recent = false;
    notice = undefined;
    message = t.problems.listGone;
    void refresh();
  }
  function deleteList(list: List) {
    const { id, revision } = list;
    const remove = (header: Once) =>
      client.DELETE("/api/tasks/v1/lists/{id}", {
        params: { path: { id }, query: { revision }, header },
        signal: ctx.signal,
      });
    void send(remove, {
      list: true,
      gone: t.problems.listAlreadyGone,
      done: () => {
        editing = undefined;
        lists = lists.filter((other) => other.id !== list.id);
        notice = {
          text: t.did.listDeleted(list.name, list.kind === "added"),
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
    void send(end, {
      gone: t.problems.notShared,
      done: () => {
        notice = { text: t.did.left(list.name) };
        if (selected?.id !== list.id || !isChosen(list)) return false;
        ctx.navigate("/shopping");
        return true;
      },
    });
  }
  function takeOver({ id, name }: List) {
    taking = undefined;
    void send(
      (header) =>
        client.POST("/api/tasks/v1/lists/{id}/take-over", {
          params: { path: { id }, header },
          signal: ctx.signal,
        }),
      {
        gone: t.problems.listGone,
        taken: t.takeOver.taken,
        done: () => {
          notice = { text: t.takeOver.done(name) };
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
      void send(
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
    else if (name === listName(editing)) {
      // Saved as shown. A first list keeps its stored name behind the German one.
      focusNext = MORE;
      editing = undefined;
    } else {
      const { id, revision } = editing;
      void send(
        (header) =>
          client.PUT("/api/tasks/v1/lists/{id}", {
            params: { path: { id }, header },
            body: { name, revision },
            signal: ctx.signal,
          }),
        {
          list: true,
          gone: t.problems.listAlreadyGone,
          keep: true,
          focus: MORE,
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
    return save({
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
        missing = write.item?.id;
        editing = undefined;
        edited = undefined;
        await refresh();
        return;
      }
      if (failure?.type === "urn:stube:problem:tasks:list-not-empty") {
        message = t.problems.notEmpty;
        editing = undefined;
        await refresh();
        return;
      }
      if (status === 403) {
        message = t.problems.denied;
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
        message = t.problems.tooMany;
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
        if (why) message = t.problems.refused(why);
        else if (failure?.errors[0]?.pointer === "/assignee")
          message = t.problems.assignee;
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
          changed = t.problems.listChanged(listName(selected));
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
        changed = t.problems.taskChanged(described(latest));
        focusNext = "[data-editor] input";
        return;
      }
      if (
        !stale &&
        !reading &&
        original &&
        !rows?.some(
          (row) => row.id === original.id && row.revision === original.revision,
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
        ctx.toast(t.lists.connectElsewhere, { kind: "error" });
      });
  }

  onMount(() => {
    const stop = ctx.onRouteChange((nextRoute) => {
      const next = nextRoute.path;
      const task = named(nextRoute);
      if ((next === route && !task) || denied) return;
      if (selected && resolveList(next)?.id === selected.id) {
        route = next;
        wanted = task;
        if (rows?.some((row) => row.id === task)) void mark();
        else if (task) void refresh();
        return;
      }
      if (busy) {
        ctx.navigate(route, { replace: true });
        return;
      }
      ticks.turn();
      reset();
      route = next;
      wanted = task;
      void refresh(true);
    });
    ctx.signal.addEventListener("abort", leave);
    let focused = ctx.window.focused;
    const unsubscribe = ctx.window.onStateChange((win) => {
      if (!focused && win.focused) void refresh();
      focused = win.focused;
    });
    void refresh(true);
    return () => {
      stop();
      unsubscribe();
      ctx.signal.removeEventListener("abort", leave);
      leave();
    };
  });
</script>

<svelte:document
  onvisibilitychange={() => {
    if (!document.hidden) void refresh();
  }}
/>
<svelte:window
  onclick={leaveAdder}
  onkeyup={(event: KeyboardEvent) => {
    if (event.key === "Tab") leaveAdder(event);
  }}
/>
<section
  aria-label={t.page}
  bind:this={root}
  onkeydowncapture={unmark}
  onpointerdowncapture={unmark}
  {@attach formAboveKeyboard}
>
  {#if denied}
    <p role="alert">{t.lists.denied}</p>
  {:else}
    <div
      class="workspace"
      {@attach itemMenu({
        items: "[data-item]",
        ask: (item, at) => menus?.ask(item, at) ?? false,
      })}
    >
      <nav aria-label={t.nav}>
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
                disabled={busy}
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
                  {listName(list)}
                </span>
              </Button>
            {/each}
          {/each}
        </div>
        <div class="compact">
          {#key route}
            <Select
              label={t.groups.all}
              hideLabel
              options={ordered.map((l) => ({
                value: l.id,
                label:
                  listName(l) +
                  (isMine(l)
                    ? t.mark.you
                    : ownerless(l)
                      ? t.mark.ownerless
                      : ofOther(l)
                        ? t.mark.from(ownerOf(l))
                        : isChosen(l)
                          ? t.mark.shared
                          : ""),
              }))}
              value={selected?.id}
              disabled={busy}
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
            {t.lists.new}
          </Button>
        {/if}
        {#if deleted.length}
          <Button
            variant="quiet"
            disabled={locked || reading || stale || !!editing || !!edited}
            onclick={() => (restoring = true)}
          >
            {t.lists.deleted}
          </Button>
        {/if}
      </nav>
      <article>
        <header>
          <h2
            data-item={selected?.kind === "private" ? undefined : selected?.id}
          >
            {selected ? listName(selected) : t.title}
          </h2>
          {#if owns(selected)}<Button
              variant="quiet"
              size="sm"
              disabled={blocked || !!editing || !!edited}
              onclick={() => (sharing = selected)}
            >
              {t.lists.share}
            </Button>{/if}
          {#if selected?.can_take_over}<Button
              variant="quiet"
              size="sm"
              disabled={blocked || !!editing || !!edited}
              onclick={() => (taking = selected)}
            >
              {t.lists.takeOver}
            </Button>{/if}
          {#if selected && shares.has(idOf(selected))}<Button
              variant="quiet"
              size="sm"
              disabled={blocked || !!editing || !!edited}
              onclick={() => (leaving = selected)}
            >
              {t.lists.leave}
            </Button>{/if}
          <div data-more>
            <MenuButton
              label={t.more}
              icon="more"
              variant="quiet"
              size="sm"
              items={[
                ...(selected && !fixed
                  ? [
                      {
                        id: "edit",
                        label: t.lists.edit,
                        disabled: blocked || !!editing || !!edited,
                        onselect: () => {
                          editList(selected);
                        },
                      },
                    ]
                  : []),
                {
                  id: "refresh",
                  label: t.refresh,
                  disabled: saving,
                  onselect: () => void refresh(),
                },
                ...(selected && rows && !looks
                  ? [
                      {
                        id: "recent",
                        label: t.recent.title,
                        disabled: blocked || !!editing || !!edited,
                        onselect: () => (recent = true),
                      },
                    ]
                  : []),
                {
                  id: "connect",
                  label: t.lists.connect,
                  onselect: connectPhone,
                },
              ]}
            />
          </div>
        </header>
        <!-- A new list has a form that asks who sees it. -->
        {#if editing !== "new" && selected}
          <p>
            <Icon
              name={mine ? "lock" : isChosen(selected) ? "people" : "household"}
              size="sm"
            />
            <span>
              <span class="short">
                <Button
                  variant="quiet"
                  size="sm"
                  aria-expanded={told === selected.id}
                  aria-describedby="{uid}-seen"
                  onclick={() => {
                    told = told === selected.id ? undefined : selected.id;
                  }}
                >
                  {t.groups[
                    mine ? "you" : isChosen(selected) ? "people" : "household"
                  ]}
                  <Icon
                    name={told === selected.id ? "chevron-up" : "chevron-down"}
                    size="sm"
                  />
                </Button>
              </span>
              <span
                id="{uid}-seen"
                class={["sentence", { told: told === selected.id }]}
              >
                {#if mine}
                  {t.audience.you(!looks)}
                {:else if isChosen(selected)}
                  {t.audience.chosen(peopleOf(selected))}
                {:else if selected.kind === "added"}
                  {t.audience.everyone}
                {:else}
                  {t.audience.edit(!!(own.length || chosen.length))}
                {/if}
              </span>
              {#if ownerless(selected)}
                {t.audience.ownerless(looks && !mine, !!selected.can_take_over)}
              {:else if !mine && ofOther(selected)}
                {looks
                  ? t.audience.onlyLook(ownerOf(selected))
                  : t.audience.more(ownerOf(selected))}
              {/if}
            </span>
          </p>
        {/if}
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
                label={t.form.name}
                error={nameTooLong ? t.form.tooLong : undefined}
                disabled={locked}
                bind:value={title}
              />
            </div>
            {#if editing === "new"}
              <div class="details">
                <RadioGroup
                  legend={t.form.who}
                  options={[
                    {
                      value: "added",
                      label: t.form.you,
                      disabled: locked,
                    },
                    {
                      value: "shared",
                      label: t.form.household,
                      description: t.form.householdAbout,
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
                {t.lists.delete}
              </Button>
            {/if}
            <Button
              disabled={locked}
              onclick={() => {
                if (editing !== "new") focusNext = MORE;
                editing = undefined;
              }}
            >
              {t.cancel}
            </Button>
            <Button type="submit" variant="primary" disabled={nameBlocked}>
              {editing === "new" ? t.form.create : t.save}
            </Button>
          </form>
        {:else if selected && !looks}
          <form
            data-new
            bind:this={adder}
            onfocusin={() => (adding = true)}
            onpaste={(e) => void paste(e)}
            onsubmit={(e) => {
              e.preventDefault();
              if (many === undefined) add();
              else addMany();
            }}
          >
            {#if many !== undefined}
              <div class="many">
                <TextField
                  label={t.task.many}
                  rows={8}
                  error={tooMuch}
                  disabled={blocked}
                  bind:value={many}
                />
              </div>
              <Button disabled={blocked} onclick={() => void keepOne()}>
                {t.cancel}
              </Button>
              <Button
                type="submit"
                variant="primary"
                disabled={blocked || !items.length || !!tooMuch}
              >
                {t.task.addMany(items.length)}
              </Button>
            {:else}
              <div class="grow">
                <TextField
                  label={t.task.label}
                  hideLabel
                  placeholder={t.task.placeholder}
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
                {t.task.add}
              </Button>
              {#if adding || weekly || label.trim()}
                <div class="details">
                  <Checkbox
                    label={t.task.weekly}
                    disabled={blocked}
                    bind:checked={weekly}
                  />
                  {#if weekly}
                    <TextField
                      type="date"
                      label={t.task.due}
                      min="0001-01-01"
                      max="9999-12-31"
                      required
                      disabled={blocked}
                      bind:value={due}
                    />
                    {#if !mine}
                      <Select
                        label={t.task.assigned}
                        {options}
                        disabled={blocked}
                        bind:value={assignee}
                      />
                    {/if}
                  {/if}
                </div>
              {/if}
            {/if}
          </form>
        {:else if !selected && !reading && !stale}
          <p>{t.lists.choose}</p>
        {/if}
        <!-- While somebody ticks, no line may come here and move the rows. -->
        <div role="status" class={{ unseen: ticks.moving }}>
          {#if notice && (!notice.list || notice.list === selected?.id)}
            <p>
              {notice.text}
              {#if notice.undo}
                {const offer = $derived(notice.undo)}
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
          {#each ticks.refused as { id, name, why } (id)}
            <p>{t.complete.refused(name, why)}</p>
          {/each}
          {#if ticks.lost}{t.complete.lost(
              taskName(ticks.lost.row),
              ticks.waiting,
            )}
            <Button
              onclick={() => {
                ticks.retry();
              }}
            >
              {t.state.retry}
            </Button>
          {:else if retry && !saving}{t.state.unconfirmed}
            <Button
              onclick={() => {
                if (retry) void save(retry);
              }}
            >
              {t.state.retry}
            </Button>
          {:else if saving || ticks.moving}{t.state.saving}{:else if reading}{t
              .state.refreshing}
          {:else if invalid}{t.state.invalid}
          {:else if message}{message}
          {:else if conflict}{t.state.conflict}
          {:else if rows?.length === 0 && !editing}<EmptyState
              icon="check"
              title={t.lists.empty}
            />{/if}
        </div>
        {#if stale}<p role="alert">
            {t.state.stale}
          </p>{/if}
        {#each [false, true] as done (done)}
          {const group = $derived(
            rows?.filter(
              (row) =>
                (row.id === edited?.id ? editedDone : isDone(row)) === done,
            ) ?? [],
          )}
          {#if group.length}
            {#if done}
              <div class="completed">
                <h3>{t.completed.title(group.length)}</h3>
                {#if !looks && group.some((row) => "checked" in row)}
                  <Button
                    variant="quiet"
                    size="sm"
                    disabled={blocked || !!editing || !!edited}
                    onclick={clearCompleted}
                  >
                    {t.completed.clear}
                  </Button>
                {/if}
              </div>
            {/if}
            <ul>
              {#each group as item (("title" in item ? "weekly" : "once") + item.id)}
                {const title = $derived(
                  "title" in item ? item.title : item.label,
                )}
                <li
                  data-item={looks || edited?.id === item.id
                    ? undefined
                    : item.id}
                  aria-current={marked === item.id ? "true" : undefined}
                  aria-labelledby={marked === item.id
                    ? `${uid}-name-${item.id}`
                    : undefined}
                  {@attach marked === item.id && arrive}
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
                      onPhone={"title" in edited && !!edited.repeats_on_phone}
                      options={mine ? undefined : options}
                      lists={ordered
                        .filter(
                          (list) => list.id !== selected?.id && changes(list),
                        )
                        .map((list) => ({ id: list.id, name: listName(list) }))}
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
                    {const why = $derived(
                      item.repeats_on_phone
                        ? onPhone(item)
                        : "assignee" in item && item.assignee === null
                          ? t.complete.takes
                          : undefined,
                    )}
                    {#if !looks}
                      <Checkbox
                        label={t.complete.named(
                          title,
                          why === t.complete.takes,
                        )}
                        hideLabel
                        checked={ticks.shows(item.id) ?? done}
                        held={ticks.holds(item.id)}
                        disabled={saving ||
                          !!retry ||
                          stale ||
                          !!editing ||
                          !!edited ||
                          !!item.repeats_on_phone}
                        aria-describedby={why && `${uid}-why-${item.id}`}
                        onchange={() => {
                          check(item);
                        }}
                      />
                    {/if}
                    <span class={{ done }} id="{uid}-name-{item.id}">
                      <b>{title}</b>
                      {#if "title" in item}
                        {const when = $derived(
                          dueWords(
                            item.due_on,
                            new Date(),
                            ctx.session.timeZone,
                            ctx.session.locale,
                            t.due,
                          ),
                        )}
                        <small>
                          {t.task.due_on(
                            mine ? undefined : name(item.assignee),
                          )}<em class={when.tone}>{when.text}</em>
                        </small>{/if}{#if why && !looks}<small
                          id="{uid}-why-{item.id}"
                        >
                          {why}
                        </small>{/if}
                    </span>
                    {#if !looks}
                      <IconButton
                        icon="more"
                        label={t.editNamed(title)}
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
      </article>
    </div>
    {#if moving}
      {const { row, to } = $derived(moving)}
      <Dialog
        bind:open={
          () => true,
          (open) => {
            if (!open) moving = undefined;
          }
        }
        title={t.move.title(taskName(row), listName(to))}
        description={seenIn(to) +
          ((mine || isChosen(selected) || isChosen(to)) &&
          !isMine(to) &&
          row.has_phone_notes
            ? t.move.notes
            : "") +
          (becomesMine(row, to) ? t.move.yours : "")}
      >
        {#snippet actions()}
          <Button onclick={() => (moving = undefined)}>{t.cancel}</Button>
          <Button
            variant="primary"
            onclick={() => {
              moveTask(row, to);
            }}
          >
            {t.move.action(listName(to))}
          </Button>
        {/snippet}
      </Dialog>
    {/if}
    {#if deleting}
      {const list = $derived(deleting)}
      <Dialog
        bind:open={
          () => true,
          (open) => {
            if (!open) deleting = undefined;
          }
        }
        title={t.deleteList.title(list.name)}
        description={t.deleteList.about(list.tasks ?? 0, !isMine(list))}
      >
        {#snippet actions()}
          <Button onclick={() => (deleting = undefined)}>{t.cancel}</Button>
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
            {t.lists.delete}
          </Button>
        {/snippet}
      </Dialog>
    {/if}
    {#if leaving}
      {const list = $derived(leaving)}
      <Dialog
        bind:open={
          () => true,
          (open) => {
            if (!open) leaving = undefined;
          }
        }
        title={t.leave.title(list.name)}
        description={isChosen(list)
          ? t.leave.people(list.name, ownerOf(list), ownerless(list))
          : t.leave.household(list.name, !looks)}
      >
        {#snippet actions()}
          <Button onclick={() => (leaving = undefined)}>{t.cancel}</Button>
          <Button
            variant="danger"
            onclick={() => {
              leaveList(list);
            }}
          >
            {t.lists.leave}
          </Button>
        {/snippet}
      </Dialog>
    {/if}
    {#if taking}
      {const list = $derived(taking)}
      <Dialog
        bind:open={
          () => true,
          (open) => {
            if (!open) taking = undefined;
          }
        }
        title={t.takeOver.title(list.name)}
        description={t.takeOver.about(changes(list))}
      >
        {#snippet actions()}
          <Button onclick={() => (taking = undefined)}>{t.cancel}</Button>
          <Button
            variant="primary"
            onclick={() => {
              takeOver(list);
            }}
          >
            {t.lists.takeOver}
          </Button>
        {/snippet}
      </Dialog>
    {/if}
    {#if sharing}
      {const { id, name } = $derived(sharing)}
      <ShareDialog
        {ctx}
        object={idOf(sharing)}
        collection={{ name, ...t.share }}
        {...t.shareAbout && { description: t.shareAbout }}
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
        title={t.deletedLists.title}
        description={t.deletedLists.about}
        items={deleted}
        about={({ tasks = 0, restorable_until: day }: List) =>
          t.deletedLists.row(
            tasks,
            day
              ? new Intl.DateTimeFormat(ctx.session.locale, {
                  dateStyle: "long",
                }).format(new Date(day))
              : undefined,
          )}
        none={t.deletedLists.none}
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
          ? "you"
          : owns(selected)
            ? "owner"
            : ofOther(selected)
              ? "guest"
              : "all"}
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
      complete={check}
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
    /* As wide as its words: the buttons go to the next line before a word breaks. */
    flex: 1 1 auto;
    min-width: 0;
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
    gap: var(--space-3);
    border-top: 1px solid var(--line);
    padding-block: var(--space-2);
  }
  li[aria-current] {
    /* The mark is wider than the row, so that no word moves when it goes. */
    margin-inline: calc(-1 * var(--space-2));
    padding-inline: var(--space-2);
    border-radius: var(--radius-sm);
    background: var(--accent-soft);
    outline: 1px solid var(--accent);
  }
  li:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  span {
    flex: 1;
    min-width: 0;
  }
  small {
    display: block;
    margin-block: var(--space-1) 0;
  }
  b {
    font-weight: inherit;
  }
  .short {
    display: none;
  }
  .unseen {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }
  .completed {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
  }
  em {
    font-style: normal;
  }
  .overdue {
    color: var(--danger);
  }
  .today {
    color: var(--warning);
  }
  .done,
  .done > b,
  .done > small {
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
    /* The groups' words say it, and the button opens the sentence. */
    .short {
      display: block;
      /* The words stand where the sentence does, and the room for a finger is around them. */
      margin: calc(-1 * var(--space-2)) 0 calc(-1 * var(--space-2))
        calc(-1 * var(--space-3));
    }
    .short :global(button) {
      text-align: start;
    }
    .sentence:not(.told) {
      display: none;
    }
  }
</style>
