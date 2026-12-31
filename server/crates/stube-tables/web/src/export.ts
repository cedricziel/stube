import { local } from "./client.ts";
import { texts } from "./texts/index.ts";

/** The authenticated route that streams the whole table as a ZIP. */
export function exportPath(id: string): string {
  // eslint-disable-next-line stube/generated-client -- the browser downloads the ZIP as bytes
  return `/api/tables/v1/tables/${local(id)}/export`;
}

/** A bare, readable download name derived from the table title. */
export function archiveName(title: string): string {
  const clean = title
    .replace(/[/\\\p{Cc}]/gu, " ")
    .replace(/\s+/g, " ")
    .trim()
    .replace(/^[.\s]+/, "")
    .trim()
    .slice(0, 120)
    .trim();
  const stem =
    clean === "" || /^\.+$/.test(clean) ? texts().export.file : clean;
  return `${stem}.zip`;
}
