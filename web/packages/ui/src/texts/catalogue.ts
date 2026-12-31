/** The texts of one app in the language its page speaks. */
export interface Catalogue<T> {
  /** The texts; read them when they are shown, never while a file loads. */
  readonly texts: () => T;
  /**
   * Makes `texts` speak a `session.locale`. English is there at once (null); German loads first.
   * The page loads again when the language changes, so shown texts never do.
   */
  readonly load: (locale: string) => Promise<void> | null;
}

export function catalogue<T>(
  en: T,
  de: () => Promise<T>,
  deFormal: () => Promise<T>,
): Catalogue<T> {
  let current = en;
  /** The language asked for last: one that arrives after another was asked for is dropped. */
  let asked = "en";
  return {
    texts: () => current,
    load(locale) {
      if (!/^de(-|$)/i.test(locale)) {
        asked = "en";
        current = en;
        return null;
      }
      const language = /^de-x-formal$/i.test(locale) ? "de-x-formal" : "de";
      asked = language;
      return (language === "de" ? de() : deFormal()).then((loaded) => {
        if (asked === language) current = loaded;
      });
    },
  };
}
