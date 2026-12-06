import css from "@eslint/css";
import type { ESLint, Linter } from "eslint";
import { GLOW_ALLOW_LIST, glowAllowList } from "./glow-allow-list.ts";
import { noLiteralColour } from "./no-literal-colour.ts";

/** Directories whose styles must use tokens (design D19, D20). */
const STYLED = ["web/shell/**", "web/packages/ui/**"];

const plugin: ESLint.Plugin = {
  meta: { name: "@stube/eslint-plugin" },
  rules: {
    "no-literal-colour": noLiteralColour,
    "glow-allow-list": glowAllowList,
  },
};

/** Token rules for shell and `@stube/ui` styles, in Svelte components and `.css` files. */
const styles: Linter.Config[] = [
  {
    files: STYLED.map((dir) => `${dir}/*.css`),
    plugins: { css },
    language: "css/css",
  },
  {
    files: STYLED.flatMap((dir) => [`${dir}/*.svelte`, `${dir}/*.css`]),
    plugins: { stube: plugin },
    rules: {
      "stube/no-literal-colour": "error",
      "stube/glow-allow-list": "error",
    },
  },
  { files: GLOW_ALLOW_LIST, rules: { "stube/glow-allow-list": "off" } },
];

export default { ...plugin, configs: { styles } };
