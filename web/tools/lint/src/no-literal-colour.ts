import type { Rule } from "eslint";
import { literalColours } from "./css-scan.ts";
import { styleVisitors } from "./style-rule.ts";

/** Shell and `@stube/ui` styles take colours from token custom properties only (design D19). */
export const noLiteralColour: Rule.RuleModule = {
  meta: {
    type: "problem",
    docs: {
      description:
        "Disallow literal colours; use a design token custom property.",
    },
    schema: [],
    messages: {
      literal:
        "Literal colour `{{text}}`: use a design token custom property such as var(--ink).",
    },
  },
  create(context) {
    return styleVisitors(context, literalColours, (finding, loc) => {
      context.report({
        loc: {
          start: loc,
          end: { line: loc.line, column: loc.column + finding.text.length },
        },
        messageId: "literal",
        data: { text: finding.text },
      });
    });
  },
};
