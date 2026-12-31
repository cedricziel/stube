import type { IconName } from "@stube/tokens/icons";
import { en } from "./texts/en.ts";
import type { UiTexts } from "./texts/index.ts";

/** What `ProblemView` offers for a problem: chosen by its `type`, never by its status. */
export interface ProblemPresentation {
  readonly icon: IconName;
  /** `signin` authenticates; `retry` repeats the request or fetches fresh state first. */
  readonly action?: {
    readonly kind: "retry" | "signin";
    readonly label: string;
  };
}

const CORE = "urn:stube:problem:";

interface Presentation {
  readonly icon: IconName;
  readonly offers?: keyof UiTexts["problem"];
}

const PRESENTATIONS: Readonly<Record<string, Presentation>> = {
  unauthenticated: { icon: "lock", offers: "signin" },
  "step-up-required": { icon: "lock", offers: "signin" },
  forbidden: { icon: "lock" },
  "household-required": { icon: "household" },
  "not-found": { icon: "search" },
  validation: { icon: "warning" },
  conflict: { icon: "warning", offers: "reload" },
  "precondition-failed": { icon: "warning", offers: "reload" },
  "rate-limited": { icon: "warning", offers: "retry" },
  "not-ready": { icon: "info", offers: "retry" },
  "blobs:storage-unavailable": { icon: "warning", offers: "retry" },
  internal: { icon: "error", offers: "retry" },
};

const FALLBACK: Presentation = { icon: "error" };

export function presentProblem(
  type: string,
  texts: Pick<UiTexts, "problem"> = en,
): ProblemPresentation {
  const { icon, offers } = type.startsWith(CORE)
    ? (PRESENTATIONS[type.slice(CORE.length)] ?? FALLBACK)
    : FALLBACK;
  if (!offers) return { icon };
  return {
    icon,
    action: {
      kind: offers === "signin" ? "signin" : "retry",
      label: texts.problem[offers],
    },
  };
}
