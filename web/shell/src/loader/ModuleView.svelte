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
    unmountTimeoutMs = 5_000,
    words,
  }: {
    module: ManifestModule;
    loader: ModuleLoader;
    /** The window's context for one mount; `signal` aborts when that mount ends. */
    context: (signal: AbortSignal) => ModuleContext;
    onclose: () => void;
    unmountTimeoutMs?: number;
    /** For a page that is not a desktop: it says when it is loading and offers no window to close. */
    words?: { loading: string; failed: string; advice: string } | undefined;
  } = $props();

  let host: HTMLDivElement;
  let failure: { message: string; retryable: boolean } | null = $state(null);
  let mounted = $state(false);
  let current: { handle: MountHandle | null; abort: AbortController } | null =
    null;

  async function start(): Promise<void> {
    failure = null;
    mounted = false;
    const abort = new AbortController();
    const mounting = { handle: null as MountHandle | null, abort };
    current = mounting;
    let handle: MountHandle;
    try {
      handle = await loader.mount(host, module, context(abort.signal));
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

{#if words && !mounted && failure === null}
  <p role="status">{words.loading}</p>
{/if}
<div class="host" bind:this={host} hidden={failure !== null}></div>
{#if failure !== null}
  <div class="failed">
    <EmptyState
      icon="error"
      tone="danger"
      title={failure.retryable
        ? (words?.failed ?? "This app stopped working")
        : "This app can't run in this version of Stube"}
      description={words && failure.retryable ? words.advice : failure.message}
    >
      {#snippet actions()}
        {#if failure?.retryable}
          <Button variant="primary" onclick={retry}>Try again</Button>
        {/if}
        {#if !words}<Button onclick={onclose}>Close window</Button>{/if}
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
