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
  }: {
    open?: boolean;
    api: ApiAccess;
    signal: AbortSignal;
    /** The album was created. */
    oncreated: (album: AlbumSummary) => void;
    /** The dialog has closed after a success: the place to put focus. */
    onfocus: (album: AlbumSummary) => void;
  } = $props();

  const formId = $props.id();
  const keys = createKeyHolder();
  let form: HTMLFormElement | undefined = $state();
  let title = $state("");
  let description = $state("");
  let errors: DraftErrors = $state({});
  let message: string | null = $state(null);
  /** A create is running; the dialog stays until it has answered. */
  let submitting = $state(false);
  let created: AlbumSummary | null = null;

  let wasOpen = false;
  $effect(() => {
    const now = open;
    if (now && !wasOpen) {
      // Every opening is a session of its own: its fields and its idempotency key start over.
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

  // Escape would close the dialog on a create that has not answered yet, and with it the place the
  // answer is shown in.
  $effect(() => {
    const dialog = form?.closest("dialog");
    if (!dialog) return;
    const keep = (event: Event) => {
      if (submitting) event.preventDefault();
    };
    dialog.addEventListener("cancel", keep);
    return () => {
      dialog.removeEventListener("cancel", keep);
    };
  });

  function describe(error: unknown): string {
    if (error instanceof ProblemError && error.status === 409 && error.type === "urn:stube:problem:conflict")
      return "Still creating this album. Try again in a moment.";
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
    submitting = true;
    try {
      const album = await createAlbum(api, checked.value, keys.keyFor(checked.value), signal);
      // The screen was left while the album was made: it shows on the next visit.
      if (signal.aborted) return;
      keys.reset();
      oncreated(album);
      created = album;
      open = false;
    } catch (error) {
      if (signal.aborted) return;
      if (!retriesWithSameKey(error)) keys.reset();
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
      submitting = false;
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
      disabled={submitting}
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
