<script lang="ts">
  import { IconButton, Switch, TextField } from "@stube/ui";
  import { filesTexts } from "./texts/files.ts";

  let {
    value = $bindable(""),
    oninput,
    onclose,
    ondown,
    onenter,
    scope = null,
    scoped = false,
    onscope,
    input = $bindable(),
  }: {
    /** The text typed. */
    value?: string;
    /** Called with the text after each keystroke. */
    oninput: (text: string) => void;
    /** Back out of the search (the button, and Escape in the field). */
    onclose: () => void;
    /** Down moves to the first hit; true when there was one. */
    ondown: () => boolean;
    /** Enter opens the first hit. */
    onenter: () => void;
    /** What the search can be limited to, such as `Docs`; null when it cannot be limited. */
    scope?: string | null;
    scoped?: boolean;
    onscope: (scoped: boolean) => void;
    /** The text field, for the window to focus. */
    input?: HTMLInputElement | undefined;
  } = $props();

  const { search: t } = filesTexts();

  let host: HTMLElement | undefined = $state();

  $effect(() => {
    input = host?.querySelector("input") ?? undefined;
  });
</script>

<div class="search">
  <div class="row">
    <IconButton label={t.close} icon="chevron-left" onclick={onclose} />
    <div class="field" bind:this={host}>
      <TextField
        label={t.label}
        type="search"
        placeholder={t.placeholder}
        autocomplete="off"
        spellcheck={false}
        enterkeyhint="search"
        bind:value
        oninput={(event: Event & { currentTarget: HTMLInputElement }) => {
          oninput(event.currentTarget.value);
        }}
        onkeydown={(event: KeyboardEvent) => {
          if (event.isComposing) return;
          if (event.key === "Escape") {
            event.preventDefault();
            onclose();
          } else if (event.key === "ArrowDown") {
            if (ondown()) event.preventDefault();
          } else if (event.key === "Enter") {
            event.preventDefault();
            onenter();
          }
        }}
      />
    </div>
  </div>
  {#if scope !== null}
    <div class="scope">
      <Switch
        label={t.onlyIn(scope)}
        checked={scoped}
        onchange={(checked: boolean) => {
          onscope(checked);
        }}
      />
    </div>
  {/if}
</div>

<style>
  .search {
    display: grid;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border-block-end: 1px solid var(--line);
  }

  .row {
    display: flex;
    align-items: end;
    gap: var(--space-1);
  }

  .field {
    flex: 1;
    min-inline-size: 0;
  }

  .scope {
    padding-inline-start: calc(var(--control-md) + var(--space-1));
  }
</style>
