/**
 * The JSON Schema 2020-12 subset `SchemaForm` renders (design D21), JSON Pointers into the
 * edited document, and JSON Merge Patch (RFC 7386) of what changed.
 */

/** The keywords `SchemaForm` reads; anything else makes the property read-only JSON. */
export interface JsonSchema {
  readonly type?: string | readonly string[];
  readonly title?: string;
  readonly description?: string;
  readonly default?: unknown;
  readonly enum?: readonly unknown[];
  readonly format?: string;
  readonly minimum?: number;
  readonly maximum?: number;
  readonly properties?: Readonly<Record<string, JsonSchema>>;
  readonly items?: JsonSchema;
  readonly [keyword: string]: unknown;
}

interface FieldBase {
  /** RFC 6901 pointer of the value, such as `/display/size`. */
  readonly pointer: string;
  readonly title: string;
  readonly description: string | undefined;
}

export type Field = FieldBase &
  (
    | { readonly kind: "object"; readonly fields: readonly Field[] }
    | {
        readonly kind: "text";
        readonly format: "text" | "email" | "url" | "date";
      }
    | { readonly kind: "enum"; readonly options: readonly string[] }
    | { readonly kind: "boolean" }
    | {
        readonly kind: "number";
        readonly integer: boolean;
        readonly minimum: number | undefined;
        readonly maximum: number | undefined;
      }
    | { readonly kind: "multi"; readonly options: readonly string[] }
    | { readonly kind: "json" }
  );

/** Keywords whose meaning the form cannot render as plain controls. */
const COMPOSITE = [
  "oneOf",
  "anyOf",
  "allOf",
  "not",
  "if",
  "$ref",
  "patternProperties",
];
const FORMATS: Readonly<Record<string, "email" | "url" | "date" | undefined>> =
  {
    email: "email",
    uri: "url",
    date: "date",
  };

const strings = (
  values: readonly unknown[] | undefined,
): string[] | undefined =>
  values?.every((v) => typeof v === "string")
    ? [...new Set(values as string[])]
    : undefined;

const escapeToken = (name: string): string =>
  name.replaceAll("~", "~0").replaceAll("/", "~1");

const tokens = (pointer: string): string[] =>
  pointer
    .split("/")
    .slice(1)
    .map((t) => t.replaceAll("~1", "/").replaceAll("~0", "~"));

function fieldOf(name: string, schema: JsonSchema, pointer: string): Field {
  const base = {
    pointer,
    title: schema.title ?? name,
    description: schema.description,
  };
  if (COMPOSITE.some((keyword) => keyword in schema))
    return { ...base, kind: "json" };
  const options = strings(schema.enum);
  switch (schema.type) {
    case "object":
      return schema.properties
        ? { ...base, kind: "object", fields: fieldsOf(schema, pointer) }
        : { ...base, kind: "json" };
    case "string":
      if (options) return { ...base, kind: "enum", options };
      if (schema.enum) return { ...base, kind: "json" };
      return {
        ...base,
        kind: "text",
        format: FORMATS[schema.format ?? ""] ?? "text",
      };
    case "boolean":
      return { ...base, kind: "boolean" };
    case "integer":
    case "number":
      return {
        ...base,
        kind: "number",
        integer: schema.type === "integer",
        minimum: schema.minimum,
        maximum: schema.maximum,
      };
    case "array": {
      const itemOptions = strings(schema.items?.enum);
      return itemOptions
        ? { ...base, kind: "multi", options: itemOptions }
        : { ...base, kind: "json" };
    }
    default:
      return { ...base, kind: "json" };
  }
}

/** The fields of an object schema's properties, in declaration order. */
export function fieldsOf(schema: JsonSchema, pointer = ""): Field[] {
  return Object.entries(schema.properties ?? {}).map(([name, property]) =>
    fieldOf(name, property, `${pointer}/${escapeToken(name)}`),
  );
}

/** `fields` and every field nested in them. */
export const allFields = (fields: readonly Field[]): Field[] =>
  fields.flatMap((f) =>
    f.kind === "object" ? [f, ...allFields(f.fields)] : [f],
  );

const isObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** An own property only: names such as `constructor` must not reach `Object.prototype`. */
const own = (
  object: Readonly<Record<string, unknown>>,
  key: string,
): unknown => (Object.hasOwn(object, key) ? object[key] : undefined);

/** Sets an own property, even one named `__proto__`. */
function put(
  object: Record<string, unknown>,
  key: string,
  value: unknown,
): void {
  Object.defineProperty(object, key, {
    value,
    writable: true,
    enumerable: true,
    configurable: true,
  });
}

/** `value` with each missing property that has a `default` filled in, recursively. */
export function withDefaults(
  schema: JsonSchema,
  value: unknown,
): Record<string, unknown> {
  const result: Record<string, unknown> = isObject(value) ? { ...value } : {};
  for (const [name, property] of Object.entries(schema.properties ?? {})) {
    const present = own(result, name);
    if (present === undefined && property.default !== undefined)
      put(result, name, structuredClone(property.default));
    else if (property.type === "object" && property.properties) {
      const nested = withDefaults(property, present);
      if (present !== undefined || Object.keys(nested).length > 0)
        put(result, name, nested);
    }
  }
  return result;
}

/** The value at `pointer` in `document`, or undefined. */
export function getAt(document: unknown, pointer: string): unknown {
  let current = document;
  for (const token of tokens(pointer)) {
    if (!isObject(current)) return undefined;
    current = own(current, token);
  }
  return current;
}

/** Sets (or, for undefined, removes) the value at `pointer`, creating objects on the way. */
export function setAt(
  document: Record<string, unknown>,
  pointer: string,
  value: unknown,
): void {
  const path = tokens(pointer);
  const last = path.pop();
  if (last === undefined) return;
  let current = document;
  for (const token of path) {
    const next = own(current, token);
    if (isObject(next)) current = next;
    else {
      const created = {};
      put(current, token, created);
      current = created;
    }
  }
  if (value === undefined) Reflect.deleteProperty(current, last);
  else put(current, last, value);
}

/** Leaves and arrays only; `mergePatch` recurses into objects itself. */
export const equal = (a: unknown, b: unknown): boolean =>
  JSON.stringify(a) === JSON.stringify(b);

/** The JSON Merge Patch from `before` to `after`: changed keys only, removed keys as `null`. */
export function mergePatch(
  before: Readonly<Record<string, unknown>>,
  after: Readonly<Record<string, unknown>>,
): Record<string, unknown> {
  const patch: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(after)) {
    const old = own(before, key);
    if (value === undefined) continue;
    if (isObject(old) && isObject(value)) {
      const nested = mergePatch(old, value);
      if (Object.keys(nested).length > 0) put(patch, key, nested);
    } else if (!equal(old, value)) put(patch, key, value);
  }
  for (const key of Object.keys(before))
    if (own(before, key) !== undefined && own(after, key) === undefined)
      put(patch, key, null);
  return patch;
}

const DECIMAL = /^-?\d+(\.\d+)?([eE][-+]?\d+)?$/;
const WHOLE = /^-?\d+$/;

/** A number field's text as a number, `undefined` when blank, or `NaN` when not decimal. */
export function parseNumber(
  text: string,
  integer: boolean,
): number | undefined {
  const trimmed = text.trim();
  if (trimmed === "") return undefined;
  return (integer ? WHOLE : DECIMAL).test(trimmed)
    ? Number(trimmed)
    : Number.NaN;
}
