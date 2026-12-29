/** Version of the web module contract (design D3, D4); the package major equals its major. */
export const CONTRACT_VERSION = "1.5.0";

export { type ApiAnswer, type ApiClient, createApiClient } from "./client.ts";
export type * from "./contract.ts";
export {
  isGlobalId,
  MAX_PAYLOAD_BYTES,
  MAX_PAYLOAD_ITEMS,
  OBJECT_PAYLOAD_MIME,
  ObjectPayloadError,
  parseObjectPayload,
  serializeObjectPayload,
} from "./payload.ts";
export { type FieldError, ProblemError } from "./problem.ts";
export {
  fillRoute,
  matchRoute,
  type RouteMatch,
  toModulePath,
  toQualifiedPath,
} from "./routes.ts";
