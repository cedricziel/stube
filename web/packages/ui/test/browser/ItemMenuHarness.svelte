<script lang="ts">
  import { itemMenu, Menu, type Point } from "../../src/index.ts";

  let { refuse = false }: { refuse?: boolean } = $props();
  let menu: { name: string; at: Point } | null = $state.raw(null);
  let done = $state("");
  const id = $props.id();

  const act = (name: string) => () => {
    done = name;
  };
</script>

<ul
  {@attach itemMenu({
    items: "[data-item]",
    ask: (item, at) => {
      if (refuse) return false;
      menu = { name: item.getAttribute("data-item") ?? "", at };
      return true;
    },
  })}
>
  {#each ["Anna", "Ben"] as name (name)}
    <li data-item={name}>
      <button type="button" onclick={act(`opened ${name}`)}>{name}</button>
      <span>Text of {name}</span>
      <a href="#{name}">Link of {name}</a>
      <input aria-label="Note for {name}" />
      <input type="checkbox" aria-label="Pick {name}" />
    </li>
  {/each}
</ul>
<div
  role="listbox"
  tabindex="0"
  aria-label="Photos"
  aria-activedescendant="{id}-two"
  {@attach itemMenu({
    items: "[role=option]",
    ask: (item, at) => {
      menu = { name: item.textContent.trim(), at };
      return true;
    },
  })}
>
  <div id="{id}-one" role="option" aria-selected="false">One</div>
  <div id="{id}-two" role="option" aria-selected="false">Two</div>
</div>
<output>{done}</output>
<Menu
  id="{id}-menu"
  label="Actions for {menu?.name ?? ''}"
  at={menu?.at ?? null}
  items={[
    { id: "open", label: "Open", onselect: act("open") },
    { id: "edit", label: "Edit", onselect: act("edit") },
    { id: "delete", label: "Delete", danger: true, onselect: act("delete") },
  ]}
  ontoggle={(open) => {
    if (!open) menu = null;
  }}
/>
