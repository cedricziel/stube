<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import Sectioned from "../Sectioned.svelte";
  import { SECTIONS } from "./sections.ts";

  let { ctx }: { ctx: ModuleContext } = $props();
</script>

<Sectioned {ctx} label="Settings" sections={SECTIONS} drill />
