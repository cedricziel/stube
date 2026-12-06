import type { IconName } from "@stube/tokens/icons";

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

const SIGN_IN = { kind: "signin", label: "Sign in" } as const;
const RETRY = { kind: "retry", label: "Try again" } as const;
const RELOAD = { kind: "retry", label: "Reload" } as const;

const PRESENTATIONS: Readonly<Record<string, ProblemPresentation>> = {
  unauthenticated: { icon: "lock", action: SIGN_IN },
  "step-up-required": { icon: "lock", action: SIGN_IN },
  forbidden: { icon: "lock" },
  "household-required": { icon: "household" },
  "not-found": { icon: "search" },
  validation: { icon: "warning" },
  conflict: { icon: "warning", action: RELOAD },
  "precondition-failed": { icon: "warning", action: RELOAD },
  "rate-limited": { icon: "warning", action: RETRY },
  "not-ready": { icon: "info", action: RETRY },
  internal: { icon: "error", action: RETRY },
};

const FALLBACK: ProblemPresentation = { icon: "error" };

export function presentProblem(type: string): ProblemPresentation {
  return type.startsWith(CORE)
    ? (PRESENTATIONS[type.slice(CORE.length)] ?? FALLBACK)
    : FALLBACK;
}
