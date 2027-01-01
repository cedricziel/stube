<script lang="ts" module>
  /** The stylesheets of the runtime chunks, set by the share page's build. */
  declare const STUBE_RUNTIME_STYLES: readonly string[] | undefined;
</script>

<script lang="ts">
  import { CONTRACT_VERSION } from "@stube/sdk";
  import { Button, ProgressBar } from "@stube/ui";
  import { flushSync, onDestroy, onMount } from "svelte";
  import Mark from "../apps/Mark.svelte";
  import type { BundleInfo, ManifestModule } from "../boot/types.ts";
  import { Progress, type ProgressTask } from "../context/progress.ts";
  import { shellTheme } from "../context/services.ts";
  import ToastRegion from "../context/ToastRegion.svelte";
  import { Toasts } from "../context/toasts.ts";
  import { ModuleLoader } from "../loader/loader.ts";
  import ModuleView from "../loader/ModuleView.svelte";
  import { createLinkContext } from "./context.ts";
  import { startMedia } from "./media.ts";
  import { type Grant, LinkSession, redeem } from "./redeem.ts";
  import { browserLanguage, promise, translated, words } from "./words.ts";

  let {
    secret,
    password,
    grant,
  }: { secret: string; password: string | undefined; grant: Grant } = $props();

  let phase = $state<"opening" | "open" | "gone" | "failed" | "closed">(
    "opening",
  );
  // What is shown is known from the grant; a link that is over shows nothing.
  // svelte-ignore state_referenced_locally
  const own = translated(grant.object) ? browserLanguage() : "en";
  const language = $derived(phase === "gone" ? browserLanguage() : own);
  const w = $derived(words(language));
  $effect(() => {
    document.documentElement.lang = language;
  });
  let title = $state<string>();
  let missing = $state(false);
  let module = $state.raw<ManifestModule>();
  let tasks = $state.raw<readonly ProgressTask[]>([]);

  let header: HTMLElement;
  let sentence = $state<HTMLElement>();
  /** The list whose scrolling took the sentence away. */
  let readPast = $state.raw<Element>();

  /** With large text the sentence takes the room of the list, so it scrolls away with it. */
  function scrolled(list: Element) {
    if (readPast) {
      if (list === readPast && list.scrollTop <= 0) readPast = undefined;
      return;
    }
    const before = header.offsetHeight;
    if (!sentence || before * 4 < window.innerHeight) return;
    // Further than it is tall, so that the list isn't back at its top once it is gone.
    if (list.scrollTop < sentence.offsetHeight + 24) return;
    const top = list.scrollTop;
    flushSync(() => (readPast = list));
    list.scrollTop = top - (before - header.offsetHeight);
  }

  // Another list in its place, which may be too short to scroll, starts at its top.
  $effect(() => {
    const list = readPast;
    if (!list) return;
    const seen = new ResizeObserver(() => {
      if (!list.isConnected) readPast = undefined;
    });
    seen.observe(list);
    return () => {
      seen.disconnect();
    };
  });

  const toasts = new Toasts();
  const progress = new Progress();
  const stopProgress = progress.subscribe(() => (tasks = progress.tasks));
  const theme = shellTheme((query) => window.matchMedia(query)).state;
  // A grant belongs to one mount of this component; a new link makes a new one.
  // svelte-ignore state_referenced_locally
  const link = new LinkSession(
    grant,
    () => redeem(secret, fetch, password),
    () => (phase = "gone"),
  );
  // What lets a recording play without being held: absent where the browser cannot.
  const media = startMedia(link, () => {
    toasts.show(words(own).tooManyRequests, {
      kind: "error",
    });
  });
  // The loader's own copy of the runtime's styles, beside what this page links itself.
  const loader = new ModuleLoader({
    contract: CONTRACT_VERSION,
    svelte: "",
    manifestSvelte: "",
    sharedStyles: () =>
      (typeof STUBE_RUNTIME_STYLES === "undefined" ? [] : STUBE_RUNTIME_STYLES)
        .map((href) =>
          Object.assign(document.createElement("link"), {
            rel: "stylesheet",
            href,
          }),
        )
        .concat([
          ...document.querySelectorAll<HTMLLinkElement>("link[rel=stylesheet]"),
        ]),
  });

  async function open() {
    phase = "opening";
    const id = link.grant.object.split(":")[1] ?? "";
    try {
      const response = await fetch(`/ui/link-entry/${id}`, {
        signal: AbortSignal.timeout(15_000),
        credentials: "omit",
        referrerPolicy: "no-referrer",
      });
      if (response.status === 404) {
        phase = "gone";
        return;
      }
      if (!response.ok) throw new Error();
      const { build, bundle } = (await response.json()) as {
        build: string;
        bundle: BundleInfo;
      };
      module = {
        id,
        version: build,
        authorized: true,
        surface: { nav: null, routes: [], open_with: [], share_targets: [] },
        bundle,
        content_reads: [],
      };
      await media?.ready;
      phase = "open";
    } catch {
      phase = "failed";
    }
  }

  const context = (of: ManifestModule) => (signal: AbortSignal) =>
    createLinkContext(
      {
        link,
        fetch: (input, init) => fetch(input, init),
        origin: location.origin,
        history: window.history,
        events: window,
        theme,
        toasts,
        progress,
        setTitle: (next, shared) => {
          if (shared) title = next;
          document.title = next;
        },
        setMissing: (gone) => (missing = gone),
        close: () => (phase = "closed"),
        streamUrl: media?.streamUrl,
        locale: navigator.language,
        timeZone: Intl.DateTimeFormat().resolvedOptions().timeZone,
      },
      of,
      signal,
    );

  // A page that says it is over asks nothing more of the link.
  $effect(() => {
    if (phase !== "closed" && phase !== "gone") return;
    link.stop();
    media?.release();
  });

  onMount(() => {
    void open();
  });
  onDestroy(() => {
    link.stop();
    media?.release();
    stopProgress();
  });
