import { Linter } from "eslint";
import svelteParser from "svelte-eslint-parser";
import stube from "@stube/eslint-plugin";

/** Lints `code` as `filename` with the plugin's `styles` config, keeping only messages of `rule`. */
export function lint(
  filename: string,
  code: string,
  rule: string,
): Linter.LintMessage[] {
  const linter = new Linter({ configType: "flat" });
  return linter
    .verify(
      code,
      [
        { files: ["**/*.svelte"], languageOptions: { parser: svelteParser } },
        ...stube.configs.styles,
      ],
      filename,
    )
    .filter((m) => m.ruleId === `stube/${rule}`);
}
