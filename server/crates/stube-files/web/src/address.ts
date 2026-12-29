/** Where a link in a file leads, in the forms the web and Hub both follow. */
export function addressOf(url: string): { href: string; says: string } | "relative" | "unsafe" {
  let to: URL;
  try {
    to = new URL(url);
  } catch {
    return "relative";
  }
  if (to.protocol === "https:" || to.protocol === "http:")
    return to.username || to.password ? "unsafe" : { href: to.href, says: to.host };
  // A number or one address and nothing else: a mail link could name other recipients and a text.
  if (to.protocol === "tel:") {
    const number = decode(to.pathname).replace(/[^\d+]/g, "");
    return number ? { href: `tel:${number}`, says: number } : "unsafe";
  }
  if (to.protocol === "mailto:") {
    const address = decode(to.pathname);
    return /^[\w.+-]+@[\w.-]+$/.test(address) ? { href: `mailto:${address}`, says: address } : "unsafe";
  }
  return "unsafe";
}

export function decode(text: string): string {
  try {
    return decodeURIComponent(text);
  } catch {
    return "";
  }
}
