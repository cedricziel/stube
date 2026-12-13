<script lang="ts">
  import { tick, untrack } from "svelte";
  import type { ApiAccess } from "@stube/sdk";
  import { Button, Dialog, Icon, TextField } from "@stube/ui";
  import {
    createEditKeyHolder,
    editBody,
    editFailure,
    updateAlbum,
    validateDraft,
    type AlbumDetail,
    type DraftErrors,
  } from "./albums.ts";

  let {
    open = $bindable(false),
    api,
    signal,
    album,
    onsaved,
    onrefresh,
  }: {
    open?: boolean;
    api: ApiAccess;
    signal: AbortSignal;
    /** The album as last read; its `revision` is what a save is held against. */
    album: AlbumDetail;
    /**
     * The edit was recorded. `late` when the dialog it came from is no longer on screen, so the
     * caller keeps its data right and says nothing.
     */
    onsaved: (saved: AlbumDetail, late: boolean) => void;
    /** Reads the album again after a 412; the new `album` arrives through the prop. */
    onrefresh: () => Promise<AlbumDetail | null>;
  } = $props();

  const formId = $props.id();
  const keys = createEditKeyHolder();
  let form: HTMLFormElement | undefined = $state();
  let title = $state("");
  let description = $state("");
  let errors: DraftErrors = $state({});
  let message: string | null = $state(null);
  /** Counts the openings and closings: a save belongs to the session it started in. */
  let session = $state(0);
  /** The session whose save is running; the dialog stays until it has answered. */
  let pending: number | null = $state(null);
  const submitting = $derived(pending === session);
  let destroyed = false;

  $effect(() => () => {
    destroyed = true;
  });

  let wasOpen = false;
  $effect(() => {
    const now = open;
    if (now !== wasOpen) {
      untrack(() => {
        session += 1;
        if (now) {
          // Every opening is a session of its own: the fields start from the album as it is.
          title = album.title;
          description = album.description;
          errors = {};
          message = null;
          keys.reset();
        }
      });
    }
    wasOpen = now;
  });

  // Escape would close the dialog on a save that has not answered yet, and with it the place the
  // answer is shown in.
  $effect(() => {
    const dialog = form?.closest("dialog");
    if (!dialog) return;
    const keep = (event: Event) => {
      if (submitting) event.preventDefault();
    };
    // A second Escape after a refused one closes a dialog in Chromium whatever `cancel` said.
    const keepKey = (event: KeyboardEvent) => {
      if (submitting && event.key === "Escape") event.preventDefault();
    };
    dialog.addEventListener("cancel", keep);
    dialog.addEventListener("keydown", keepKey);
    return () => {
      dialog.removeEventListener("cancel", keep);
      dialog.removeEventListener("keydown", keepKey);
    };
  });

  const focusFault = async (): Promise<void> => {
    await tick();
    form?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
  };

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (submitting) return;
    message = null;
    const checked = validateDraft({ title, description });
    if (!checked.ok) {
      errors = checked.errors;
      await focusFault();
      return;
    }
    errors = {};
    const edit = editBody(album, checked.value);
    if (Object.keys(edit).length === 0) {
      open = false;
      return;
    }
    const mine = session;
    const target = album.id;
    const key = keys.keyFor(target, album.revision, edit);
    pending = mine;
    try {
      const saved = await updateAlbum(
        api,
        target,
        album.revision,
        edit,
        key,
        signal,
      );
      if (signal.aborted) return;
      keys.release(key);
      const late = destroyed || mine !== session;
      onsaved(saved, late);
      if (!late) open = false;
    } catch (error) {
      if (signal.aborted || destroyed || mine !== session) return;
      const failure = editFailure(error);
      if (failure.kind !== "failed" || !failure.retry) keys.release(key);
      if (failure.kind === "stale") {
        message = "This album changed. Review and save again.";
        const fresh = await onrefresh();
        if (destroyed || mine !== session) return;
        if (fresh === null)
          message = "This album changed and couldn't be reloaded. Try again.";
      } else if (failure.kind === "gone") {
        message = "That album isn't available any more";
      } else if (failure.kind === "fields") {
        errors = {
          title: failure.errors.title,
          description: failure.errors.description,
        };
        message = failure.errors.other ?? null;
        await focusFault();
      } else {
        message = failure.message;
      }
    } finally {
      if (pending === mine) pending = null;
    }
  }
</script>

<Dialog bind:open title="Edit album">
  <form id={formId} bind:this={form} class="form" novalidate onsubmit={submit}>
    <TextField
      label="Title"
      bind:value={title}
      error={errors.title}
      required
      autocomplete="off"
      oninput={() => {
        errors = { ...errors, title: undefined };
      }}
    />
    <TextField
      label="Description"
      bind:value={description}
      error={errors.description}
      autocomplete="off"
      oninput={() => {
        errors = { ...errors, description: undefined };
      }}
    />
    <div role="alert">
      {#if message}<p class="message">
          <Icon name="error" size="sm" />{message}
        </p>{/if}
    </div>
  </form>
  {#snippet actions()}
    <Button
      disabled={submitting}
      onclick={() => {
        open = false;
      }}
    >
      Cancel
    </Button>
    <Button type="submit" form={formId} variant="primary" loading={submitting}>
      Save
    </Button>
  {/snippet}
</Dialog>

<style>
  .form {
    display: grid;
    gap: var(--space-4);
  }
  .message {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    margin: 0;
    color: var(--danger);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
</style>
