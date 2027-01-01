<script lang="ts">
  import { type ModuleContext, ProblemError } from "@stube/sdk";
  import { Button, Dialog, TextField, unanswered } from "@stube/ui";
  import { untrack } from "svelte";
  import {
    type AvailableMount,
    type FileNode,
    type Space,
    attachMount,
    getNode,
    newKey,
    refusedWith,
  } from "./api.ts";
  import FolderPicker from "./FolderPicker.svelte";
  import { offerName } from "./mounts.ts";
  import { canReceive } from "./moves.ts";
  import { dialogTexts } from "./texts/dialogs.ts";
  import { frameTexts } from "./texts/frame.ts";
  import { mountsTexts } from "./texts/mounts.ts";

  let {
    ctx,
    offer,
    spaces,
    labelOf,
    showHidden,
    onattached,
    onclose,
  }: {
    ctx: ModuleContext;
    /** The server's name for the folder. */
    offer: AvailableMount;
    spaces: readonly Space[];
    labelOf: (node: FileNode) => string;
    showHidden: boolean;
    onattached: (name: string) => void;
    onclose: () => void;
  } = $props();

  const t = mountsTexts();
  const words = dialogTexts();
  const w = frameTexts();
  const id = $props.id();
  let open = $state(true);
  let name = $state(untrack(() => offerName(offer)));
  /** The folders from a space's root down to the one shown; null shows the spaces. */
  let path = $state.raw<readonly FileNode[] | null>(null);
  let listingFailed = $state(false);
  let canAdd = $state<boolean | undefined>();
  let failure = $state<string | undefined>();
  let nameError = $state<string | undefined>();
  let busy = $state(false);
  /** The request nobody answered, sent again as it was: it may have been carried out. */
  let sent: { readonly body: string; readonly key: string } | null = null;

  // With one place to choose from, start in it.
  untrack(() => {
    const [only, another] = spaces;
    if (!only || another) return;
    getNode(ctx.api, only.root, ctx.signal).then(
      (root) => {
        path ??= [root];
      },
      () => undefined,
    );
  });

  const destination = $derived(path?.at(-1));
  const space = $derived(spaces.find((s) => s.root === path?.[0]?.id));
  const reason = $derived.by((): string | undefined => {
    if (!destination) return t.attach.choose;
    if (listingFailed) return w.unopened(labelOf(destination));
    if (!canReceive(destination))
      return w.refused.external(labelOf(destination));
    if (canAdd === false) return w.move.notInto(labelOf(destination));
    return undefined;
  });
  /** Who sees the files: the place decides, and a person must know before attaching. */
  const audience = $derived(
    !space || reason !== undefined
      ? undefined
      : space.kind === "home"
        ? t.attach.onlyYou
        : t.attach.everyone(space.name ?? null),
  );

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (!destination || reason !== undefined || busy) return;
    const wanted = name.trim();
    if (wanted === "") {
      nameError = words.enterName;
      return;
    }
    const request = {
      config_id: offer.config_id,
      parent: destination.id,
      name: wanted,
    };
    const body = JSON.stringify(request);
    if (sent?.body !== body) sent = { body, key: newKey() };
    busy = true;
    failure = undefined;
    nameError = undefined;
    try {
      await attachMount(ctx.api, request, sent.key, ctx.signal);
      onattached(wanted);
      open = false;
    } catch (error) {
      if (
        !unanswered(error) ||
        (error instanceof ProblemError && error.status === 409)
      )
        sent = null;
      if (refusedWith(error, "urn:stube:problem:files:name-conflict"))
        nameError = t.attach.taken(labelOf(destination));
      else
        failure =
          error instanceof ProblemError
            ? t.refused(error.detail ?? error.title)
            : w.unread.detail;
    } finally {
      busy = false;
    }
  }
</script>

<Dialog
  bind:open
  title={t.attach.title(offerName(offer))}
  description={t.attach.about}
  {onclose}
>
  <form id="{id}-form" class="attach" onsubmit={submit}>
    <TextField label={t.attach.name} bind:value={name} error={nameError} />
    <FolderPicker
      api={ctx.api}
      signal={ctx.signal}
      {spaces}
      {labelOf}
      {showHidden}
      bind:path
      bind:listingFailed
      bind:canAdd
      {busy}
      {reason}
    />
    {#if audience}<p class="audience" role="status">{audience}</p>{/if}
    {#if failure}<p class="failure" role="alert">{failure}</p>{/if}
  </form>
  {#snippet actions()}
    <Button
      variant="quiet"
      onclick={() => {
        open = false;
      }}
    >
      {words.cancel}
    </Button>
    <Button
      variant="primary"
      type="submit"
      form="{id}-form"
      disabled={reason !== undefined}
      loading={busy}
    >
      {t.attach.attach}
    </Button>
  {/snippet}
</Dialog>

<style>
  .attach {
    display: grid;
    gap: var(--space-3);
  }
  .audience,
  .failure {
    margin: 0;
  }
  .audience {
    color: var(--ink-muted);
  }
  .failure {
    color: var(--danger);
  }
</style>
