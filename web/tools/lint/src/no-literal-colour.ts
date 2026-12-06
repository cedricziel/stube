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
      found:
        "Literal colour `{{text}}`: use a design token custom property such as var(--ink).",
    },
  },
  create: (context) => styleVisitors(context, literalColours),
};
