/**
 * The shared body of the `alpha` and `beta` fixture windows (client-architecture group 18).
 * Every element the end-to-end tests touch has a `data-testid`.
 */
import type { ModuleContext, MountHandle, ObjectRef } from "@stube/sdk";

export interface Fixture {
  /** This module's id. */
  readonly module: "alpha" | "beta";
  /** The module whose objects the drop target accepts. */
  readonly accepts: "alpha" | "beta";
  /** Fixed UUIDs of the three items, so tests can name them. */
  readonly items: readonly string[];
  /** Adds module-specific controls below the list. */
  readonly extra?: (root: HTMLElement, ctx: ModuleContext) => void;
}

function element<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  testId: string,
  text = "",
): HTMLElementTagNameMap[K] {
  const el = document.createElement(tag);
  el.dataset["testid"] = testId;
  el.textContent = text;
  return el;
}

export function mountFixture(
  el: HTMLElement,
  ctx: ModuleContext,
  fixture: Fixture,
): MountHandle {
  const cleanups: (() => void)[] = [];
  const root = element("section", `${fixture.module}-window`);
  root.append(element("h1", "module", ctx.module.id));
  root.append(element("p", "window-id", ctx.window.id));
  const route = element("p", "route", ctx.route.path);
  root.append(route);
  cleanups.push(ctx.onRouteChange((next) => (route.textContent = next.path)));

  const refs: ObjectRef[] = fixture.items.map((uuid, i) => ({
    id: `stube:${fixture.module}:item:${uuid}`,
    type: `${fixture.module}/item`,
    title: `${fixture.module} item ${String(i + 1)}`,
  }));
  const list = element("ul", "items");
  refs.forEach((ref, i) => {
    const li = element("li", `item-${String(i + 1)}`, ref.title ?? ref.id);
    cleanups.push(
      ctx.dnd.draggable(li, () => [ref], { label: ref.title ?? ref.id }),
    );
    list.append(li);
  });
  root.append(list);

  const send = element("button", "send-to", "Send to…");
  send.type = "button";
  send.addEventListener("click", () => { ctx.dnd.offer(refs.slice(0, 1)); });
  root.append(send);

  const drop = element("div", "drop", `Drop ${fixture.accepts} items here`);
  const dropped = element("ul", "dropped");
  cleanups.push(
    ctx.dnd.dropTarget(drop, {
      label: `${fixture.module} drop target`,
      accept: [`${fixture.accepts}/*`],
      onDrop(payload, effect) {
        for (const item of payload.items)
          dropped.append(
            element("li", "dropped-item", `${effect}: ${item.title ?? item.id}`),
          );
      },
    }),
  );
  root.append(drop, dropped);

  fixture.extra?.(root, ctx);
  el.append(root);
  return {
    unmount() {
      for (const cleanup of cleanups) cleanup();
      root.remove();
    },
  };
}
