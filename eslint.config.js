import comments from "@eslint-community/eslint-plugin-eslint-comments/configs";
import { defineConfig } from "eslint/config";
import js from "@eslint/js";
import stube from "@stube/eslint-plugin";
import svelte from "eslint-plugin-svelte";
import globals from "globals";
import tseslint from "typescript-eslint";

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
  ...stube.configs.styles,
);
