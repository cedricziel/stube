<script lang="ts">
  import type { ApiAccess } from "@stube/sdk";
  import type { Face } from "./faces.ts";
  import { pictureOf } from "./people.ts";
  import PersonRow from "./PersonRow.svelte";
  import { peopleTexts } from "./texts/people-en.ts";

  /** Who is in the photo, for the details beside it. */
  let {
    api,
    faces,
    onmark,
    onpick,
  }: {
    api: ApiAccess;
    faces: readonly Face[];
    /** A line is pointed at or has the focus, so that its face can be shown; `null` for none. */
    onmark: (face: string | null) => void;
    onpick: (face: Face) => void;
  } = $props();

  const all = peopleTexts();
  const texts = all.faces;
  const headingId = $props.id();
  const without = $derived(faces.filter(({ person }) => !person?.name).length);
</script>

<section aria-labelledby={headingId}>
  <h3 id={headingId}>{texts.heading}</h3>
  <ul>
    {#each faces as face, at (face.id)}
      <li>
        <PersonRow
          picture={pictureOf(api, face.id)}
          name={face.person?.name ?? all.unnamed}
          aria-label={face.person?.name ? undefined : texts.place(at + 1)}
          onclick={() => {
            onpick(face);
          }}
          onpointerenter={() => {
            onmark(face.id);
          }}
          onpointerleave={() => {
            onmark(null);
          }}
          onfocus={() => {
            onmark(face.id);
          }}
          onblur={() => {
            onmark(null);
          }}
        />
      </li>
    {/each}
  </ul>
  {#if without > 0}<p>{texts.without(without)}</p>{/if}
</section>

<style>
  section {
    margin-block-end: var(--space-4);
  }
  h3,
  p {
    margin: 0;
    color: var(--ink-muted);
  }
  h3 {
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }
  p {
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
  ul {
    margin: var(--space-1) calc(-1 * var(--space-2));
    padding: 0;
    list-style: none;
  }
</style>
