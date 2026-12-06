/** `make tokens`: writes every generated token output from `design/tokens/` (design D19). */
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname } from "node:path";
import { renderTokensCss, renderTypographyCss } from "./css.ts";
import { loadSources, ROOT, TOKENS_DIR, type Sources } from "./model.ts";
import { renderDart } from "./dart.ts";
import { loadFontLock, renderFontsCss, type FontLock } from "./fonts.ts";
import {
  buildIcons,
  loadIconMap,
  renderIconsDart,
  renderIconsRust,
  renderIconsTs,
  renderSprite,
} from "./icons.ts";
import { renderTokensTs } from "./ts.ts";

/** Generated files by path relative to the repository root. */
export function outputs(
  sources: Sources,
  fonts: FontLock = loadFontLock(),
  icons: Map<string, string> = buildIcons(loadIconMap()).icons,
): Map<string, string> {
  return new Map([
    ["web/packages/tokens/dist/fonts.css", renderFontsCss(fonts)],
    ["web/packages/tokens/dist/tokens.css", renderTokensCss(sources)],
    ["web/packages/tokens/dist/typography.css", renderTypographyCss(sources)],
    ["web/packages/tokens/dist/tokens.ts", renderTokensTs(sources)],
    [
      "clients/packages/stube_tokens/lib/src/tokens.g.dart",
      renderDart(sources),
    ],
    ["web/packages/tokens/dist/icons.svg", renderSprite(icons)],
    ["web/packages/tokens/dist/icons.ts", renderIconsTs(icons)],
    ["server/crates/stube-sdk/src/icons.rs", renderIconsRust(icons)],
    [
      "clients/packages/stube_tokens/lib/src/icons.g.dart",
      renderIconsDart(icons),
    ],
  ]);
}

if (import.meta.main) {
  for (const [path, content] of outputs(loadSources(TOKENS_DIR))) {
    mkdirSync(dirname(ROOT + path), { recursive: true });
    writeFileSync(ROOT + path, content);
  }
}
