import type { Rule } from "eslint";
import type { Finding } from "./css-scan.ts";

type Scan = (css: string, inline: boolean) => Finding[];

interface Node {
  readonly type: string;
  readonly range: [number, number];
  readonly name?: unknown;
  readonly children?: readonly Node[];
  readonly key?: { readonly name?: unknown };
  readonly value?: readonly Node[];
}

/**
 * Builds rule visitors that run `scan` over every stylesheet in a file (Svelte `<style>`
 * elements and `style` attributes, and whole `.css` files with `@eslint/css`) and report each
 * finding with the rule's `found` message.
 */
export function styleVisitors(
  context: Rule.RuleContext,
  scan: Scan,
): Rule.RuleListener {
  const { sourceCode } = context;
  const text = sourceCode.text;
  const run = (
    css: string,
    inline: boolean,
    toOffset: (offset: number) => number,
  ) => {
    for (const f of scan(css, inline)) {
      const at = toOffset(f.offset);
      context.report({
        loc: {
          start: sourceCode.getLocFromIndex(at),
          end: sourceCode.getLocFromIndex(at + f.text.length),
        },
        messageId: "found",
        data: { text: f.text },
      });
    }
  };
  // Source text of an attribute value with `{expressions}` blanked out, and its start offset.
  const staticText = (parts: readonly Node[]) => {
    const first = parts[0];
    const last = parts[parts.length - 1];
    if (!first || !last) return null;
    let css = text.slice(first.range[0], last.range[1]);
    for (const part of parts) {
      if (part.type === "SvelteLiteral") continue;
      const from = part.range[0] - first.range[0];
      const to = part.range[1] - first.range[0];
      css = css.slice(0, from) + " ".repeat(to - from) + css.slice(to);
    }
    return { css, base: first.range[0] };
  };

  return {
    SvelteStyleElement(node: Node) {
      const body = node.children?.[0];
      if (!body) return;
      const base = body.range[0];
      run(text.slice(base, body.range[1]), false, (o) => base + o);
    },
    SvelteAttribute(node: Node) {
      if (node.key?.name !== "style") return;
      const value = staticText(node.value ?? []);
      if (value) run(value.css, true, (o) => value.base + o);
    },
    // `style:color="..."`: scanned as the declaration `color: ...`.
    SvelteStyleDirective(node: Node) {
      const name = node.key?.name as Node | undefined;
      const value = staticText(node.value ?? []);
      if (typeof name?.name !== "string" || !value) return;
      const prop = name.name;
      run(`${prop}:${value.css}`, true, (o) =>
        o <= prop.length ? name.range[0] + o : value.base + o - prop.length - 1,
      );
    },
    StyleSheet() {
      run(text, false, (o) => o);
    },
  };
}
