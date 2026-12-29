<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import Sectioned from "../Sectioned.svelte";
  import { settingsSections } from "./sections.ts";
  import { texts } from "../texts/index.ts";

  const t = texts();

  let { ctx }: { ctx: ModuleContext } = $props();
</script>

<Sectioned {ctx} label={t.settings.label} sections={settingsSections()} drill />
