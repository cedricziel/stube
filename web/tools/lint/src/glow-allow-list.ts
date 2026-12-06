import { matchesGlob, relative } from "node:path";
import type { Rule } from "eslint";
import { glowReferences } from "./css-scan.ts";
import { styleVisitors } from "./style-rule.ts";

/**
 * Files allowed to use the `glow*` roles, reserved for what is alive now (design D19, D20):
 * the mini-player, now-playing marks, unread dots and the active app's dock mark.
 */
export const GLOW_ALLOW_LIST = [
  "web/shell/src/dock/**",
  "web/shell/src/mini-player/**",
  "web/packages/ui/src/now-playing/**",
  "web/packages/ui/src/unread/**",
];

export const glowAllowList: Rule.RuleModule = {
  meta: {
    type: "problem",
    docs: {
      description:
        "Allow `--glow*` custom properties only in the files design D20 lists.",
    },
    schema: [
      {
        type: "object",
        properties: { allow: { type: "array", items: { type: "string" } } },
        additionalProperties: false,
      },
    ],
    messages: {
      glow: "`{{text}}` is reserved for live state (mini-player, now playing, unread, active dock app); this file is not on the glow allow-list.",
    },
  },
  create(context) {
    const options = context.options[0] as { allow?: string[] } | undefined;
    const allow = options?.allow ?? GLOW_ALLOW_LIST;
    const file = relative(context.cwd, context.filename).split("\\").join("/");
    if (allow.some((glob) => matchesGlob(file, glob))) return {};
    return styleVisitors(context, glowReferences, (finding, loc) => {
      context.report({
        loc: {
          start: loc,
          end: { line: loc.line, column: loc.column + finding.text.length },
        },
        messageId: "glow",
        data: { text: finding.text },
      });
    });
  },
};
