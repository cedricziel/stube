/**
 * Global ids and the `application/x-stube-object` drag payload (design D13). The payload is a
 * hint, never authority: the receiving module acts through its own API.
 */
import type { ObjectPayload } from "./contract.ts";

export const OBJECT_PAYLOAD_MIME = "application/x-stube-object";
export const MAX_PAYLOAD_ITEMS = 1000;
export const MAX_PAYLOAD_BYTES = 256 * 1024;

const SEGMENT = "[a-z][a-z0-9-]{0,31}";
const GLOBAL_ID = new RegExp(
  `^stube:(${SEGMENT}):(${SEGMENT}):[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$`,
);

/** Whether `id` is `stube:<module>:<type>:<uuid>` with a lowercase version 7 UUID. */
export const isGlobalId = (id: string): boolean => GLOBAL_ID.test(id);

/** A payload the shell refuses; the message says why. */
export class ObjectPayloadError extends Error {
  override readonly name = "ObjectPayloadError";
}

const fail = (reason: string): never => {
  throw new ObjectPayloadError(reason);
};

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

function checkSize(text: string): void {
  const bytes = new TextEncoder().encode(text).length;
  if (bytes > MAX_PAYLOAD_BYTES)
    fail(`payload is ${String(bytes)} bytes, more than 256 KiB`);
}

function checkItem(item: unknown, index: number): void {
  if (!isRecord(item)) return fail(`item ${String(index)} is not an object`);
  const { id, type } = item;
  const parts = typeof id === "string" ? GLOBAL_ID.exec(id) : null;
  if (!parts) return fail(`item ${String(index)}: id is not a global id`);
  if (type !== `${parts[1] ?? ""}/${parts[2] ?? ""}`)
    fail(
      `item ${String(index)}: id ${String(id)} does not match type ${String(type)}`,
    );
  for (const field of ["title", "mime", "deep_link"]) {
    if (item[field] !== undefined && typeof item[field] !== "string")
      fail(`item ${String(index)}: ${field} is not a string`);
  }
}

function check(value: unknown): ObjectPayload {
  if (!isRecord(value)) return fail("payload is not an object");
  if (value["v"] !== 1) fail(`payload version ${String(value["v"])} is not 1`);
  const { items, source } = value;
  if (
    !Array.isArray(items) ||
    items.length < 1 ||
    items.length > MAX_PAYLOAD_ITEMS
  )
    fail("payload must carry 1 to 1000 items");
  (items as unknown[]).forEach(checkItem);
  if (
    !isRecord(source) ||
    typeof source["module"] !== "string" ||
    typeof source["window"] !== "string"
  )
    fail("payload source needs a module and a window");
  return value as unknown as ObjectPayload;
}

/** Parses and validates a dropped payload; throws `ObjectPayloadError` naming the problem. */
export function parseObjectPayload(text: string): ObjectPayload {
  checkSize(text);
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch {
    return fail("payload is not JSON");
  }
  return check(value);
}

/** Validates and serializes a payload for `dataTransfer`. */
export function serializeObjectPayload(payload: ObjectPayload): string {
  const text = JSON.stringify(check(payload));
  checkSize(text);
  return text;
}
