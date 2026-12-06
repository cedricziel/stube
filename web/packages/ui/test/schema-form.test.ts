import { ProblemError } from "@stube/sdk";
import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { SchemaForm } from "../src/index.ts";
import { mergePatch } from "../src/schema-form.ts";
import { axeViolations } from "./axe.ts";

const schema = {
  type: "object",
  properties: {
    name: { type: "string", title: "Display name" },
    theme: { type: "string", title: "Theme", enum: ["day", "evening"] },
    notify: { type: "boolean", title: "Notifications", default: true },
    display: {
      type: "object",
      title: "Display",
      properties: {
        size: { type: "integer", title: "Size", minimum: 1, maximum: 5 },
      },
    },
    channels: {
      type: "array",
      title: "Channels",
      items: { type: "string", enum: ["mail", "push"] },
    },
    rule: {
      title: "Rule",
      oneOf: [{ type: "string" }, { type: "integer" }],
    },
  },
} as const;

const value = {
  name: "Ada",
  theme: "day",
  display: { size: 2 },
  channels: ["mail"],
  rule: { every: "day" },
};

describe("SchemaForm", () => {
  it("sends_only_changed_keys", async () => {
    const user = userEvent.setup();
    const onsubmit = vi.fn();
    render(SchemaForm, { schema, value, onsubmit });

    const name = screen.getByRole("textbox", { name: "Display name" });
    await user.clear(name);
    await user.type(name, "Grace");
    const size = screen.getByRole("textbox", { name: "Size" });
    await user.clear(size);
    await user.type(size, "3");
    await user.click(screen.getByRole("checkbox", { name: "push" }));
    await user.click(screen.getByRole("button", { name: "Save" }));

    expect(onsubmit).toHaveBeenCalledWith({
      name: "Grace",
      display: { size: 3 },
      channels: ["mail", "push"],
    });
  });

  it("defaults_fill_missing_values_without_being_sent", async () => {
    const user = userEvent.setup();
    const onsubmit = vi.fn();
    render(SchemaForm, { schema, value, onsubmit });
    expect(
      screen
        .getByRole("switch", { name: "Notifications" })
        .getAttribute("aria-checked"),
    ).toBe("true");
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(onsubmit).toHaveBeenCalledWith({});
  });

  it("out_of_range_number_blocks_submit", async () => {
    const user = userEvent.setup();
    const onsubmit = vi.fn();
    render(SchemaForm, { schema, value, onsubmit });
    const size = screen.getByRole("textbox", { name: "Size" });
    await user.clear(size);
    await user.type(size, "9");
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(onsubmit).not.toHaveBeenCalled();
    expect(size.getAttribute("aria-invalid")).toBe("true");
  });

  it("maps_validation_pointer_to_field", () => {
    const problem = new ProblemError(
      {
        type: "urn:stube:problem:validation",
        title: "Invalid settings",
        errors: [
          { pointer: "/display/size", detail: "Too large for this screen" },
          { pointer: "/notify", detail: "Push is not set up" },
        ],
      },
      new Response(null, { status: 422 }),
    );
    render(SchemaForm, { schema, value, problem, onsubmit: () => undefined });
    const size = screen.getByRole("textbox", { name: "Size" });
    expect(size.getAttribute("aria-invalid")).toBe("true");
    expect(screen.getByText("Too large for this screen")).toBeTruthy();
    expect(screen.getByText("Push is not set up")).toBeTruthy();
  });

  it("one_of_property_is_read_only_json", () => {
    render(SchemaForm, { schema, value, onsubmit: () => undefined });
    const group = screen.getByRole("group", { name: "Rule" });
    expect(group.querySelector("pre")?.textContent).toContain('"every": "day"');
    expect(group.querySelector("input, [role=combobox]")).toBeNull();
  });

  it("read_only_mode_sends_nothing", async () => {
    const user = userEvent.setup();
    const onsubmit = vi.fn();
    const { container } = render(SchemaForm, {
      schema,
      value,
      onsubmit,
      readonly: true,
    });
    expect(screen.queryByRole("button", { name: "Save" })).toBeNull();
    const name = screen.getByRole<HTMLInputElement>("textbox", {
      name: "Display name",
    });
    expect(name.readOnly || name.disabled).toBe(true);
    container.querySelector("form")?.requestSubmit();
    await user.click(screen.getByRole("switch", { name: "Notifications" }));
    expect(onsubmit).not.toHaveBeenCalled();
  });

  it("axe_clean", async () => {
    const { container } = render(SchemaForm, {
      schema,
      value,
      onsubmit: () => undefined,
    });
    expect(await axeViolations(container)).toEqual([]);
  });
});

