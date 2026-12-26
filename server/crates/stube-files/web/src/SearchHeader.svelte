<script lang="ts">
  import { IconButton, Switch, TextField } from "@stube/ui";

  let {
    value = $bindable(""),
    oninput,
    onclose,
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
    /** What the search can be limited to, such as `Docs`; null when it cannot be limited. */
    scope?: string | null;
    scoped?: boolean;
    onscope: (scoped: boolean) => void;
    /** The text field, for the window to focus. */
    input?: HTMLInputElement | undefined;
  } = $props();

  let host: HTMLElement | undefined = $state();

  $effect(() => {
    input = host?.querySelector("input") ?? undefined;
  });
</script>

<div class="search">
  <div class="row">
    <IconButton label="Close search" icon="chevron-left" onclick={onclose} />
    <div class="field" bind:this={host}>
      <TextField
        label="Search files"
        type="search"
        placeholder="Part of a name, or words in a file"
        autocomplete="off"
        spellcheck={false}
        enterkeyhint="search"
        bind:value
        oninput={(event: Event & { currentTarget: HTMLInputElement }) => {
          oninput(event.currentTarget.value);
        }}
        onkeydown={(event: KeyboardEvent) => {
          if (event.key !== "Escape" || event.isComposing) return;
          event.preventDefault();
          onclose();
        }}
      />
    </div>
  </div>
  {#if scope !== null}
    <div class="scope">
      <Switch
        label={`Only in ${scope}`}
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
