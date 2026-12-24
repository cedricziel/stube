<script lang="ts">
  /**
   * Who has access to one object, and the controls to change it. The panel itself loads on first
   * use: it is large, and everything exported from `@stube/ui` is part of the shell's initial
   * load, which has a budget (design D18).
   */
  import type { ComponentProps } from "svelte";
  import Spinner from "./Spinner.svelte";
  import type Body from "./SharePanelBody.svelte";

  const props: ComponentProps<typeof Body> = $props();
  const body = import("./SharePanelBody.svelte");
</script>

{#await body}
  <Spinner label="Loading sharing" />
{:then loaded}
  <loaded.default {...props} />
{:catch}
  <p role="alert">Sharing could not be loaded. Reload the page to try again.</p>
{/await}