describe("SchemaForm edge cases", () => {
  it("accepts_proxied_values", async () => {
    const user = userEvent.setup();
    const onsubmit = vi.fn();
    const proxied = new Proxy(
      { ...value, rule: new Proxy({ every: "day" }, {}) },
      {},
    );
    render(SchemaForm, { schema, value: proxied, onsubmit });
    await user.type(screen.getByRole("textbox", { name: "Display name" }), "!");
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(onsubmit).toHaveBeenCalledWith({ name: "Ada!" });
  });

  it("shows_errors_for_groups_items_and_unknown_pointers", () => {
    const problem = new ProblemError(
      {
        type: "urn:stube:problem:validation",
        title: "Invalid settings",
        errors: [
          { pointer: "/display", detail: "Display is incomplete" },
          { pointer: "/channels/1", detail: "Push is not configured" },
          { pointer: "/legacy", detail: "Legacy key is not allowed" },
        ],
      },
      new Response(null, { status: 422 }),
    );
    render(SchemaForm, { schema, value, problem, onsubmit: () => undefined });
    for (const text of [
      "Display is incomplete",
      "Push is not configured",
      "Legacy key is not allowed",
    ])
      expect(screen.getByText(text)).toBeTruthy();
    const channels = screen.getByRole("group", { name: "Channels" });
    expect(channels.getAttribute("aria-invalid")).toBe("true");
  });

  it("edits_undone_send_nothing", async () => {
    const user = userEvent.setup();
    const onsubmit = vi.fn();
    render(SchemaForm, {
      schema,
      value: { ...value, name: "" },
      onsubmit,
    });
    const name = screen.getByRole("textbox", { name: "Display name" });
    await user.type(name, "x");
    await user.clear(name);
    const push = screen.getByRole("checkbox", { name: "push" });
    await user.click(push);
    await user.click(push);
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(onsubmit).toHaveBeenCalledWith({});
  });

  it("tolerates_odd_names_values_and_enums", () => {
    render(SchemaForm, {
      schema: {
        type: "object",
        properties: {
          constructor: {
            type: "array",
            items: { type: "string", enum: ["a"] },
          },
          channels: {
            type: "array",
            title: "Channels",
            items: { type: "string", enum: ["mail", "push", "mail"] },
          },
        },
      },
      value: { channels: "mail" },
      onsubmit: () => undefined,
    });
    expect(screen.queryAllByRole("checkbox", { checked: true })).toEqual([]);
    expect(screen.getAllByRole("checkbox", { name: "mail" })).toHaveLength(1);
  });

  it("server_errors_are_tied_to_switches", () => {
    const problem = new ProblemError(
      {
        type: "urn:stube:problem:validation",
        title: "Invalid settings",
        errors: [{ pointer: "/notify", detail: "Push is not set up" }],
      },
      new Response(null, { status: 422 }),
    );
    render(SchemaForm, { schema, value, problem, onsubmit: () => undefined });
    const toggle = screen.getByRole("switch", { name: "Notifications" });
    expect(toggle.getAttribute("aria-invalid")).toBe("true");
    const described = toggle.getAttribute("aria-describedby") ?? "";
    expect(document.getElementById(described)?.textContent).toContain(
      "Push is not set up",
    );
  });

  it("number_fields_take_decimal_text_only", async () => {
    const user = userEvent.setup();
    const onsubmit = vi.fn();
    render(SchemaForm, { schema, value, onsubmit });
    const size = screen.getByRole("textbox", { name: "Size" });
    await user.clear(size);
    await user.type(size, "0x3");
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(onsubmit).not.toHaveBeenCalled();
  });
});

describe("mergePatch", () => {
  it("keeps_only_changed_keys_and_nulls_removed_ones", () => {
    expect(
      mergePatch(
        { a: 1, b: { c: 2, d: 3 }, e: [1], f: "x" },
        { a: 1, b: { c: 2, d: 4 }, e: [1, 2] },
      ),
    ).toEqual({ b: { d: 4 }, e: [1, 2], f: null });
  });
});
