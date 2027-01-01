<script lang="ts">
  import { SvelteSet } from "svelte/reactivity";
  import { Checkbox, Icon } from "@stube/ui";
  import { type PathLink, lastOf } from "./address.ts";
  import type { NoteLink } from "./note-marks.ts";
  import { itemWords } from "./note-parts.ts";
  import type { Ticks } from "./note-tick.ts";
  import type { NotePart } from "./note-tree.ts";
  import { noteTexts } from "./texts/note.ts";

  /**
   * A note, one fixed element for each part. Nothing from the note becomes an attribute besides
   * the address of a link, which `note-tree.ts` checked, and the words and width of a picture. No
   * picture is loaded from an address in the note.
   */
  let {
    tree,
    onfollow,
    opens,
    known,
    ontag,
    picture,
    ticks,
    titled = false,
    named = false,
  }: {
    tree: readonly NotePart[];
    /** Opens what a link inside the notebook names; without it, such a link is only its words. */
    onfollow?: ((link: NoteLink | PathLink) => void) | undefined;
    /** Whether a link inside the notebook opens anything; one that does not is only its words. */
    opens?: ((link: NoteLink | PathLink) => boolean) | undefined;
    /** Whether a link leads to a note the reader may open. */
    known?: ((link: NoteLink) => boolean) | undefined;
    /** Lists the notes with a tag; without it, a tag is only its words. */
    ontag?: ((tag: string) => void) | undefined;
    /** Where a picture is that the reader may see: by its name, or by its address from the note. */
    picture?:
      | ((
          what: { readonly name: string } | { readonly path: string },
        ) => string | undefined)
      | undefined;
    /** Set for a person who may tick the checkboxes; without it they only show what is done. */
    ticks?: Pick<Ticks, "of" | "set"> | undefined;
    /** The first heading or paragraph is the title of the page. */
    titled?: boolean;
    /** Says the name of the file where a picture is not drawn, so that nobody misses it. */
    named?: boolean;
  } = $props();

  const t = noteTexts().view;
  const title = $derived(
    titled ? tree.find(({ is }) => /^(?:h\d|p)$/.test(is)) : undefined,
  );

  const broken = new SvelteSet<string>();

  const words = ({ text, name, heading }: NoteLink): string =>
    text ?? [name, heading].filter(Boolean).join(" › ");

  /** How much of a long run of parts is drawn: the page stays usable while the rest follows. */
  const STEP = 200;
  let drawn = $state(STEP);
  const longest = $derived(longestOf(tree));
  $effect(() => {
    if (drawn >= longest) return;
    const next = setTimeout(() => (drawn += STEP));
    return () => {
      clearTimeout(next);
    };
  });
  // A short run does not depend on `drawn`, so a step touches the long ones only.
  const soFar = <T,>(run: readonly T[]): readonly T[] =>
    run.length > STEP ? run.slice(0, drawn) : run;

  function longestOf(parts: readonly NotePart[]): number {
    let most = parts.length;
    for (const part of parts) {
      if ("parts" in part) most = Math.max(most, longestOf(part.parts));
      else if (part.is === "table") most = Math.max(most, part.rows.length);
    }
    return most;
  }
</script>

