<script lang="ts">
  import { type ModuleContext, ProblemError } from "@stube/sdk";
  import {
    Button,
    Dialog,
    MenuButton,
    type MenuItem,
    SharePanel,
  } from "@stube/ui";
  import { untrack } from "svelte";
  import {
    type FileNode,
    type Space,
    allowed,
    getNode,
    listSpaces,
    newKey,
    toProblem,
  } from "../api.ts";
  import FolderPicker from "../FolderPicker.svelte";
  import { Formats } from "../format.ts";
  import NameDialog from "../NameDialog.svelte";
  import { type Notebook, addNotebook, removeNotebook } from "./api.ts";

  /** The name of the open notebook, which opens a menu with the others and what can be done. */
  let {
    ctx,
    books,
    book,
    onchoose,
    onadded,
    onremoved,
    onclosed,
  }: {
    ctx: ModuleContext;
    books: readonly Notebook[];
    book: Notebook | undefined;
    onchoose: (id: string) => void;
    onadded: (book: Notebook) => void;
    onremoved: (book: Notebook) => void;
    /** The sharing panel closed, so who can see the notebook may have changed. */
    onclosed: () => void;
  } = $props();

  let shown = $state<"new" | "folder" | "share" | "remove">();
  const dialog = (name: typeof shown) => ({
    get open() {
      return shown === name;
    },
    set open(open: boolean) {
      if (open) shown = name;
      else if (shown === name) shown = undefined;
    },
  });
  const making = dialog("new");
  const picking = dialog("folder");
  const sharing = dialog("share");
  const removing = dialog("remove");

  let busy = $state(false);
  let failure = $state("");
  const says = (error: unknown): string => {
    const problem = toProblem(error);
    return problem.detail ?? problem.title;
  };

  /** Whether the person may share the open notebook, once the server said so. */
  let sharer = $state.raw<{ readonly id: string; readonly yes: boolean }>();
  $effect(() => {
    const id = book?.id;
    if (id === undefined || untrack(() => sharer?.id) === id) return;
    allowed(ctx.api, "share", id, ctx.signal).then(
      (yes) => {
        if (book?.id === id) sharer = { id, yes };
      },
      () => undefined,
    );
  });

  const items = $derived<MenuItem[]>([
    ...books.map(
      (one) =>
        ({
          id: one.id,
          label: one.name,
          icon:
            one.id === book?.id ? "check" : one.shared ? "household" : "lock",
          onselect: () => {
            onchoose(one.id);
          },
        }) satisfies MenuItem,
    ),
    {
      id: "new",
      label: "New notebook…",
      icon: "plus",
      onselect: () => {
        key = newKey();
        shown = "new";
      },
    },
    {
      id: "folder",
      label: "Use a folder as notebook…",
      icon: "folder",
      onselect: () => void pick(),
    },
    ...(book && sharer?.id === book.id && sharer.yes
      ? [
          {
            id: "share",
            label: "Share this notebook…",
            icon: "share",
            onselect: () => {
              shown = "share";
            },
          } satisfies MenuItem,
        ]
      : []),
    ...(book?.can_edit
      ? [
          {
            id: "remove",
            label: "Remove this notebook…",
            danger: true,
            onselect: () => {
              failure = "";
              shown = "remove";
            },
          } satisfies MenuItem,
        ]
      : []),
  ]);

  // One key for each dialog, so that a retry after a lost answer makes no second notebook.
  let key = newKey();
  let last = "";
  async function make(name: string): Promise<void> {
    if (name !== last) key = newKey();
    last = name;
    onadded(await addNotebook(ctx.api, { name }, key, ctx.signal));
  }

  const formats = untrack(
    () => new Formats(ctx.session.locale, ctx.session.timeZone),
  );
  let spaces = $state.raw<readonly Space[]>([]);
  let path = $state.raw<readonly FileNode[] | null>(null);
  let canAdd = $state<boolean>();
  let listingFailed = $state(false);
  const labelOf = (node: FileNode): string =>
    node.name || (spaces.find((one) => one.root === node.id)?.name ?? "Home");
  const folder = $derived(path && path.length > 1 ? path.at(-1) : undefined);
  const reason = $derived(
    failure ||
      (listingFailed
        ? "This folder could not be opened."
        : !path || path.length < 2
          ? "Open the folder you want to use."
          : canAdd === false
            ? `You can't change ${folder ? labelOf(folder) : "this folder"}.`
            : undefined),
  );

  async function pick(): Promise<void> {
    failure = "";
    shown = "folder";
    try {
      spaces = await listSpaces(ctx.api, ctx.signal);
      const home = spaces.find((one) => one.kind === "home");
      if (home) path = [await getNode(ctx.api, home.root, ctx.signal)];
    } catch (error) {
      failure = says(error);
    }
  }

  async function use(): Promise<void> {
    if (!folder) return;
    busy = true;
    failure = "";
    try {
      const added = await addNotebook(
        ctx.api,
        { folder: folder.id },
        newKey(),
        ctx.signal,
      );
      shown = undefined;
      onadded(added);
    } catch (error) {
      failure = says(error);
    } finally {
      busy = false;
    }
  }

  async function remove(): Promise<void> {
    const gone = book;
    if (!gone) return;
    busy = true;
    failure = "";
    try {
      await removeNotebook(ctx.api, gone.id, ctx.signal);
    } catch (error) {
      // Somebody else was faster: the notebook is as gone as it should be.
      if (!(error instanceof ProblemError && error.status === 404)) {
        failure = says(error);
        return;
      }
    } finally {
      busy = false;
    }
    shown = undefined;
    onremoved(gone);
  }
