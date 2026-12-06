import css from "@eslint/css";
import type { ESLint, Linter } from "eslint";
import { GLOW_ALLOW_LIST, glowAllowList } from "./glow-allow-list.ts";
import { noLiteralColour } from "./no-literal-colour.ts";

/** Every web UI tree: the shell, packages and module UIs. */
const WEB = ["web/**", "server/crates/*/web/**"];
/** Directories whose styles must use tokens (design D19, D20). */
const STYLED = ["web/shell/**", "web/packages/ui/**"];
const styleFiles = (dirs: string[]) =>
  dirs.flatMap((dir) => [`${dir}/*.svelte`, `${dir}/*.css`]);

const plugin: ESLint.Plugin = {
  meta: { name: "@stube/eslint-plugin" },
  rules: {
    "no-literal-colour": noLiteralColour,
    "glow-allow-list": glowAllowList,
  },
};

/**
 * Token rules: no literal colours in shell and `@stube/ui` styles, and `--glow*` only in the
 * allow-listed directories of any web UI, in Svelte components and `.css` files.
 */
const styles: Linter.Config[] = [
  {
    files: WEB.map((dir) => `${dir}/*.css`),
    plugins: { css },
    language: "css/css",
  },
  {
    files: styleFiles(WEB),
    plugins: { stube: plugin },
    rules: { "stube/glow-allow-list": "error" },
  },
  {
    files: styleFiles(STYLED),
    rules: { "stube/no-literal-colour": "error" },
  },
  { files: GLOW_ALLOW_LIST, rules: { "stube/glow-allow-list": "off" } },
];

export default { ...plugin, configs: { styles } };
