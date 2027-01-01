import { de } from "./de.ts";
import type { Texts } from "./index.ts";

const replacements: [string, string][] = [
  ["Du kannst", "Sie können"],
  ["Deine ", "Ihre "],
  ["Dein ", "Ihr "],
  ["die du nicht sehen kannst", "die Sie nicht sehen können"],
  ["in deinem Haushalt", "in Ihrem Haushalt"],
  ["Nur du kannst", "Nur Sie können"],
  ["Versuche es noch einmal", "Versuchen Sie es noch einmal"],
  ["versuche es noch einmal", "versuchen Sie es noch einmal"],
  ["Versuche es gleich noch einmal", "Versuchen Sie es gleich noch einmal"],
  ["versuche es gleich noch einmal", "versuchen Sie es gleich noch einmal"],
  ["Sieh in der Liste nach", "Sehen Sie in der Liste nach"],
  ["Sieh im Verlauf nach", "Sehen Sie im Verlauf nach"],
  [
    "Schalte die Regel aus und wieder ein, dann klappt es",
    "Schalten Sie die Regel aus und wieder ein, dann klappt es",
  ],
  ["Erhöhe ihn zuerst", "Erhöhen Sie ihn zuerst"],
  ["Trage zuerst", "Tragen Sie zuerst"],
  ["prüfe deinen Zugriff", "prüfen Sie Ihren Zugriff"],
  ["prüfe, ob", "prüfen Sie, ob"],
  ["Lege in Tabellen", "Legen Sie in Tabellen"],
  ["oder teile eine", "oder teilen Sie eine"],
  ["und komm dann zurück", "und kommen Sie dann zurück"],
  ["Gib 1 bis 200", "Geben Sie 1 bis 200"],
  ["Wähle eine Tabelle", "Wählen Sie eine Tabelle"],
  ["Wähle sie neu", "Wählen Sie sie neu"],
  ["Wähle neu", "Wählen Sie neu"],
  ["Prüfe die Felder", "Prüfen Sie die Felder"],
  ["Prüfe sie", "Prüfen Sie sie"],
  ["Das kannst du nicht mehr", "Das können Sie nicht mehr"],
  ["Melde dich neu an", "Melden Sie sich neu an"],
];

function formalText(words: string): string {
  let out = words;
  for (const [from, to] of replacements) out = out.replaceAll(from, to);
  return out;
}

function formalise(value: unknown): unknown {
  if (typeof value === "string") return formalText(value);
  if (typeof value === "function")
    return (...args: unknown[]) =>
      formalise((value as (...a: unknown[]) => unknown)(...args));
  if (value && typeof value === "object")
    return Object.fromEntries(
      Object.entries(value).map(([key, item]) => [key, formalise(item)]),
    );
  return value;
}

/** German with "Sie". */
export const deFormal = formalise(de) as Texts;
