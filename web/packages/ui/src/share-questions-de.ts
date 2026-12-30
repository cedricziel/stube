import type { SharedCollection } from "./share-questions.ts";
import type { AccessGained, AccessKept } from "./sharing.ts";

/** The question before someone gets a collection, in German. Without a number it says "alle". */
export function gains(
  { who, household, guest, role, raised }: AccessGained,
  { name, one, many, count, locale }: SharedCollection,
): string {
  const [subject, sees, may] = household
    ? ["Alle im Haushalt außer Gästen", "sehen", "können"]
    : [who, "sieht", "kann"];
  const can = (what: string): string =>
    raised
      ? `${may} dann ${what} ändern`
      : role === "editor"
        ? `${sees} dann ${what} und ${may} ändern, was darin steht`
        : `${sees} dann ${what}`;
  const now = guest
    ? `${who} ist Gast und sieht „${name}“ jetzt nicht. Mit einer Mitgliedschaft im Haushalt gilt: `
    : "";
  if (count === 0)
    return `${now || `In „${name}“ ist noch nichts. `}${subject} ${can("alles, was dazukommt")}.${household ? " Das gilt auch für Personen, die später dazukommen." : ""}`;
  const all =
    count === undefined
      ? `alle ${many}`
      : count === 1
        ? `1 ${one}`
        : `alle ${count.toLocaleString(locale)} ${many}`;
  return `${now}${subject} ${can(`${all} in „${name}“`)}.${household ? " Das gilt auch für Personen, die später dazukommen." : ""}`;
}

/** The question before a share ends, in German. It names the collection, whose gender is not known. */
export function loses(
  who: string,
  { throughEveryone, losesAdding, household, named }: AccessKept,
  { name }: SharedCollection,
): string {
  if (throughEveryone)
    return `Nicht mehr mit ${who} teilen? Über „Alle im Haushalt“ bleibt „${name}“ sichtbar.${losesAdding ? " Ändern geht dann nicht mehr." : ""}`;
  const phones =
    "Kopien auf ihren Handys verschwinden, wenn diese das nächste Mal abgleichen.";
  if (household)
    return `Nicht mehr mit allen im Haushalt teilen? ${named ? `Wer einzeln ausgewählt wurde, sieht „${name}“ weiterhin. Für alle anderen` : `Für alle anderen`} ist „${name}“ dann nicht mehr zu sehen. ${phones}`;
  return `Nicht mehr mit ${who} teilen? Für diese Person ist „${name}“ dann nicht mehr zu sehen. ${phones}`;
}
