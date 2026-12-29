<script lang="ts" generics="T extends Task, L extends List">
  import { Menu, type MenuItem, type Point } from "@stube/ui";
  import { completeWord, type List, type Task } from "./item-actions.ts";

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
  } = $props();

  let asked = $state.raw<{ id: string; at: Point }>();
  const id = $props.id();
  const task = $derived(tasks.find((task) => task.id === asked?.id));
  const list = $derived(lists.find((list) => list.id === asked?.id));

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

  function taskItems(task: T): MenuItem[] {
    const disabled = busy || !ready;
    return [
      {
        id: "complete",
        label: completeWord(task),
        disabled,
        onselect: () => {
          complete(task);
        },
      },
      {
        id: "edit",
        label: "Edit",
        disabled,
        onselect: () => {
          edit(task);
        },
      },
      ...lists
        .filter((list) => list.id !== current?.id)
        .map((list) => ({
          id: "move-" + list.id,
          label: "Move to " + list.name,
          disabled,
          onselect: () => {
            move(task, list.id);
          },
        })),
      {
        id: "delete",
        label: "Delete",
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
    const first = (act: (list: L) => void) => () => {
      if (elsewhere) open(list.id);
      next = { id: list.id, act };
    };
    return [
      ...(elsewhere
        ? [
            {
              id: "open",
              label: "Open",
              hint: "Enter",
              disabled: busy,
              onselect: () => {
                open(list.id);
              },
            },
          ]
        : []),
      // The private list keeps its name.
      ...(list.kind === "private"
        ? []
        : [
            {
              id: "edit",
              label: "Edit list",
              disabled: busy,
              onselect: first(editList),
            },
          ]),
      ...(list.deletable
        ? [
            {
              id: "delete",
              label: "Delete list",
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
  label="Actions for {task
    ? (task.title ?? task.label ?? '')
    : (list?.name ?? '')}"
  items={task ? taskItems(task) : list ? listItems(list) : []}
  at={asked?.at ?? null}
  ontoggle={(opened: boolean) => {
    if (!opened) asked = undefined;
  }}
/>
