import comments from "@eslint-community/eslint-plugin-eslint-comments/configs";
import { defineConfig } from "eslint/config";
import js from "@eslint/js";
import stube from "@stube/eslint-plugin";
import svelte from "eslint-plugin-svelte";
import globals from "globals";
import tseslint from "typescript-eslint";

/** Web sources the TypeScript project (tsconfig.json) covers; other trees are not linted. */
const SOURCES = [
  "*.config.{js,ts}",
  "web/**/*.{js,ts,svelte}",
  "server/crates/*/web/**/*.{js,ts,svelte}",
];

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
      // Written by `make api-client`.
      "web/packages/sdk/src/generated/",
    ],
  },
  {
    files: SOURCES,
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
      "@typescript-eslint/no-unused-vars": [
        "error",
        { ignoreRestSiblings: true },
      ],
    },
  },
  ...svelte.configs["flat/recommended"].map((config) => ({
    files: SOURCES,
    ...config,
  })),
  {
    files: ["**/*.svelte", "**/*.svelte.ts"],
    languageOptions: { parserOptions: { parser: tseslint.parser } },
  },
  {
    // Syntax that Svelte 5.63 deprecates.
    files: ["**/*.svelte"],
    rules: {
      "svelte/no-at-const-tags": "error",
      "no-restricted-syntax": [
        "error",
        {
          selector: 'SvelteDirective[kind="Class"]',
          message:
            '`class:` is deprecated: use `class={["a", { b: condition }]}`.',
        },
        {
          selector: 'SvelteDirective[kind="Action"]',
          message:
            "`use:` is deprecated: use an attachment, `{@attach fn(options)}`.",
        },
      ],
    },
  },
  ...stube.configs.styles,
);
