<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { provideUiTexts, type UiTexts } from "@stube/ui";
  import { untrack } from "svelte";
  import Sectioned from "../Sectioned.svelte";
  import { settingsSections } from "./sections.ts";
  import { texts } from "../texts/index.ts";

  const t = texts();

  let { ctx, uiTexts }: { ctx: ModuleContext; uiTexts?: UiTexts } = $props();
  untrack(() => {
    if (uiTexts) provideUiTexts(uiTexts);
  });
</script>

<Sectioned {ctx} label={t.settings.label} sections={settingsSections()} drill />