</script>

<MenuButton caret variant="quiet" label={book?.name ?? "Notebooks"} {items} />

<NameDialog
  bind:open={making.open}
  title="New notebook"
  action="Create"
  initial=""
  submit={make}
/>

<Dialog bind:open={picking.open} title="Use a folder as notebook">
  {#if picking.open}
    <p class="about">
      Its Markdown files show in Notes. Nothing in the folder changes.
    </p>
    <FolderPicker
      api={ctx.api}
      signal={ctx.signal}
      {spaces}
      {labelOf}
      showHidden={false}
      bind:path={
        () => path,
        (next) => {
          path = next;
          failure = "";
        }
      }
      bind:canAdd
      bind:listingFailed
      {busy}
      {reason}
    />
  {/if}
  {#snippet actions()}
    <Button
      variant="quiet"
      onclick={() => {
        shown = undefined;
      }}
    >
      Cancel
    </Button>
    <Button
      variant="primary"
      loading={busy}
      disabled={!folder || canAdd !== true}
      onclick={() => void use()}
    >
      Use this folder
    </Button>
  {/snippet}
</Dialog>

<Dialog
  bind:open={sharing.open}
  title="Share {book?.name ?? 'notebook'}"
  onclose={onclosed}
>
  {#if sharing.open && book}
    <SharePanel changeRoles="members" {ctx} object={book.id} {formats} />
  {/if}
  {#snippet actions()}
    <Button
      onclick={() => {
        shown = undefined;
      }}
    >
      Close
    </Button>
  {/snippet}
</Dialog>

<Dialog
  bind:open={removing.open}
  title="Remove the notebook {book?.name ?? ''}?"
>
  <p class="about">
    The folder and all its notes stay in Files.{book?.shared
      ? " The notebook is removed for everyone who can see it."
      : ""} You can use the folder as a notebook again at any time.
  </p>
  {#if failure}<p class="about" role="alert">{failure}</p>{/if}
  {#snippet actions()}
    <Button
      variant="quiet"
      onclick={() => {
        shown = undefined;
      }}
    >
      Cancel
    </Button>
    <Button variant="danger" loading={busy} onclick={() => void remove()}>
      Remove notebook
    </Button>
  {/snippet}
</Dialog>

<style>
  .about {
    margin: 0 0 var(--space-3);
  }
</style>
