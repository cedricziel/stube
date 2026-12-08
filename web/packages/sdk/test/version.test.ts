import { expect, it } from "vitest";
import { CONTRACT_VERSION } from "@stube/sdk";

it("exports_contract_version", () => {
  expect(CONTRACT_VERSION).toBe("1.1.0");
});
