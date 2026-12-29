import type { ApiAccess } from "@stube/sdk";
import { createApiClient } from "@stube/sdk/client";
import type { components, paths } from "@stube/sdk/openapi";
import { describe, expectTypeOf, it } from "vitest";

declare const api: ApiAccess;

const client = createApiClient<paths>(api);
const RULE = "/api/v1/household/join-rules/{id}";

describe("generated OpenAPI types", () => {
  it("structured_json_answer_is_typed_as_its_body", async () => {
    const { data } = await client.GET("/api/v1/activity");
    expectTypeOf(data).toEqualTypeOf<components["schemas"]["ActivityPage"]>();
  });

  it("household_modules_path_is_typed", async () => {
    expectTypeOf<paths>().toHaveProperty("/api/v1/household/modules");
    const { data } = await client.GET("/api/v1/household/modules");
    expectTypeOf(data).toEqualTypeOf<components["schemas"]["ModulesPage"]>();
  });

  it("an_empty_answer_has_no_data", async () => {
    const { data } = await client.DELETE(RULE, {
      params: { path: { id: "1" } },
    });
    expectTypeOf(data).toEqualTypeOf<undefined>();
  });

  it("an_optional_body_may_be_sent_or_left_out", () => {
    void client.POST("/api/v1/search/reindex");
    void client.POST("/api/v1/search/reindex", { body: {} });
    // @ts-expect-error -- not the body of this operation
    void client.POST("/api/v1/search/reindex", { body: "all" });
  });

  it("refuses_calls_the_document_does_not_have", () => {
    // @ts-expect-error -- no such path
    void client.GET("/api/v1/nowhere");
    // @ts-expect-error -- the operation needs a body
    void client.POST("/api/v1/household/join-rules");
    // @ts-expect-error -- the operation needs its path parameter
    void client.DELETE(RULE, {});
  });
});
