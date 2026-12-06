import type { Rule } from "eslint";
import type { Finding } from "./css-scan.ts";

type Scan = (css: string, inline: boolean) => Finding[];

interface Node {
  readonly type: string;
  readonly range: [number, number];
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
  const run = (css: string, base: number, inline: boolean) => {
    for (const f of scan(css, inline)) {
      context.report({
        loc: {
          start: sourceCode.getLocFromIndex(base + f.offset),
          end: sourceCode.getLocFromIndex(base + f.offset + f.text.length),
        },
        messageId: "found",
        data: { text: f.text },
      });
    }
  };

  return {
    SvelteStyleElement(node: Node) {
      const body = node.children?.[0];
      if (body)
        run(text.slice(body.range[0], body.range[1]), body.range[0], false);
    },
    SvelteAttribute(node: Node) {
      const parts = node.value ?? [];
      const first = parts[0];
      const last = parts[parts.length - 1];
      if (node.key?.name !== "style" || !first || !last) return;
      let css = text.slice(first.range[0], last.range[1]);
      for (const part of parts) {
        if (part.type === "SvelteLiteral") continue;
        const from = part.range[0] - first.range[0];
        const to = part.range[1] - first.range[0];
        css = css.slice(0, from) + " ".repeat(to - from) + css.slice(to);
      }
      run(css, first.range[0], true);
    },
    StyleSheet() {
      run(text, 0, false);
    },
  };
}