<!-- A hidden, a missing and a broken picture all are only their words. -->
{#snippet image(
  src: string | undefined,
  words: string,
  file: string,
  width?: string,
)}
  {#if src !== undefined && !broken.has(src)}
    <img
      {src}
      alt={words}
      loading="lazy"
      {width}
      onerror={() => {
        broken.add(src);
      }}
    />
  {:else if named}<span class="named">
      <Icon name="photos" size="sm" />
      {lastOf(file)}
    </span>{:else}{words}{/if}
{/snippet}

{#snippet show(parts: readonly NotePart[])}
  {#each soFar(parts) as part, at (at)}
    {#if part.is === "text"}{part.text}{:else if part.is === "code"}<code>
        {part.text}
      </code>{:else if part.is === "pre"}
      <pre>{part.text}</pre>
    {:else if part.is === "hr"}
      <hr />
    {:else if part.is === "br"}<br />{:else if part.is === "a"}<a
        href={part.href}
        target="_blank"
        rel="noopener noreferrer"
      >
        {@render show(part.parts)}{#if part.target}<span class="target">
            {` (${part.target})`}
          </span>{/if}
      </a>{:else if part.is === "picture"}{@render image(
        picture?.({ path: part.path }),
        part.words,
        part.path,
      )}{:else if part.is === "note" && part.link.embed}{const width = $derived(
        /^\d{1,4}$/.exec(part.link.text ?? "")?.[0],
      )}{@render image(
        picture?.({ name: part.link.name }),
        width ? part.link.name : words(part.link),
        part.link.name,
        width,
      )}{:else if part.is === "note"}{#if onfollow && (!opens || opens(part.link))}{const missing =
          $derived(known !== undefined && !known(part.link))}<button
          type="button"
          role="link"
          class={["note", { missing }]}
          title={missing ? t.missing : undefined}
          onclick={() => {
            onfollow(part.link);
          }}
        >
          {words(part.link)}
        </button>{:else}{words(
          part.link,
        )}{/if}{:else if part.is === "path"}{#if onfollow && (!opens || opens(part.to))}<button
          type="button"
          role="link"
          class="note"
          onclick={() => {
            onfollow(part.to);
          }}
        >
          {@render show(part.parts)}
        </button>{:else}{@render show(
          part.parts,
        )}{/if}{:else if part.is === "tag"}{#if ontag}<button
          type="button"
          class="tag"
          onclick={() => {
            ontag(part.tag);
          }}
        >
          #{part.tag}
        </button>{:else}#{part.tag}{/if}{:else if part.is === "ol"}
      <ol start={part.start}>{@render show(part.parts)}</ol>
    {:else if part.is === "li"}
      <li class={{ task: part.done !== null }}>
        {const box = $derived(
          part.done !== null && part.at !== undefined
            ? { at: part.at, done: part.done }
            : undefined,
        )}
        {#if box && ticks}
          <span class="tick">
            <Checkbox
              hideLabel
              label={itemWords(part.parts)}
              checked={ticks.of(box.at, box.done)}
              onchange={(now: boolean) => {
                ticks.set(box.at, now);
              }}
            />
          </span>
          <div class="ticked">{@render show(part.parts)}</div>
        {:else if part.done !== null}
          <span
            class={["box", { done: part.done }]}
            role="img"
            aria-label={part.done ? t.done : t.notDone}
          >
            {#if part.done}<Icon name="check" size="sm" />{/if}
          </span>
          <div>{@render show(part.parts)}</div>
        {:else}{@render show(part.parts)}{/if}
      </li>
    {:else if part.is === "table"}
      <!-- Text a person wrote, not records to sort: the shared Table has nothing to add. -->
      <table>
        <tbody>
          {#each soFar(part.rows) as row, line (line)}
            <tr>
              {#each row as cell, column (column)}
                {#if line === 0 && !part.plain}
                  <th scope="col" class={cell.align}>
                    {@render show(cell.parts)}
                  </th>
                {:else}
                  <td class={cell.align}>{@render show(cell.parts)}</td>
                {/if}
              {/each}
            </tr>
          {/each}
        </tbody>
      </table>
    {:else}<svelte:element this={part === title ? "h1" : part.is}>
        {@render show(part.parts)}
      </svelte:element>{/if}
  {/each}
{/snippet}

<article>{@render show(tree)}</article>

<style>
  article {
    place-self: start center;
    box-sizing: border-box;
    inline-size: min(100%, 45rem);
    padding: var(--space-4);
    /* Whatever a note holds is drawn inside its own box. */
    contain: content;
    font: var(--type-body-touch);
    overflow-wrap: anywhere;
  }
  article :global(:is(p, h2, h3, h4, h5, h6, li, td, th)) {
    /* A line typed on its own stays one. */
    white-space: pre-line;
  }
  article :global(:is(p, ul, ol, blockquote, h2, h3, h4, h5, h6)),
  pre,
  table {
    margin-block: 0 var(--space-3);
  }
  article :global(:is(h1, h2, h3, h4, h5, h6)) {
    hyphens: auto;
  }
  article :global(h1) {
    margin-block: 0 var(--space-3);
    font: var(--type-display);
    letter-spacing: var(--type-display-tracking);
  }
  article :global(h2) {
    font: var(--type-title);
  }
  article :global(:is(h3, h4, h5, h6)) {
    font: var(--type-heading);
  }
  article :global(:is(h2, h3, h4, h5, h6):not(:first-child)) {
    margin-block-start: var(--space-5);
  }
  article :global(:is(ul, ol)) {
    padding-inline-start: var(--space-6);
  }
  article :global(li :is(p, ul, ol):last-child) {
    margin-block-end: var(--space-1);
  }
  article :global(li p:has(+ :is(ul, ol))) {
    margin-block-end: 0;
  }
  article :global(blockquote) {
    margin-inline: 0;
    padding-inline-start: var(--space-3);
    border-inline-start: 2px solid var(--line-strong);
    color: var(--ink-muted);
  }
  .task {
    display: flex;
    gap: var(--space-2);
    margin-inline-start: calc(-1 * var(--space-6));
  }
  .box {
    display: inline-grid;
    place-items: center;
    flex: none;
    box-sizing: border-box;
    inline-size: var(--icon-md);
    block-size: var(--icon-md);
    margin-block-start: calc((1lh - var(--icon-md)) / 2);
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-xs);
  }
  .done {
    color: var(--accent);
  }
  .tick {
    display: flex;
    flex: none;
    margin-block-start: calc((1lh - var(--space-5)) / 2);
  }
  @media (pointer: coarse) {
    /* Each box keeps the height of a finger to itself. */
    .ticked > :global(p:first-child) {
      min-block-size: var(--touch-target);
      margin-block-end: 0;
    }
  }
  a {
    color: var(--accent);
    unicode-bidi: isolate;
  }
  .note,
  .tag {
    display: inline;
    padding: 0;
    border: 0;
    background: none;
    color: var(--accent);
    font: inherit;
    letter-spacing: inherit;
    text-align: start;
    text-decoration: underline;
    white-space: inherit;
    overflow-wrap: inherit;
    cursor: pointer;
  }
  .tag {
    text-decoration: none;
  }
  img {
    max-inline-size: 100%;
    border-radius: var(--radius-sm);
    vertical-align: bottom;
  }
  .missing {
    color: var(--ink-muted);
    text-decoration-style: dashed;
  }
  .note:focus-visible,
  .tag:focus-visible,
  a:focus-visible {
    border-radius: var(--radius-xs);
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .named {
    color: var(--ink-muted);
  }
  .target {
    color: var(--ink-muted);
    unicode-bidi: isolate;
  }
  code,
  pre {
    font: var(--type-code);
  }
  pre {
    white-space: pre-wrap;
    padding-inline-start: var(--space-3);
    border-inline-start: 2px solid var(--line);
  }
  table {
    border-collapse: collapse;
  }
  th,
  td {
    padding: var(--space-1) var(--space-3) var(--space-1) 0;
    border-block-end: 1px solid var(--line);
    text-align: start;
    vertical-align: top;
  }
  .right {
    text-align: end;
  }
  .center {
    text-align: center;
  }
  hr {
    border: 0;
    border-block-start: 1px solid var(--line);
    margin-block: var(--space-4);
  }
</style>
