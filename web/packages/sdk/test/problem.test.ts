import { describe, expect, it } from "vitest";
import { ProblemError } from "@stube/sdk";

const problem = {
  type: "urn:stube:problem:validation",
  title: "Validation failed",
  status: 400,
  detail: "2 fields are invalid",
  instance: "/api/files/v1/folders",
  errors: [
    { pointer: "/name", detail: "must not be empty" },
    { pointer: "/parent", detail: "does not exist" },
  ],
  retry: true,
};

const respond = (
  body: string,
  type = "application/problem+json",
  status = 400,
) => new Response(body, { status, headers: { "content-type": type } });

describe("ProblemError", () => {
  it("keeps_type_title_status_detail_and_pointers", async () => {
    const error = await ProblemError.fromResponse(
      respond(JSON.stringify(problem)),
    );
    expect(error).toBeInstanceOf(ProblemError);
    expect(error).toMatchObject({
      type: "urn:stube:problem:validation",
      title: "Validation failed",
      status: 400,
      detail: "2 fields are invalid",
      instance: "/api/files/v1/folders",
      message: "Validation failed",
    });
    expect(error?.errors.map((e) => e.pointer)).toEqual(["/name", "/parent"]);
    expect(error?.extensions).toEqual({ retry: true });
  });

  it("other_responses_are_not_problems", async () => {
    expect(
      await ProblemError.fromResponse(respond("{}", "application/json")),
    ).toBeNull();
    const notJson = respond("not json");
    expect(await ProblemError.fromResponse(notJson)).toBeNull();
    expect(await notJson.text()).toBe("not json");
  });

  it("missing_fields_fall_back_to_the_response", async () => {
    const error = await ProblemError.fromResponse(
      respond('{"errors":"x"}', "application/problem+json; charset=utf-8", 503),
    );
    expect(error).toMatchObject({
      type: "about:blank",
      status: 503,
      errors: [],
    });
  });
});
