<script lang="ts">
  import type { ModuleContext, MountHandle } from "@stube/sdk";
  import { Button, EmptyState } from "@stube/ui";
  import { onMount } from "svelte";
  import type { ManifestModule } from "../boot/types.ts";
  import { errorMessage } from "../context/http.ts";
  import { LoadError, type ModuleLoader, unmountWithin } from "./loader.ts";

  let {
    module,
    loader,
    context,
    onclose,
    onscrolled,
    unmountTimeoutMs = 5_000,
    mountTimeoutMs,
    words,
  }: {
    module: ManifestModule;
    loader: ModuleLoader;
    /** The window's context for one mount; `signal` aborts when that mount ends. */
    context: (signal: AbortSignal) => ModuleContext;
    onclose: () => void;
    /** Told of every scroll in the module, whose scroll events don't leave its shadow root. */
    onscrolled?: (scroller: Element) => void;
    unmountTimeoutMs?: number;
    /** How long a mount may take before it counts as failed; without it, as long as it needs. */
    mountTimeoutMs?: number | undefined;
    /** Given, not imported: a link's page does without the desktop's texts. */
    words: {
      /** Shown until the module is there. */
      loading?: string;
      failed: string;
      /** Said instead of what went wrong when trying again may help. */
      advice?: string;
      unfit: string;
      tryAgain: string;
      /** Without it there is no window to close. */
      closeWindow?: string;
    };
  } = $props();

  let host: HTMLDivElement;
  let failure: { message: string; retryable: boolean } | null = $state(null);
  let mounted = $state(false);
  let current: { handle: MountHandle | null; abort: AbortController } | null =
    null;

  /** `mounting`, or a failure after `ms`; what mounts later is ended at once. */
  async function within(
    mounting: Promise<MountHandle>,
    ms: number | undefined,
  ): Promise<MountHandle> {
    if (ms === undefined) return mounting;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const limit = new Promise<never>((_, fail) => {
      timer = setTimeout(() => {
        fail(new LoadError(`${module.id} did not load in time`));
        void mounting.then(
          (late) => unmountWithin(late, unmountTimeoutMs),
          () => undefined,
        );
      }, ms);
    });
    try {
      return await Promise.race([mounting, limit]);
    } finally {
      clearTimeout(timer);
    }
  }

  async function start(): Promise<void> {
    failure = null;
    mounted = false;
    const abort = new AbortController();
    const mounting = { handle: null as MountHandle | null, abort };
    current = mounting;
    let handle: MountHandle;
    try {
      handle = await within(
        loader.mount(host, module, context(abort.signal)),
        mountTimeoutMs,
      );
    } catch (error) {
      console.error(error);
      abort.abort();
      if (current === mounting)
        failure = {
          message: errorMessage(error),
          retryable: !(error instanceof LoadError) || error.retryable,
        };
      return;
    }
    if (current === mounting) {
      mounting.handle = handle;
      mounted = true;
      if (onscrolled)
        for (const root of [host, host.shadowRoot])
          root?.addEventListener(
            "scroll",
            ({ target }) => {
              if (target instanceof Element) onscrolled(target);
            },
            { capture: true, passive: true, signal: abort.signal },
          );
    }
    // Closed or retried while mounting: end this mount now.
    else {
      await unmountWithin(handle, unmountTimeoutMs);
      abort.abort();
    }
  }

  /** Ends the mount: `unmount`, then aborts its signal. False when `unmount` failed or hung. */
  export async function teardown(): Promise<boolean> {
    const ended = current;
    current = null;
    if (!ended) return true;
    const ok = ended.handle
      ? await unmountWithin(ended.handle, unmountTimeoutMs)
      : true;
    ended.abort.abort();
    if (!ok)
      failure = {
        message: `${module.id} did not stop within ${String(unmountTimeoutMs / 1000)} s`,
        retryable: true,
      };
    return ok;
  }

  async function retry(): Promise<void> {
    await teardown();
    await start();
  }

  onMount(() => {
    void start();
    return () => void teardown();
  });
</script>

{#if words.loading && !mounted && failure === null}
  <p role="status">{words.loading}</p>
{/if}
<!-- An app in another language than English says so on its own elements. -->
<div class="host" lang="en" bind:this={host} hidden={failure !== null}></div>
{#if failure !== null}
  <div class="failed">
    <EmptyState
      icon="error"
      tone="danger"
      title={failure.retryable ? words.failed : words.unfit}
      description={(failure.retryable ? words.advice : undefined) ??
        failure.message}
    >
      {#snippet actions()}
        {#if failure?.retryable}
          <Button variant="primary" onclick={retry}>{words.tryAgain}</Button>
        {/if}
        {#if words.closeWindow}
          <Button onclick={onclose}>{words.closeWindow}</Button>
        {/if}
      {/snippet}
    </EmptyState>
  </div>
{/if}

<style>
  .host,
  .failed {
    block-size: 100%;
    overflow: auto;
  }

  .failed {
    display: grid;
    place-items: center;
  }
</style>
