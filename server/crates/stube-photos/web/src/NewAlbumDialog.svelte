<script lang="ts">
  import { tick, untrack } from "svelte";
  import type { ApiAccess } from "@stube/sdk";
  import { ProblemError } from "@stube/sdk";
  import { Button, Dialog, Icon, TextField } from "@stube/ui";
  import {
    createAlbum,
    createKeyHolder,
    retriesWithSameKey,
    serverFieldErrors,
    type AlbumSummary,
    type DraftErrors,
  } from "./albums.ts";
  import { validateDraft } from "./album-text.ts";
  import { albumsTexts } from "./texts/albums-en.ts";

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
    /** The album was created. */
    oncreated: (album: AlbumSummary) => void;
    /** The dialog has closed after a success: the place to put focus. */
    onfocus: (album: AlbumSummary) => void;
    /** A create failed after its dialog was gone, so there is nowhere in the dialog to say so. */
    onfailed: (message: string) => void;
  } = $props();

  const catalogue = albumsTexts();
  const texts = catalogue.create;
  const formId = $props.id();
  const keys = createKeyHolder();
  let form: HTMLFormElement | undefined = $state();
  let title = $state("");
  let description = $state("");
  let errors: DraftErrors = $state({});
  let message: string | null = $state(null);
  /**
   * Counts the openings and closings of the dialog. A create belongs to the session it started in,
   * and an answer for an earlier one must not touch the one that is on screen.
   */
  let session = $state(0);
  /** The session whose create is running; the dialog stays until it has answered. */
  let pending: number | null = $state(null);
  const submitting = $derived(pending === session);
  let created: AlbumSummary | null = null;

  let wasOpen = false;
  $effect(() => {
    const now = open;
    if (now !== wasOpen) {
      untrack(() => {
        session += 1;
        if (now) {
          // Every opening is a session of its own: its fields and its idempotency key start over.
          title = "";
          description = "";
          errors = {};
          message = null;
          created = null;
          keys.reset();
        }
      });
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
    // A second Escape after a refused one closes a dialog in Chromium whatever `cancel` said; only
    // refusing the key itself holds it.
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

  function describe(error: unknown): string {
    if (
      error instanceof ProblemError &&
      error.status === 409 &&
      error.type === "urn:stube:problem:conflict"
    )
      return texts.pending;
    if (error instanceof ProblemError && error.status === 403)
      return texts.notAllowed;
    if (error instanceof ProblemError && error.status < 500)
      return error.detail ?? error.title;
    return error instanceof ProblemError ? texts.failed : texts.offline;
  }

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (submitting) return;
    message = null;
    const checked = validateDraft({ title, description }, catalogue);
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
      const album = await createAlbum(
        api,
        checked.value,
        keys.keyFor(checked.value),
        signal,
        texts.createFailed,
      );
      // The screen was left while the album was made: it shows on the next visit.
      if (signal.aborted) return;
      // The album exists whatever became of the dialog; only a dialog still on screen is closed.
      oncreated(album);
      if (mine !== session) return;
      keys.reset();
      created = album;
      open = false;
    } catch (error) {
      if (signal.aborted) return;
      if (mine !== session) {
        onfailed(texts.gone);
        return;
      }
      if (!retriesWithSameKey(error)) keys.reset();
      const fields =
        error instanceof ProblemError && error.status === 400
          ? serverFieldErrors(error)
          : {};
      if (
        fields.title !== undefined ||
        fields.description !== undefined ||
        fields.other !== undefined
      ) {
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

<Dialog bind:open title={texts.title} onclose={closed}>
  <form id={formId} bind:this={form} class="form" novalidate onsubmit={submit}>
    <TextField
      label={texts.name}
      bind:value={title}
      error={errors.title}
      required
      autocomplete="off"
      oninput={() => {
        errors = { ...errors, title: undefined };
      }}
    />
    <TextField
      label={texts.description}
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
      {texts.cancel}
    </Button>
    <Button type="submit" form={formId} variant="primary" loading={submitting}>
      {texts.submit}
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
