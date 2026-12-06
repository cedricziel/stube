import { aliasTarget, isObject } from "./model.ts";

/** Formats a token value as CSS, rendering each alias with `alias(path)`. */
export function formatValue(
  value: unknown,
  alias: (path: string) => string,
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
  /^(?:ui-[a-z-]+|system-ui|sans-serif|serif|monospace|cursive|fantasy|math|emoji)$/;

const fontName = (name: string): string =>
  GENERIC_FAMILIES.test(name) || /^[\w-]+$/.test(name) ? name : `"${name}"`;

/** A DTCG 2025.10 sRGB colour: its hex, or `rgb(r g b / alpha)` when translucent. */
function colour(value: Record<string, unknown>): string {
  const hex = String(value["hex"]);
  const alpha = value["alpha"];
  if (typeof alpha !== "number" || alpha === 1) return hex;
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
  return `rgb(${String(r)} ${String(g)} ${String(b)} / ${String(alpha)})`;
}
