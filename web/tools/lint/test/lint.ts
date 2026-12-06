import { Linter } from "eslint";
import svelteParser from "svelte-eslint-parser";
import css from "@eslint/css";
import stube from "@stube/eslint-plugin";

/** Lints `code` as `filename` with one Stube rule enabled and returns its messages. */
export function lint(
  filename: string,
  code: string,
  rule: string,
): Linter.LintMessage[] {
  const linter = new Linter({ configType: "flat" });
  const ruleConfig = { [`stube/${rule}`]: "error" } as const;
  return linter.verify(
    code,
    [
      { files: ["**/*.svelte"], languageOptions: { parser: svelteParser } },
      { files: ["**/*.css"], plugins: { css }, language: "css/css" },
      {
        files: ["**/*.svelte", "**/*.css"],
        plugins: { stube },
        rules: ruleConfig,
      },
    ],
    filename,
  );
}
