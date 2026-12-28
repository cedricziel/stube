/** What Admin and Settings both read from `GET /api/v1/storage/usage`. */
import type { SessionInfo } from "@stube/sdk";
import { bytes } from "./format.ts";

/** One level of the usage: the caller's account or the household. */
export interface StorageLevel {
  readonly used_bytes: number;
  readonly reserved_bytes: number;
  readonly limit_bytes: number | null;
}

/** `GET /api/v1/storage/usage`; `household` is null without `core/household#manage`. */
export interface StorageUsage {
  readonly account: StorageLevel;
  readonly household: StorageLevel | null;
}

/** The household's figures as `StatGrid` tiles. */
export const householdStats = (session: SessionInfo, level: StorageLevel) => [
  { label: "Household used", value: bytes(session, level.used_bytes) },
  {
    label: "Reserved for uploads",
    value: bytes(session, level.reserved_bytes),
  },
  {
    label: "Household quota",
    value:
      level.limit_bytes === null
        ? "No limit"
        : bytes(session, level.limit_bytes),
  },
];