</script>

<div class="page">
  <header bind:this={header}>
    <span class="mark"><Mark /></span>
    <div>
      <h1>{phase === "gone" ? w.deadTitle : (title ?? w.shared)}</h1>
      {#if phase === "open" && !missing && !readPast}
        <p bind:this={sentence}>
          {w.sharedBy}
          {promise(grant.object, w)}
        </p>
      {/if}
    </div>
  </header>
  <main>
    {#if phase === "opening"}
      <p role="status">{w.opening}</p>
    {:else if phase === "gone"}
      <p role="status">{w.askAgain}</p>
    {:else if phase === "failed"}
      <p role="alert">{w.checkConnection}</p>
      <Button variant="primary" onclick={() => void open()}>
        {w.tryAgain}
      </Button>
    {:else if phase === "closed"}
      <p role="status">{w.closed}</p>
    {:else if module}
      <ModuleView
        {module}
        {loader}
        mountTimeoutMs={20_000}
        context={context(module)}
        onclose={() => (phase = "closed")}
        onscrolled={scrolled}
        words={{
          loading: w.opening,
          failed: w.didNotLoad,
          advice: w.checkConnection,
          unfit: w.didNotLoad,
          tryAgain: w.tryAgain,
        }}
      />
    {/if}
  </main>
  {#if tasks.length > 0}
    <footer>
      {#each tasks as task (task.module + task.id)}
        <ProgressBar
          label={task.label}
          value={task.total ? task.done / task.total : undefined}
        />
      {/each}
    </footer>
  {/if}
  <ToastRegion {toasts} words={w.toasts} />
</div>

<style>
  .page {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: auto minmax(0, 1fr) auto;
    block-size: 100dvh;
    background: var(--surface);
    color: var(--ink);
  }
  header {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
    border-block-end: 1px solid var(--line);
    overflow-wrap: anywhere;
  }
  h1,
  p {
    margin: 0;
  }
  h1 {
    font: var(--type-heading);
  }
  header p {
    color: var(--ink-muted);
    font: var(--type-meta);
  }
  main {
    min-block-size: 0;
  }
  main > :global(p),
  main > :global(.button) {
    margin: var(--space-4);
  }
  /* Below the shared view, which gives them the room: over it they hide a player's controls. */
  .page > :global(.toasts) {
    position: static;
  }
  .page :global(.toast) {
    margin-block: var(--space-2);
  }
  footer {
    padding: var(--space-2) var(--space-4);
    border-block-start: 1px solid var(--line);
  }
</style>
