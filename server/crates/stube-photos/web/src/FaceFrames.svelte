<script lang="ts">
  import type { Face } from "./faces.ts";
  import { peopleTexts } from "./texts/people-en.ts";

  /**
   * A frame around each face of the photo beside it, which lies `object-fit: contain` in the same
   * positioned element or fills it. A frame shows under the mouse, or all of them with `shown`.
   */
  let {
    faces,
    width,
    height,
    shown,
    marked,
    onpick,
  }: {
    faces: readonly Face[];
    /** The size of the upright photo; only its shape counts. */
    width: number;
    height: number;
    /** Shows every frame, and lets the keyboard reach them. */
    shown: boolean;
    /** The face whose line in the list is pointed at or has the focus. */
    marked: string | null;
    onpick: (face: Face) => void;
  } = $props();

  const texts = peopleTexts();
  const part = (value: number): string => `${String(value * 100)}%`;
</script>

<div class="over">
  <div
    class={["area", { shown }]}
    style:--shape={width / height}
    style:aspect-ratio={width / height}
  >
    {#each faces as face, at (face.id)}
      {const { x, y, width: wide, height: high } = $derived(face.box)}
      {const middle = $derived(x + wide / 2)}
      <button
        type="button"
        class={["face", { marked: marked === face.id }]}
        data-face={face.id}
        tabindex={shown ? 0 : -1}
        aria-label={face.person?.name ?? texts.faces.place(at + 1)}
        style:inset-inline-start={part(x)}
        style:inset-block-start={part(y)}
        style:inline-size={part(wide)}
        style:block-size={part(high)}
        onclick={(event) => {
          // On a laptop with a touchscreen a finger reaches frames that only the mouse shows.
          const touched =
            event instanceof PointerEvent && event.pointerType === "touch";
          if (shown || !touched) onpick(face);
        }}
      >
        <span
          class={[
            "name",
            {
              above: y + high > 0.85,
              start: middle < 0.15,
              end: middle > 0.85,
            },
          ]}
        >
          {face.person?.name ?? (shown ? "?" : texts.unnamed)}
        </span>
      </button>
    {/each}
  </div>
</div>

<style>
  .over {
    position: absolute;
    inset: 0;
    container-type: size;
    pointer-events: none;
  }
  /* As large as the photo is drawn, so the frames follow every change of size by themselves. */
  .area {
    position: absolute;
    inset: 0;
    margin: auto;
    direction: ltr;
    inline-size: min(100cqw, 100cqh * var(--shape));
  }
  .face {
    position: absolute;
    min-inline-size: 0;
    padding: 0;
    border: 0;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--ink);
    opacity: 0;
    cursor: pointer;
  }
  .shown .face {
    pointer-events: auto;
  }
  /* A finger points at nothing before it taps: there, the button in the toolbar shows the frames. */
  @media (hover: hover) {
    .face {
      pointer-events: auto;
    }
    .face:hover {
      z-index: 1;
      opacity: 1;
    }
  }
  .shown .face,
  .marked,
  .face:focus-visible {
    opacity: 1;
  }
  .marked,
  .face:focus-visible {
    z-index: 1;
  }
  /* Light inside dark, to be seen on any photo. */
  .face::before {
    position: absolute;
    inset: 0;
    border: 2px solid var(--surface-raised);
    border-radius: inherit;
    outline: 1px solid var(--ink);
    content: "";
  }
  .face:focus-visible {
    outline: none;
  }
  .face:focus-visible::before {
    box-shadow: var(--focus-ring);
  }
  .name {
    position: absolute;
    inset-block-start: calc(100% + var(--space-1));
    inset-inline-start: 50%;
    max-inline-size: calc(var(--space-16) * 2.5);
    overflow: hidden;
    padding: var(--space-1) var(--space-2);
    border-radius: var(--radius-sm);
    background: var(--surface-raised);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
    text-overflow: ellipsis;
    white-space: nowrap;
    translate: -50% 0;
  }
  .above {
    inset-block: auto calc(100% + var(--space-1));
  }
  .start {
    inset-inline-start: 0;
    translate: none;
  }
  .end {
    inset-inline: auto 0;
    translate: none;
  }
</style>
