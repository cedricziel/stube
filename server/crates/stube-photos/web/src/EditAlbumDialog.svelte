<script lang="ts">
  import { tick, untrack } from "svelte";
  import type { ApiAccess } from "@stube/sdk";
  import { Button, Dialog, Icon, Select, TextField } from "@stube/ui";
  import {
    createEditKeyHolder,
    editBody,
    editFailure,
    stamp,
    updateAlbum,
    type AlbumDetail,
    type DraftErrors,
  } from "./albums.ts";
  import { validateDraft } from "./album-text.ts";
  import { sortLabel, sortOptions } from "./album-page-text.ts";
  import { albumPageTexts } from "./texts/album-en.ts";
  import { albumsTexts } from "./texts/albums-en.ts";

  /** What the album now says in a field the member also changed; the sort by its readable name. */
  interface Elsewhere extends DraftErrors {
    sort?: string | undefined;
  }

  const catalogue = albumsTexts();
  const page = albumPageTexts();
  const texts = page.edit;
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
     * caller keeps its data right and says nothing. `sentAt` is when the request was sent, on the
     * clock of `stamp`.
     */
    onsaved: (saved: AlbumDetail, late: boolean, sentAt: number) => void;
    /** Reads the album again after a 412; the new `album` arrives through the prop. */
    onrefresh: () => Promise<AlbumDetail | null>;
  } = $props();

  const formId = $props.id();
  const keys = createEditKeyHolder();
  let form: HTMLFormElement | undefined = $state();
  let title = $state("");
  let description = $state("");
  let sort = $state("");
  let errors: DraftErrors = $state({});
  /** The words the draft started from, or from the album as last read: what "untouched" means. */
  let base = { title: "", description: "", sort: "" };
  /** What the album now says in a field the member also changed, shown beside that field. */
  let elsewhere: Elsewhere = $state({});
  let message: string | null = $state(null);
  /** Something the save did that is not a fault, shown where a fault would be. */
  let notice: string | null = $state(null);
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
          sort = album.sort;
          base = {
            title: album.title,
            description: album.description,
            sort: album.sort,
          };
          elsewhere = {};
          errors = {};
          message = null;
          notice = null;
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

  /** The sorts to choose from; one this client does not know still shows, as the server names it. */
  const sorts = $derived(sortOptions(album.sort, page));

  const shown = (text: string): string =>
    text.length > 60 ? `${text.slice(0, 60)}…` : text;

  /**
   * Takes a fresh album into the draft after a refusal as stale. A field the member did not touch
   * shows what the album says now, so the next save cannot put the old words back; one they changed
   * keeps their words, and says what is there now when that is something else.
   */
  function rebase(fresh: AlbumDetail): void {
    const next: Elsewhere = {};
    if (sort === base.sort) sort = fresh.sort;
    else if (fresh.sort !== base.sort && fresh.sort !== sort)
      next.sort = sortLabel(fresh.sort, page);
    if (title.trim() === base.title) title = fresh.title;
    else if (fresh.title !== base.title && fresh.title !== title.trim())
      next.title = fresh.title;
    if (description === base.description) description = fresh.description;
    else if (
      fresh.description !== base.description &&
      fresh.description !== description
    )
      next.description = fresh.description;
    elsewhere = next;
    base = {
      title: fresh.title,
      description: fresh.description,
      sort: fresh.sort,
    };
  }

  const focusFault = async (): Promise<void> => {
    await tick();
    form?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
  };

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (submitting) return;
    message = null;
    notice = null;
    const checked = validateDraft({ title, description }, catalogue);
    if (!checked.ok) {
      errors = checked.errors;
      await focusFault();
      return;
    }
    errors = {};
    const edit = editBody(album, { ...checked.value, sort });
    if (Object.keys(edit).length === 0) {
      open = false;
      return;
    }
    const mine = session;
    const left = (): boolean => destroyed || mine !== session;
    const target = album.id;
    const submittedSort = sort;
    const key = keys.keyFor(target, album.revision, edit);
    pending = mine;
    const sentAt = stamp();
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
      const late = left();
      onsaved(saved, late, sentAt);
      if (late) return;
      if (
        title.trim() === checked.value.title &&
        description === checked.value.description &&
        sort === submittedSort
      ) {
        open = false;
        return;
      }
      // The fields stayed open while the save ran: what was typed since is not saved, and is not
      // thrown away. What is saved is the base now, so the next save carries only what differs.
      base = {
        title: saved.title,
        description: saved.description,
        sort: saved.sort,
      };
      elsewhere = {};
      notice = texts.savedPartly;
    } catch (error) {
      if (signal.aborted || left()) return;
      const failure = editFailure(error, texts.failed);
      if (failure.kind !== "failed" || !failure.retry) keys.release(key);
      if (failure.kind === "stale") {
        message = texts.stale;
        const fresh = await onrefresh();
        if (left()) return;
        if (fresh === null) message = texts.notReloaded;
        else rebase(fresh);
      } else if (failure.kind === "gone") {
        message = texts.gone;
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

<Dialog bind:open title={texts.title}>
  <form id={formId} bind:this={form} class="form" novalidate onsubmit={submit}>
    <TextField
      label={texts.name}
      bind:value={title}
      error={errors.title}
      description={elsewhere.title === undefined
        ? undefined
        : texts.elsewhere(shown(elsewhere.title))}
      required
      autocomplete="off"
      oninput={() => {
        errors = { ...errors, title: undefined };
        elsewhere = { ...elsewhere, title: undefined };
      }}
    />
    <TextField
      label={texts.description}
      bind:value={description}
      error={errors.description}
      description={elsewhere.description === undefined
        ? undefined
        : texts.elsewhere(shown(elsewhere.description))}
      autocomplete="off"
      oninput={() => {
        errors = { ...errors, description: undefined };
        elsewhere = { ...elsewhere, description: undefined };
      }}
    />
    <Select
      label={texts.sort}
      options={sorts}
      bind:value={sort}
      onchange={() => {
        elsewhere = { ...elsewhere, sort: undefined };
      }}
    />
    <div role="status">
      {#if notice}<p class="notice">
          {notice}
        </p>{/if}{#if elsewhere.sort !== undefined}<p class="notice">
          {texts.sortElsewhere(elsewhere.sort)}
        </p>{/if}
    </div>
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
      {texts.save}
    </Button>
  {/snippet}
</Dialog>

<style>
  .form {
    display: grid;
    gap: var(--space-4);
  }
  .notice {
    margin: 0;
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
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
