<script lang="ts" generics="T extends Task, L extends List">
  import { Menu, type MenuItem, type Point } from "@stube/ui";
  import {
    changes,
    completeWord,
    listName,
    onPhone,
    type List,
    type Task,
  } from "./item-actions.ts";
  import { texts } from "./texts/index.ts";

  /** The menu of a task and of a list. The owner puts `itemMenu` with `ask` on both. */
  let {
    tasks,
    lists,
    current,
    busy,
    ready,
    complete,
    edit,
    move,
    remove,
    open,
    editList,
    removeList,
    owns,
    share,
    takeOver,
    leave,
  }: {
    tasks: readonly T[];
    lists: readonly L[];
    /** The open list. */
    current: L | undefined;
    /** Nothing can be changed now. */
    busy: boolean;
    /** The open list was read, and a change to it can start. */
    ready: boolean;
    complete: (task: T) => void;
    edit: (task: T) => void;
    /** Moves a task to the list with this ID. */
    move: (task: T, to: string) => void;
    remove: (task: T) => void;
    open: (id: string) => void;
    editList: (list: L) => void;
    removeList: (list: L) => void;
    /** Whether the person added it, and shares, renames and deletes it. */
    owns: (list: L) => boolean;
    share: (list: L) => void;
    takeOver: (list: L) => void;
    /** Ends the share that names this person, if there is one. */
    leave: (list: L) => (() => void) | undefined;
  } = $props();

  const t = texts();
  /** `moving` when the menu offers the lists to move the task to. */
  let asked = $state.raw<{ id: string; at: Point; moving?: boolean }>();
  const id = $props.id();
  const task = $derived(tasks.find((task) => task.id === asked?.id));
  const list = $derived(lists.find((list) => list.id === asked?.id));
  const name = $derived(task?.title ?? task?.label ?? (list ? listName(list) : ""));

  export function ask(item: Element, at: Point): boolean {
    asked = { id: item.getAttribute("data-item") ?? "", at };
    return true;
  }

  /** What to do with a list as soon as it is open and read. */
  let next = $state.raw<{ id: string; act: (list: L) => void }>();
  $effect(() => {
    if (!next || !current) return;
    if (current.id === next.id && !ready) return;
    const { id, act } = next;
    next = undefined;
    // The person went to another list instead.
    if (current.id === id) act(current);
  });

  /** With more lists than this, a line of its own for each would hide the rest of the menu. */
  const MOST_LISTS = 5;

  function moveItems(
    task: T,
    called: (list: string) => string,
  ): MenuItem[] {
    return lists
      .filter((list) => list.id !== current?.id && changes(list))
      .map((list) => ({
        id: "move-" + list.id,
        label: called(listName(list)),
        disabled: busy || !ready,
        onselect: () => {
          move(task, list.id);
        },
      }));
  }

  function taskItems(task: T): MenuItem[] {
    const disabled = busy || !ready;
    const moves = moveItems(task, t.menu.moveTo);
    const choice = {
      id: "move",
      label: t.menu.move,
      disabled,
      onselect: () => {
        if (asked) asked = { ...asked, at: { ...asked.at }, moving: true };
      },
    };
    return [
      {
        id: "complete",
        label: task.repeats_on_phone ? onPhone(task) : completeWord(task),
        disabled: disabled || !!task.repeats_on_phone,
        onselect: () => {
          complete(task);
        },
      },
      {
        id: "edit",
        label: t.edit,
        disabled,
        onselect: () => {
          edit(task);
        },
      },
      ...(moves.length > MOST_LISTS ? [choice] : moves),
      {
        id: "delete",
        label: t.delete,
        danger: true,
        disabled,
        onselect: () => {
          remove(task);
        },
      },
    ];
  }

  function listItems(list: L): MenuItem[] {
    const elsewhere = list.id !== current?.id;
    const left = leave(list);
    const first = (act: (list: L) => void) => () => {
      if (elsewhere) open(list.id);
      next = { id: list.id, act };
    };
    return [
      ...(elsewhere
        ? [
            {
              id: "open",
              label: t.lists.open,
              hint: "Enter",
              disabled: busy,
              onselect: () => {
                open(list.id);
              },
            },
          ]
        : []),
      ...(owns(list)
        ? [
            {
              id: "share",
              label: t.lists.shareNamed,
              disabled: busy,
              onselect: () => {
                share(list);
              },
            },
          ]
        : []),
      ...(list.can_take_over
        ? [
            {
              id: "take-over",
              label: t.lists.takeOver,
              disabled: busy,
              onselect: () => {
                takeOver(list);
              },
            },
          ]
        : []),
      ...(left
        ? [
            {
              id: "leave",
              label: t.lists.leave,
              danger: true,
              disabled: busy,
              onselect: left,
            },
          ]
        : []),
      // The private list keeps its name, and one of somebody else is theirs to name.
      ...(list.kind === "private" || (list.kind === "added" && !owns(list))
        ? []
        : [
            {
              id: "edit",
              label: t.lists.edit,
              disabled: busy,
              onselect: first(editList),
            },
          ]),
      ...(list.deletable
        ? [
            {
              id: "delete",
              label: t.lists.delete,
              danger: true,
              disabled: busy,
              onselect: first(removeList),
            },
          ]
        : []),
    ];
  }
</script>

<Menu
  id="{id}-item"
  label={asked?.moving ? t.menu.moveOf(name) : t.menu.of(name)}
  items={task
    ? asked?.moving
      ? moveItems(task, (list) => list)
      : taskItems(task)
    : list
      ? listItems(list)
      : []}
  at={asked?.at ?? null}
  ontoggle={(opened: boolean) => {
    if (!opened) asked = undefined;
  }}
/>
