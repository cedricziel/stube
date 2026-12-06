import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import {
  buildIcons,
  CUSTOM_DIR,
  LUCIDE_DIR,
  loadIconMap,
  loadIcons,
  noticeErrors,
  normalizeIcon,
  renderIconsDart,
  renderIconsRust,
  renderIconsTs,
  renderSprite,
} from "../src/icons.ts";

const svg = (inner: string, attrs = 'viewBox="0 0 24 24"') =>
  `<svg xmlns="http://www.w3.org/2000/svg" ${attrs}>${inner}</svg>`;

describe("icon registry", () => {
  it("maps_files_to_lucide_folder", () => {
    const { icons, errors } = buildIcons(
      { files: "folder" },
      LUCIDE_DIR,
      CUSTOM_DIR,
    );
    expect(errors).toEqual([]);
    expect(icons.get("files")).toContain('<path d="M20 20a2 2 0 0 0 2-2V8');
  });

  it("unknown_lucide_name_fails", () => {
    const { errors } = buildIcons({ files: "folderz" }, LUCIDE_DIR, CUSTOM_DIR);
    expect(errors).toEqual([
      expect.stringMatching(/^files: Lucide [\d.]+ has no icon "folderz"$/),
    ]);
  });

  it("stroke_width_is_1_75", () => {
    const { icons } = buildIcons({ files: "folder" }, LUCIDE_DIR, CUSTOM_DIR);
    const files = icons.get("files") ?? "";
    expect(files).toContain('stroke-width="1.75"');
    expect(files).toContain('stroke="currentColor"');
    expect(files).toContain('fill="none"');
    expect(files).not.toContain('stroke-width="2"');
    expect(files).not.toContain("class=");
  });

  it("rejects_script_element", () => {
    expect(() => normalizeIcon(svg("<script>alert(1)</script>"), "x")).toThrow(
      "x: <script> is not allowed in an icon",
    );
  });

  it("rejects_onload_attribute", () => {
    expect(() =>
      normalizeIcon(svg('<path onload="alert(1)" d="M0 0"/>'), "x"),
    ).toThrow("x: attribute onload is not allowed in an icon");
  });

  it("rejects_external_href", () => {
    expect(() =>
      normalizeIcon(
        svg('<path href="https://example.com/x.svg#a" d="M0 0"/>'),
        "x",
      ),
    ).toThrow("x: attribute href is not allowed in an icon");
  });

  it("rejects_literal_fill", () => {
    expect(() =>
      normalizeIcon(svg('<path fill="#ff0000" d="M0 0"/>'), "x"),
    ).toThrow('x: fill="#ff0000" is a literal colour; icons use currentColor');
  });

  it("rejects_other_view_box", () => {
    expect(() =>
      normalizeIcon(svg('<path d="M0 0"/>', 'viewBox="0 0 16 16"'), "x"),
    ).toThrow('x: viewBox must be "0 0 24 24"');
  });

  it("custom_icon_takes_part", () => {
    const custom = mkdtempSync(join(tmpdir(), "stube-icons-"));
    try {
      writeFileSync(
        join(custom, "stove.svg"),
        svg('<rect x="4" y="4" width="16" height="16"/>'),
      );
      const { icons, errors } = buildIcons({}, LUCIDE_DIR, custom);
      expect(errors).toEqual([]);
      expect(icons.get("stove")).toContain(
        '<rect x="4" y="4" width="16" height="16"/>',
      );
    } finally {
      rmSync(custom, { recursive: true });
    }
  });

  it("generation_refuses_invalid_icons", () => {
    expect(() => loadIcons({ files: "folderz" })).toThrow(
      /has no icon "folderz"/,
    );
  });

  it("rejects_markup_in_values_and_duplicate_attributes", () => {
    expect(() => normalizeIcon(svg('<path d="M0 0 &amp;"/>'), "x")).toThrow(
      "x: attribute d has a value with < or &",
    );
    expect(() =>
      normalizeIcon(svg('<path fill="none" fill="none"/>'), "x"),
    ).toThrow("x: attribute fill appears twice on <path>");
  });

  it("accepts_any_case_current_color_and_xml_prolog", () => {
    expect(
      normalizeIcon(
        `<?xml version="1.0"?>\n${svg('<circle fill="currentcolor" r="2"/>')}`,
        "x",
      ),
    ).toContain('<circle fill="currentcolor" r="2"/>');
  });

  it("custom_icon_named_like_object_property_is_not_a_duplicate", () => {
    const custom = mkdtempSync(join(tmpdir(), "stube-icons-"));
    try {
      writeFileSync(
        join(custom, "constructor.svg"),
        svg('<rect width="1" height="1"/>'),
      );
      expect(buildIcons({}, LUCIDE_DIR, custom).errors).toEqual([]);
    } finally {
      rmSync(custom, { recursive: true });
    }
  });

  it("committed_icons_and_notices_pass", () => {
    expect(buildIcons(loadIconMap()).errors).toEqual([]);
    expect(noticeErrors()).toEqual([]);
  });

  it("missing_isc_notice_fails", () => {
    expect(noticeErrors(["/nonexistent/LICENSE-lucide.txt"])).toEqual([
      "/nonexistent/LICENSE-lucide.txt: Lucide's ISC notice is missing",
    ]);
  });
});

describe("icon outputs", () => {
  const { icons } = buildIcons(loadIconMap());

  it("sprite_has_symbol_per_file", () => {
    const sprite = renderSprite(icons);
    expect(sprite.match(/<symbol /g)).toHaveLength(icons.size);
    expect(sprite).toContain(
      '<symbol id="icon-files" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75"',
    );
    expect(sprite).not.toMatch(/<symbol[^>]*xmlns/);
  });

  it("icon_names_are_typed", () => {
    const ts = renderIconsTs(icons);
    expect(ts).toContain('  "files",\n');
    expect(ts).toContain("export type IconName = (typeof ICON_NAMES)[number];");
  });

  it("rust_and_dart_list_every_name", () => {
    const rust = renderIconsRust(icons);
    const dart = renderIconsDart(icons);
    for (const name of icons.keys()) {
      expect(rust).toContain(`    "${name}",\n`);
      expect(dart).toContain(`  '${name}': `);
    }
    expect(rust).toContain("fn names_sorted_and_unique()");
  });
});
