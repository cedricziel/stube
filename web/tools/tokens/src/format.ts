import { aliasTarget, isObject } from "./model.ts";

/**
 * Formats a token value as CSS, rendering each alias with `alias(path)` and the size of a text style
 * with `textSize`.
 */
export function formatValue(
  value: unknown,
  alias: (path: string) => string,
  textSize: (size: string) => string = String,
): string {
  const target = aliasTarget(value);
  if (target !== undefined) return alias(target);
  if (typeof value === "string" || typeof value === "number")
    return String(value);
  if (Array.isArray(value)) {
    if (value.length === 4 && value.every((v) => typeof v === "number")) {
      return `cubic-bezier(${value.join(", ")})`;
    }
    if (value.every((v) => typeof v === "string"))
      return value.map(fontName).join(", ");
    return value.map((layer) => formatValue(layer, alias)).join(", ");
  }
  if (isObject(value)) {
    if ("colorSpace" in value) return colour(value);
    if ("unit" in value) {
      // A zero length needs no unit; a zero time does (`0s`).
      if (value["value"] === 0 && value["unit"] === "px") return "0";
      return `${String(value["value"])}${String(value["unit"])}`;
    }
    if ("fontFamily" in value) {
      // The `font` shorthand, so components inside shadow roots can use a text style.
      const [weight, size, lineHeight, family] = [
        "fontWeight",
        "fontSize",
        "lineHeight",
        "fontFamily",
      ].map((k) => formatValue(value[k], alias));
      return `${String(weight)} ${textSize(String(size))}/${String(lineHeight)} ${String(family)}`;
    }
    if ("offsetX" in value) {
      const parts = ["offsetX", "offsetY", "blur", "spread", "color"].map((k) =>
        formatValue(value[k], alias),
      );
      return (value["inset"] === true ? "inset " : "") + parts.join(" ");
    }
  }
  throw new Error(`unsupported token value ${JSON.stringify(value)}`);
}

const GENERIC_FAMILIES =
  /^(?:ui-[a-z-]+|system-ui|sans-serif|serif|monospace|cursive|fantasy|math|emoji|fangsong)$/;

/** Generic families stay keywords; every other family is quoted, so `Default` stays a name. */
const fontName = (name: string): string =>
  GENERIC_FAMILIES.test(name) ? name : JSON.stringify(name);

/** The 0–255 channels of a colour's 6-digit `hex`; fails on anything else. */
export function rgbChannels(value: unknown): [number, number, number] {
  const hex = (value as { hex?: unknown } | null)?.hex;
  if (typeof hex !== "string" || !/^#[0-9a-f]{6}$/i.test(hex)) {
    throw new Error(`colour ${JSON.stringify(value)} has no 6-digit hex`);
  }
  const [r = 0, g = 0, b = 0] = [1, 3, 5].map((i) =>
    parseInt(hex.slice(i, i + 2), 16),
  );
  return [r, g, b];
}

/** A DTCG 2025.10 sRGB colour: its hex, or `rgb(r g b / alpha)` when translucent. */
function colour(value: Record<string, unknown>): string {
  if (value["colorSpace"] !== "srgb") {
    throw new Error(`colour ${JSON.stringify(value)} is not srgb`);
  }
  const [r, g, b] = rgbChannels(value);
  const alpha = value["alpha"];
  if (typeof alpha !== "number" || alpha === 1) return String(value["hex"]);
  return `rgb(${String(r)} ${String(g)} ${String(b)} / ${String(alpha)})`;
}
