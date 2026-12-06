import comments from "@eslint-community/eslint-plugin-eslint-comments/configs";
import css from "@eslint/css";
import { defineConfig } from "eslint/config";
import js from "@eslint/js";
import stube from "@stube/eslint-plugin";
import svelte from "eslint-plugin-svelte";
import globals from "globals";
import tseslint from "typescript-eslint";

/** Styles that must take colours from tokens and keep `--glow*` to its allow-list (design D19, D20). */
const STYLED = ["web/shell/**", "web/packages/ui/**"];

export default defineConfig(
  { linterOptions: { reportUnusedDisableDirectives: "error" } },
  {
    ignores: [
      "**/node_modules/",
      "**/dist/",
      "target/",
      "clients/",
      "openspec/",
      "docs/",
    ],
  },
  {
    files: ["**/*.{js,ts,svelte}"],
    extends: [
      js.configs.recommended,
      ...tseslint.configs.strictTypeChecked,
      ...tseslint.configs.stylisticTypeChecked,
      comments.recommended,
    ],
    languageOptions: {
      globals: { ...globals.browser, ...globals.node },
      parserOptions: {
        projectService: true,
        tsconfigRootDir: import.meta.dirname,
        extraFileExtensions: [".svelte"],
      },
    },
    rules: {
      "@eslint-community/eslint-comments/require-description": "error",
    },
  },
  ...svelte.configs["flat/recommended"].map((config) => ({
    files: ["**/*.{js,ts,svelte}"],
    ...config,
  })),
  {
    files: ["**/*.svelte"],
    languageOptions: { parserOptions: { parser: tseslint.parser } },
  },
  {
    files: STYLED.map((dir) => `${dir}/*.css`),
    plugins: { css },
    language: "css/css",
  },
  {
    files: STYLED.flatMap((dir) => [`${dir}/*.svelte`, `${dir}/*.css`]),
    plugins: { stube },
    rules: {
      "stube/no-literal-colour": "error",
      "stube/glow-allow-list": "error",
    },
  },
);
