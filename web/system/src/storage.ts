/** What Admin and Settings both read from `GET /api/v1/storage/usage`. */
import type { SessionInfo } from "@stube/sdk";
import { bytes } from "./format.ts";
import { texts } from "./texts/index.ts";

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
export const householdStats = (session: SessionInfo, level: StorageLevel) => {
  const t = texts().storage;
  return [
    { label: t.householdUsed, value: bytes(session, level.used_bytes) },
    {
      label: t.householdReserved,
      value: bytes(session, level.reserved_bytes),
    },
    {
      label: t.householdQuota,
      value:
        level.limit_bytes === null
          ? t.householdNoLimit
          : bytes(session, level.limit_bytes),
    },
  ];
};
