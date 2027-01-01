import type { Calendar } from "./api.ts";
import { texts } from "./texts/index.ts";

export type SubscriptionInfo = NonNullable<Calendar["subscription"]>;

/** The state of the subscription in words, or a neutral one from a newer server. */
export function stateText(state: string): string {
  const words = texts().subscription.state as Record<string, string>;
  return words[state] ?? words["unknown"] ?? "";
}

/** Why a read failed, in plain words with what to do next. */
export function problemText(problem: string | null | undefined): string {
  const words = texts().subscription.problems as Record<string, string>;
  return (problem ? words[problem] : undefined) ?? words["unknown"] ?? "";
}

/** When it was last read well, as "Last refreshed yesterday at 14:07". */
export function refreshedText(
  subscription: SubscriptionInfo,
  locale: string,
): string | undefined {
  if (!subscription.refreshed_at) return undefined;
  const when = new Date(subscription.refreshed_at);
  if (Number.isNaN(when.getTime())) return undefined;
  const t = texts().subscription;
  const day = (date: Date) =>
    Date.UTC(date.getFullYear(), date.getMonth(), date.getDate()) / 86_400_000;
  const days = Math.round(day(new Date()) - day(when));
  const time = new Intl.DateTimeFormat(locale, {
    hour: "2-digit",
    minute: "2-digit",
  }).format(when);
  if (days === 0) return t.refreshed(t.today, time);
  if (days === 1) return t.refreshed(t.yesterday, time);
  const date = new Intl.DateTimeFormat(locale, {
    dateStyle: "medium",
  }).format(when);
  return t.refreshed(t.on(date), time);
}
