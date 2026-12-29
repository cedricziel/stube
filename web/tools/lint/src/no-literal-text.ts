import type { Rule } from "eslint";
import type { AST } from "svelte-eslint-parser";

type Of<T extends Rule.Node["type"]> = Extract<Rule.Node, { type: T }>;

/** What may stand where a value is expected. */
type Shown = Of<"BinaryExpression">["left"] | Of<"Property">["value"];

/** Attributes and properties whose value a person reads or hears. */
const READ = new Set([
  "alt",
  "aria-description",
  "aria-label",
  "aria-placeholder",
  "description",
  "error",
  "label",
  "legend",
  "placeholder",
  "title",
]);

/** The words in `text`, or null when it has only signs, numbers or single letters. */
const words = (text: string): string | null =>
  /\p{L}{2}/u.test(text) ? text.replaceAll(/\s+/g, " ").trim() : null;

/**
 * Texts a person reads come from the package's catalogue, so that they exist in every
 * language (interface-language design D3).
 */
export const noLiteralText: Rule.RuleModule = {
  meta: {
    type: "problem",
    docs: { description: "Disallow texts outside the catalogue." },
    schema: [],
    messages: {
      found: "Text `{{text}}`: take it from the catalogue in `texts/`.",
    },
  },
  create(context) {
    const report = (node: object, value: string): void => {
      const text = words(value);
      if (text !== null)
        context.report({
          node: node as Rule.Node,
          messageId: "found",
          data: { text },
        });
    };

    /** Reports the literals an expression can come out as. */
    const shown = (node: Shown): void => {
      switch (node.type) {
        case "Literal":
          if (typeof node.value === "string") report(node, node.value);
          break;
        case "TemplateLiteral":
          for (const part of node.quasis)
            report(part, part.value.cooked ?? part.value.raw);
          break;
        case "AssignmentPattern":
          shown(node.right);
          break;
        case "ConditionalExpression":
          shown(node.consequent);
          shown(node.alternate);
          break;
        case "LogicalExpression":
          if (node.operator !== "&&") shown(node.left);
          shown(node.right);
          break;
        case "BinaryExpression":
          if (node.operator === "+") {
            shown(node.left);
            shown(node.right);
          }
          break;
      }
    };

    return {
      SvelteText(node: AST.SvelteText) {
        const { parent } = node;
        // The names on a keyboard's keys, and the code of the component.
        if (
          parent.type === "SvelteElement" &&
          parent.name.type === "SvelteName" &&
          parent.name.name === "kbd"
        )
          return;
        if (parent.type === "SvelteStyleElement") return;
        report(node, node.value);
      },
      SvelteMustacheTag(node: AST.SvelteMustacheTag) {
        const { parent } = node;
        if (parent.type === "SvelteAttribute" && !READ.has(parent.key.name))
          return;
        if (parent.type === "SvelteStyleDirective") return;
        shown(node.expression);
      },
      SvelteLiteral(node: AST.SvelteLiteral) {
        if (
          node.parent.type === "SvelteAttribute" &&
          READ.has(node.parent.key.name)
        )
          report(node, node.value);
      },
      Property(node: Of<"Property">) {
        const { key } = node;
        const name = key.type === "Identifier" ? key.name : null;
        if (!node.computed && name !== null && READ.has(name))
          shown(node.value);
      },
      CallExpression(node: Of<"CallExpression">) {
        const { callee, arguments: args } = node;
        const [first] = args;
        if (
          first &&
          first.type !== "SpreadElement" &&
          callee.type === "MemberExpression" &&
          callee.property.type === "Identifier" &&
          callee.property.name === "show"
        )
          shown(first);
      },
    } as unknown as Rule.RuleListener;
  },
};
