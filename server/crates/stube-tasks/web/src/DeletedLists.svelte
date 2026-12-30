<script lang="ts">
  import { Button, Dialog } from "@stube/ui";
  import type { components } from "@stube/sdk/openapi";

  type List = components["schemas"]["TaskList"];
  let {
    lists,
    locale,
    disabled,
    restore,
    close,
  }: {
    lists: readonly List[];
    locale: string;
    /** Another change is not finished. */
    disabled: boolean;
    restore: (list: List) => void;
    close: () => void;
  } = $props();
  const about = ({ tasks = 0, restorable_until: day }: List) =>
    (tasks === 1 ? "1 task" : String(tasks) + " tasks") +
    (day
      ? ", until " +
        new Intl.DateTimeFormat(locale, { dateStyle: "long" }).format(
          new Date(day),
        )
      : "");
</script>

<Dialog
  bind:open={
    () => true,
    (open) => {
      if (!open) close();
    }
  }
  title="Deleted lists"
  description="You can restore a list for 30 days, with all its tasks. Only you see it."
>
  <ul>
    {#each lists as list (list.id)}
      <li>
        <span>{list.name}<small>{about(list)}</small></span>
        <Button
          size="sm"
          aria-label={"Restore " + list.name}
          {disabled}
          onclick={() => {
            restore(list);
          }}
        >
          Restore
        </Button>
      </li>
    {/each}
  </ul>
  {#snippet actions()}
    <Button onclick={close}>Close</Button>
  {/snippet}
</Dialog>

<style>
  ul {
    display: grid;
    gap: var(--space-3);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  span {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  small {
    display: block;
    color: var(--ink-muted);
    font: var(--type-meta);
  }
</style>
