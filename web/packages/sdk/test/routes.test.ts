import { describe, expect, it } from "vitest";
import {
  fillRoute,
  matchRoute,
  toModulePath,
  toQualifiedPath,
} from "@stube/sdk";

const ID = "stube:files:folder:0190a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10";

describe("client routes", () => {
  it("fills_id_placeholder", () => {
    expect(fillRoute("/files/folder/{id}", { id: ID })).toBe(
      `/files/folder/${ID}`,
    );
    expect(fillRoute("/music/{album}/{id}", { album: "a b/c", id: "1" })).toBe(
      "/music/a%20b%2Fc/1",
    );
    expect(() => fillRoute("/files/folder/{id}", {})).toThrow(
      /no value for {id}/,
    );
  });

  it("matches_deep_link_to_module_route", () => {
    const patterns = ["/files", "/files/file/{id}", "/files/folder/{id}"];
    expect(matchRoute(patterns, `/files/folder/${ID}`)).toEqual({
      pattern: "/files/folder/{id}",
      params: { id: ID },
    });
    expect(matchRoute(patterns, "/files/folder/a%20b")?.params).toEqual({
      id: "a b",
    });
    expect(matchRoute(patterns, "/files/folder")).toBeNull();
    expect(matchRoute(patterns, `/files/folder/${ID}/x`)).toBeNull();
    expect(matchRoute(patterns, "/files")?.pattern).toBe("/files");
    expect(matchRoute(patterns, "/files/")?.pattern).toBe("/files");
    expect(matchRoute(["/x"], "files/x")).toBeNull();
  });

  it("strips_and_restores_module_prefix", () => {
    expect(toModulePath("files", `/files/folder/${ID}`)).toBe(`/folder/${ID}`);
    expect(toQualifiedPath("files", `/folder/${ID}`)).toBe(
      `/files/folder/${ID}`,
    );
    expect(toModulePath("files", "/filesystem/x")).toBeNull();
    expect(toModulePath("files", "/music/x")).toBeNull();
  });

  it("module_root_maps_to_slash", () => {
    expect(toModulePath("files", "/files")).toBe("/");
    expect(toModulePath("files", "/files/")).toBe("/");
    expect(toQualifiedPath("files", "/")).toBe("/files");
  });
});
