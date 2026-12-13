<script lang="ts">
  import { tick } from "svelte";
  import type { ApiAccess } from "@stube/sdk";
  import { ProblemError } from "@stube/sdk";
  import { Button, Dialog, Icon, TextField } from "@stube/ui";
  import {
    createAlbum,
    createKeyHolder,
    retriesWithSameKey,
    serverFieldErrors,
    validateDraft,
    type AlbumSummary,
    type DraftErrors,
  } from "./albums.ts";

  let {
    open = $bindable(false),
    api,
    signal,
    oncreated,
    onfocus,
    onfailed,
  }: {
    open?: boolean;
    api: ApiAccess;
    signal: AbortSignal;
    /** The album was created, whether or not the dialog is still there to show it. */
    oncreated: (album: AlbumSummary) => void;
    /** The dialog has closed after a success: the place to put focus. */
    onfocus: (album: AlbumSummary) => void;
    /** A create failed after the dialog was closed, with nothing left to show it in. */
    onfailed: () => void;
  } = $props();

  const formId = $props.id();
  const keys = createKeyHolder();
  let form: HTMLFormElement | undefined = $state();
  let title = $state("");
  let description = $state("");
  let errors: DraftErrors = $state({});
  let message: string | null = $state(null);
  /** Counts the times the dialog was opened: an answer for an earlier one is not this one's. */
  let session = 0;
  /** The session whose create is running. */
  let pending: number | null = $state(null);
  let current = $state(0);
  const submitting = $derived(pending === current);
  let created: AlbumSummary | null = null;

  let wasOpen = false;
  $effect(() => {
    const now = open;
    if (now && !wasOpen) {
      // Every opening is a session of its own: its fields and its idempotency key start over.
      session += 1;
      current = session;
      title = "";
      description = "";
      errors = {};
      message = null;
      keys.reset();
    }
    wasOpen = now;
  });

  function closed(): void {
    if (created) onfocus(created);
    created = null;
  }

  function describe(error: unknown): string {
    if (error instanceof ProblemError && error.status === 403) return "You can't create albums";
    if (error instanceof ProblemError && error.status < 500)
      return error.detail ?? error.title;
    return error instanceof ProblemError
      ? "The album could not be created. Try again."
      : "The album could not be created. Check your connection and try again.";
  }

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (submitting) return;
    message = null;
    const checked = validateDraft({ title, description });
    if (!checked.ok) {
      errors = checked.errors;
      await tick();
      form?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
      return;
    }
    errors = {};
    const mine = session;
    pending = mine;
    try {
      const album = await createAlbum(api, checked.value, keys.keyFor(checked.value), signal);
      if (mine === session) keys.reset();
      oncreated(album);
      if (open && mine === session) {
        created = album;
        open = false;
      }
    } catch (error) {
      if (signal.aborted) return;
      if (mine === session && !retriesWithSameKey(error)) keys.reset();
      if (!open || mine !== session) {
        onfailed();
        return;
      }
      const fields = error instanceof ProblemError && error.status === 400 ? serverFieldErrors(error) : {};
      if (fields.title !== undefined || fields.description !== undefined || fields.other !== undefined) {
        errors = { ...fields };
        message = fields.other ?? null;
        await tick();
        form?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
      } else {
        message = describe(error);
      }
    } finally {
      if (pending === mine) pending = null;
    }
  }
</script>

<Dialog bind:open title="New album" onclose={closed}>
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
      {#if message}<p class="message"><Icon name="error" size="sm" />{message}</p>{/if}
    </div>
  </form>
  {#snippet actions()}
    <Button
      onclick={() => {
        open = false;
      }}>Cancel</Button
    >
    <Button type="submit" form={formId} variant="primary" loading={submitting}>Create album</Button>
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
