import type { ESLint } from "eslint";
import { glowAllowList } from "./glow-allow-list.ts";
import { noLiteralColour } from "./no-literal-colour.ts";

const plugin: ESLint.Plugin = {
  meta: { name: "@stube/eslint-plugin" },
  rules: {
    "no-literal-colour": noLiteralColour,
    "glow-allow-list": glowAllowList,
  },
};

export default plugin;
