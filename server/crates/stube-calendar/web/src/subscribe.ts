import type { ProblemError } from "@stube/sdk";
import type { Calendar } from "./api.ts";

/** What one open subscribe form reports to the page. */
export type SubscribeOutcome =
  | { kind: "saved"; calendar: Calendar }
  | { kind: "closed" }
  | { kind: "denied"; problem: ProblemError }
  | { kind: "invalid"; pointer: string | undefined }
  | {
      kind: "limited";
      wait: number | undefined;
      problem: ProblemError;
      uncertain: boolean;
    }
  | { kind: "full" }
  | { kind: "refused"; detail: string | undefined }
  | { kind: "signedOut" }
  | { kind: "lost" }
  | { kind: "tooOld" };
