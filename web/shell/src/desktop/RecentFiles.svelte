<script lang="ts">
  import { texts } from "../texts/index.ts";
  import { age } from "./age.ts";
  import HomeList from "./HomeList.svelte";
  import type { RecentFile } from "./recent-files.ts";

  const t = texts();

  let {
    files,
    now,
    locale,
    onopen,
  }: {
    files: readonly RecentFile[];
    now: Date;
    locale: string;
    onopen: (id: string) => void;
  } = $props();
  const rows = $derived(
    files.map(({ id, icon, name, changedAt, folder }) => ({
      id,
      icon,
      name,
      about: [t.home.changed(age(changedAt, now, locale)), folder]
        .filter(Boolean)
        .join(" · "),
    })),
  );
</script>

<HomeList part="recent" title={t.home.recent} {rows} {onopen} />
