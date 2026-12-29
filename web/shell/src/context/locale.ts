/** The languages a person can choose (interface-language design D1). */
const CHOICES = ["en", "de", "de-x-formal"];

/**
 * The device's language: German where it comes before English in the browser's list, otherwise
 * the first one, which decides how dates and numbers look.
 */
export function deviceLocale(languages: readonly string[]): string {
  const known = languages.find((tag) => /^(de|en)(-|$)/i.test(tag));
  return known && /^de/i.test(known) ? known : (languages[0] ?? "en");
}

/**
 * The locale windows get (interface-language design D2): the account's choice, or the
 * device's. A tag this shell does not know is shortened from its end. The device's own tag
 * stays where it is a region of the chosen language, so that `en-GB` keeps its formats.
 */
export function localeFor(choice: string | null, device: string): string {
  const parts = choice?.split("-") ?? [];
  while (parts.length > 0) {
    const tag = parts.join("-");
    if (CHOICES.includes(tag))
      return device.startsWith(`${tag}-`) ? device : tag;
    parts.pop();
  }
  return device;
}
