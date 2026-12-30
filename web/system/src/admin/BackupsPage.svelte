<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { adminTexts } from "../texts/admin/index.ts";
  import Backups from "./Backups.svelte";

  const t = adminTexts();

  let { ctx }: { ctx: ModuleContext } = $props();
</script>

<h2 class="type-title">{t.admin.sections.backups}</h2>
<p class="intro">{t.admin.intros.backups}</p>
<Backups {ctx} heading={false} />
