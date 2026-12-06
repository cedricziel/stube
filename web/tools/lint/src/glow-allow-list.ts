import type { Rule } from "eslint";
import { glowReferences } from "./css-scan.ts";
import { styleVisitors } from "./style-rule.ts";

/**
 * Directories allowed to use the `glow*` roles, reserved for what is alive now (design D19,
 * D20): the mini-player, now-playing marks, unread dots and the active app's dock mark. The
 * plugin's `styles` config turns the rule off there.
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
    schema: [],
    messages: {
      found:
        "`{{text}}` is reserved for live state (mini-player, now playing, unread, active dock app); this file is not on the glow allow-list.",
    },
  },
  create: (context) => styleVisitors(context, glowReferences),
};
