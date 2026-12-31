/** What a catalogue says to a person as "du", or null. Texts with values are filled in first. */
export const sayingDu = (catalogue: object) =>
  JSON.stringify(catalogue, (_, value: unknown) =>
    typeof value === "function"
      ? (value as (...a: unknown[]) => unknown)("x", "CardDAV")
      : value,
  )
    .replaceAll("Deutsch (du)", "")
    .match(
      /(?<!\p{L})(du|dich|dir|dein\p{L}*|bist|hast|kannst|willst|öffne|schließe|gib|wähle|versuche|warte|melde|sieh|erstelle|markiere|kopiere|tippe|klicke|installiere|füge|verwende|speichere|scanne|zeig|bewahre|trage|entferne|widerrufe|exportiere|nimm|lösche|lass|lade|lehne|wechsle|bestätige|prüfe|trenne|wende)(?!\p{L})/giu,
    );
