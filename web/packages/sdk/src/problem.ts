/** RFC 9457 problem documents (`application/problem+json`) as thrown errors (design D17, D22). */

/** One invalid field of a validation problem. */
export interface FieldError {
  /** RFC 6901 JSON Pointer, such as `/name`; empty for the whole document. */
  readonly pointer: string;
  readonly detail: string;
}

const MEMBERS = new Set([
  "type",
  "title",
  "status",
  "detail",
  "instance",
  "errors",
]);

const text = (value: unknown): string | undefined =>
  typeof value === "string" ? value : undefined;

function fieldErrors(value: unknown): FieldError[] {
  if (!Array.isArray(value)) return [];
  return value.flatMap((item: unknown) => {
    if (typeof item !== "object" || item === null) return [];
    const { pointer, detail } = item as Record<string, unknown>;
    return typeof pointer === "string"
      ? [{ pointer, detail: text(detail) ?? "" }]
      : [];
  });
}

export class ProblemError extends Error {
  override readonly name = "ProblemError";
  /** The problem type URI; branch on this, not on the status alone. */
  readonly type: string;
  readonly title: string;
  readonly status: number;
  readonly detail: string | undefined;
  readonly instance: string | undefined;
  readonly errors: readonly FieldError[];
  /** Members other than the standard ones and `errors`. */
  readonly extensions: Readonly<Record<string, unknown>>;

  constructor(body: Readonly<Record<string, unknown>>, response: Response) {
    const title =
      text(body["title"]) ??
      (response.statusText || `HTTP ${String(response.status)}`);
    super(title);
    this.type = text(body["type"]) ?? "about:blank";
    this.title = title;
    this.status =
      typeof body["status"] === "number" ? body["status"] : response.status;
    this.detail = text(body["detail"]);
    this.instance = text(body["instance"]);
    this.errors = fieldErrors(body["errors"]);
    this.extensions = Object.fromEntries(
      Object.entries(body).filter(([key]) => !MEMBERS.has(key)),
    );
  }

  /**
   * The response's problem, or null when it is not an `application/problem+json` object. Reads a
   * clone, so the caller can still read the body. `untitled` is the title of one without any.
   */
  static async fromResponse(
    response: Response,
    untitled?: string,
  ): Promise<ProblemError | null> {
    const type = response.headers.get("content-type") ?? "";
    if (!/^application\/problem\+json\s*(;|$)/i.test(type)) return null;
    let body: unknown;
    try {
      body = await response.clone().json();
    } catch {
      return null;
    }
    if (typeof body !== "object" || body === null || Array.isArray(body))
      return null;
    const problem = body as Record<string, unknown>;
    const named = untitled === undefined || text(problem["title"])?.trim();
    return new ProblemError(
      named ? problem : { ...problem, title: untitled },
      response,
    );
  }
}
