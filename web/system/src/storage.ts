/** What Admin and Settings both read from `GET /api/v1/storage/usage`. */
import type { SessionInfo } from "@stube/sdk";
import type { Schemas } from "./api.ts";
import { bytes } from "./format.ts";
import { texts } from "./texts/index.ts";

/** One level of the usage: the caller's account or the household. */
export type StorageLevel = Schemas["StorageLevel"];
/** `household` is null without `core/household#manage`. */
export type StorageUsage = Schemas["StorageUsage"];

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
        typeof level.limit_bytes === "number"
          ? bytes(session, level.limit_bytes)
          : t.householdNoLimit,
    },
  ];
};
