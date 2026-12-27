<script lang="ts" generics="Part extends object | string">
  import { untrack, type Snippet } from "svelte";
  import { Button, Spinner } from "@stube/ui";

  /**
   * A part fetched when it is first wanted. The fetch fails after a server update or without a
   * network, so it is said, and wanting the part again fetches again.
   */
  let {
    load,
    loaded,
    wanted = true,
    reload = true,
    onfailed,
    onback,
    onreload = () => {
      location.reload();
    },
    children,
  }: {
    load: () => Promise<Part>;
    /** The part from an earlier time: drawn at once, without the spinner. */
    loaded?: Part | undefined;
    wanted?: boolean;
    /** False while something would be lost by reloading. */
    reload?: boolean;
    onfailed?: () => void;
    onback?: () => void;
    onreload?: () => void;
    children: Snippet<[Part]>;
  } = $props();

  let come: { part: Part } | undefined = $state.raw(
    untrack(() => (loaded ? { part: loaded } : undefined)),
  );
  let status: "idle" | "loading" | "failed" = $state("idle");

  $effect(() => {
    if (!wanted) return;
    untrack(() => {
      if (!come && status !== "loading") void fetchPart();
    });
  });

  async function fetchPart(): Promise<void> {
    status = "loading";
    try {
      come = { part: await load() };
      status = "idle";
    } catch {
      status = "failed";
      onfailed?.();
    }
  }
</script>

{#if come}
  {@render children(come.part)}
{:else if status === "loading"}
  <div class="state"><Spinner label="Loading" /></div>
{:else if status === "failed"}
  <div class="state" role="alert">
    {#if reload}
      <p>This part could not be loaded. Reload the page and try again.</p>
      <Button onclick={onreload}>Reload</Button>
    {:else}
      <p>
        This part could not be loaded, and your files are not uploaded yet.
        Reload the page, then add them again.
      </p>
    {/if}
    {#if onback}<Button variant="quiet" onclick={onback}>
        Back to Albums
      </Button>{/if}
  </div>
{/if}

<style>
  .state {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-3);
  }

  p {
    margin: 0;
  }
</style>
