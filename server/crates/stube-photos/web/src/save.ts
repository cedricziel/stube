/** Hands `url` to the browser as a download named `name`. */
function saveUrl(url: string, name: string): void {
  const link = document.createElement("a");
  link.href = url;
  link.download = name;
  link.click();
}

/** Downloads `blob` as `name` and frees its URL afterwards. */
export function saveBlob(blob: Blob, name: string): void {
  const url = URL.createObjectURL(blob);
  saveUrl(url, name);
  setTimeout(() => {
    URL.revokeObjectURL(url);
  }, 0);
}

/** One `name=value` parameter of a header, with `value` quoted or bare. */
const PARAMETER = /;\s*([^\s=;]+)\s*=\s*("(?:[^"\\]|\\.)*"|[^;]*)/g;

function parameters(header: string): Map<string, string> {
  const found = new Map<string, string>();
  for (const [, name, raw] of header.matchAll(PARAMETER)) {
    if (name === undefined || raw === undefined) continue;
    const key = name.toLowerCase();
    if (found.has(key)) continue;
    found.set(
      key,
      raw.startsWith('"')
        ? raw.slice(1, -1).replace(/\\(.)/g, "$1")
        : raw.trim(),
    );
  }
  return found;
}

/** RFC 8187 `UTF-8'lang'percent-encoded`; undefined for any other charset or bad encoding. */
function extended(value: string): string | undefined {
  const match = /^utf-8'[^']*'(.*)$/i.exec(value);
  if (!match?.[1]) return undefined;
  try {
    return decodeURIComponent(match[1]);
  } catch {
    return undefined;
  }
}

/** Separators, control characters and names made only of dots never reach the filesystem. */
function safe(name: string): string | undefined {
  // eslint-disable-next-line no-control-regex -- stripping control characters is the point
  const cleaned = name.replace(/[/\\\u0000-\u001f\u007f]/g, "").trim();
  return cleaned === "" || /^\.+$/.test(cleaned) ? undefined : cleaned;
}

/**
 * The name the server gave the file in `Content-Disposition`: `filename*` (RFC 8187) first, then
 * `filename`, else `fallback`. Whatever it is, it is a bare file name.
 */
export function filenameFrom(
  disposition: string | null,
  fallback: string,
): string {
  const named = disposition
    ? parameters(disposition)
    : new Map<string, string>();
  const star = named.get("filename*");
  const plain = named.get("filename");
  return (
    (star === undefined ? undefined : safe(extended(star) ?? "")) ??
    (plain === undefined ? undefined : safe(plain)) ??
    fallback
  );
}

/**
 * The name of a Live Photo's clip when it is downloaded beside its still `stillName`: the same
 * name with the extension its media type says (an MP4, else a QuickTime movie).
 */
export function clipName(
  stillName: string,
  contentType: string | null,
): string {
  const dot = stillName.lastIndexOf(".");
  const stem = dot > 0 ? stillName.slice(0, dot) : stillName;
  const type = contentType?.split(";")[0]?.trim().toLowerCase();
  return `${stem}${type === "video/mp4" ? ".mp4" : ".mov"}`;
}
