import { ProblemError } from "@stube/sdk";
import { catalogue } from "./catalogue.ts";

/** A translation's way to say what the server says in English. */
export interface ServerProblems {
  /**
   * By the last part of the problem's `type`: texts that say it all. Without `detail`, the
   * server's own detail follows.
   */
  readonly known: Readonly<Record<string, { title: string; detail?: string }>>;
  /** Any other problem, with the server's title. */
  failed(words: string): string;
  /** The server's detail on a problem or a field. */
  says(words: string): string;
}

/** Null in the server's own language. */
const { texts: words, load } = catalogue<ServerProblems | null>(
  null,
  () => import("./problems-de.ts").then((m) => m.du),
  () => import("./problems-de.ts").then((m) => m.sie),
);
export const loadProblemWords = load;

const CORE = "urn:stube:problem:";

/** A problem from the server in the language that `translateWindow` loaded; else as it is. */
export function inPageLanguage(problem: ProblemError): ProblemError {
  const server = words();
  if (!server) return problem;
  const { type, title, detail, status, instance, errors, extensions } = problem;
  const known = type.startsWith(CORE)
    ? server.known[type.slice(CORE.length)]
    : undefined;
  return new ProblemError(
    {
      ...extensions,
      type,
      status,
      instance,
      title: known?.title ?? server.failed(title),
      detail: known?.detail ?? (detail && server.says(detail)),
      errors: errors.map((e) => ({
        ...e,
        detail: e.detail && server.says(e.detail),
      })),
    },
    Response.error(),
  );
}
