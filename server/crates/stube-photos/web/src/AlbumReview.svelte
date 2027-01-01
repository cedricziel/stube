<script lang="ts">
  import { onDestroy } from "svelte";
  import type { ModuleContext } from "@stube/sdk";
  import { clientOf, type Schemas } from "./client.ts";
  import { Button, Dialog, MenuButton } from "@stube/ui";
  import { albumPath, getAlbum, parseAlbumRoute } from "./albums.ts";
  import { addAlbumTexts } from "./texts/add-en.ts";

  let {
    ctx,
    signal,
    onnavigate,
  }: {
    ctx: ModuleContext;
    signal: AbortSignal;
    onnavigate: (path: string) => void;
  } = $props();

  const words = addAlbumTexts().review;
  type Suggestion = Schemas["PhotosAlbumSuggestion"];
  type Review = Suggestion & { title: string };
  let open = $state(false);
  let review = $state.raw<Review>();
  let checking = $state(false);
  let unavailable = $state(false);
  let request: AbortController | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let identity = $state.raw<typeof ctx.session>();

  function clear(): void {
    request?.abort();
    request = undefined;
    clearTimeout(timer);
    review = undefined;
    identity = undefined;
    checking = false;
  }

  function cancel(): void {
    clear();
    open = false;
  }

  function discard(): void {
    clear();
    unavailable = true;
  }

  onDestroy(clear);
  $effect(() => {
    signal.addEventListener("abort", cancel);
    return () => {
      signal.removeEventListener("abort", cancel);
    };
  });

  async function check(previous?: Review): Promise<void> {
    if (checking || signal.aborted) return;
    if (!previous) {
      identity = { ...ctx.session };
      unavailable = false;
      open = true;
    }
    const controller = new AbortController();
    request = controller;
    const pending = AbortSignal.any([signal, controller.signal]);
    const current = () =>
      open &&
      !pending.aborted &&
      identity?.kind === "user" &&
      identity.accountId !== null &&
      ctx.session.kind === identity.kind &&
      identity.accountId === ctx.session.accountId &&
      identity.householdId === ctx.session.householdId;
    checking = true;
    try {
      if (!current()) throw new Error();
      const { data } = await clientOf(ctx.api).GET(
        "/api/photos/v1/album-handoff",
        {
          signal: pending,
          init: { cache: "no-store", redirect: "error" },
        },
      );
      const { album, expires_at } = data;
      pending.throwIfAborted();
      if (
        !current() ||
        typeof album !== "string" ||
        parseAlbumRoute(albumPath(album))?.kind !== "detail" ||
        typeof expires_at !== "string" ||
        !(Date.parse(expires_at) > Date.now())
      )
        throw new Error();
      if (previous) {
        if (previous.album !== album || previous.expires_at !== expires_at)
          throw new Error();
        cancel();
        onnavigate(albumPath(album));
        return;
      }
      const detail = await getAlbum(ctx.api, album, pending);
      pending.throwIfAborted();
      const left = Date.parse(expires_at) - Date.now();
      if (!current() || detail.id !== album || left <= 0) throw new Error();
      review = { album, expires_at, title: detail.title };
      checking = false;
      timer = setTimeout(discard, left);
    } catch {
      if (!pending.aborted) discard();
    }
  }

  // Escape and mobile Back fire cancel before the queued close event. A
  // confirmation reply in between must never navigate.
  function watchCancel(node: HTMLElement) {
    const dialog = node.closest("dialog");
    dialog?.addEventListener("cancel", cancel);
    return {
      destroy() {
        dialog?.removeEventListener("cancel", cancel);
      },
    };
  }
</script>

<!-- Where the title's line has no room for both, the suggestion moves into a menu. -->
<span class="named">
  <Button variant="quiet" onclick={() => check()}>{words.open}</Button>
</span>
<span class="in-menu">
  <MenuButton
    label={words.menu}
    icon="more"
    variant="quiet"
    items={[{ id: "review", label: words.open, onselect: () => void check() }]}
  />
</span>
<Dialog bind:open title={words.title} onclose={clear}>
  <div class="review" use:watchCancel>
    {#if unavailable}
      <p role="status">{words.unavailable}</p>
    {:else if review && identity}
      <dl>
        <dt>{words.album}</dt>
        <dd><bdi>{review.title}</bdi></dd>
        <dt>{words.albumId}</dt>
        <dd>{review.album}</dd>
        <dt>{words.server}</dt>
        <dd>{location.origin}</dd>
        <dt>{words.account}</dt>
        <dd><bdi>{identity.displayName}</bdi></dd>
        <dd>{identity.accountId}</dd>
        <dt>{words.household}</dt>
        <dd>{identity.householdId}</dd>
      </dl>
      <p>{words.compare}</p>
    {:else}
      <p role="status">{words.checking}</p>
    {/if}
  </div>
  {#snippet actions()}
    <Button onclick={cancel}>{unavailable ? words.close : words.cancel}</Button>
    {#if review}
      <Button
        variant="primary"
        loading={checking}
        onclick={() => check(review)}
      >
        {words.confirm}
      </Button>
    {/if}
  {/snippet}
</Dialog>

<style>
  .in-menu {
    display: none;
  }
  /* The width the title and both named buttons need; `head` is the Albums title line. */
  @container head (max-width: 26rem) {
    .named {
      display: none;
    }
    .in-menu {
      display: contents;
    }
  }
  /* The title line the dialog sits in keeps its own words on one line. */
  .review {
    white-space: normal;
  }
  dl,
  dd {
    margin: 0;
    overflow-wrap: anywhere;
  }
  dt {
    color: var(--ink-muted);
    font: var(--type-meta);
  }
  dd + dt,
  p {
    margin-block: var(--space-3) 0;
  }
</style>
