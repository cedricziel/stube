import { describe, expect, it } from "vitest";
import { announcement } from "../src/desktop/announce.ts";
import * as wm from "../src/wm/index.ts";

const files: wm.AppSpec = { app: "files", multi: true };
const title = (id: string) => (id === "a" ? "Files" : "Photos");

function two(): wm.Desktop {
  let d = wm.createDesktop({ width: 1280, height: 800 });
  for (const id of ["a", "b"]) {
    const r = wm.open(d, files, id);
    if (r.outcome === "limit") throw new Error("limit");
    d = r.desktop;
  }
  return d;
}

describe("announcement", () => {
  it("names_open_close_focus_snap_and_restore", () => {
    const d = two();
    expect(announcement(wm.close(d, "b"), d, title)).toBe(
      "Photos window opened",
    );
    expect(announcement(d, wm.close(d, "b"), title)).toBe(
      "Photos window closed",
    );
    expect(announcement(d, wm.focus(d, "a"), title)).toBe(
      "Files window focused",
    );
    const snapped = wm.snap(d, "b", "left");
    expect(announcement(d, snapped, title)).toBe(
      "Photos snapped to the left half",
    );
    expect(announcement(snapped, wm.unsnap(snapped, "b"), title)).toBe(
      "Photos restored",
    );
    expect(
      announcement(d, wm.setArea(d, { width: 900, height: 700 }), title),
    ).toBeNull();
  });
});
