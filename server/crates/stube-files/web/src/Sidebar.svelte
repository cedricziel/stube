<script lang="ts">
  import { SectionNav } from "@stube/ui";
  import type { Place } from "./places.ts";
  import { filesTexts } from "./texts/files.ts";

  let {
    places,
    current,
    onopen,
    attach,
  }: {
    places: readonly Place[];
    /** The key of the place the window shows, if known. */
    current: string | null;
    onopen: (place: Place) => void;
    /** Runs for each entry's button, e.g. to make it a drop target; a returned function cleans up. */
    attach?:
      ((el: HTMLElement, place: Place) => (() => void) | undefined) | undefined;
  } = $props();

  const t = filesTexts();
</script>

<SectionNav
  label={t.places.title}
  sections={places.map(({ key, label, icon }) => ({ id: key, label, icon }))}
  {current}
  onselect={(key: string) => {
    const place = places.find((each) => each.key === key);
    if (place) onopen(place);
  }}
  attach={(el: HTMLElement, key: string) => {
    const place = places.find((each) => each.key === key);
    return place && attach?.(el, place);
  }}
/>
