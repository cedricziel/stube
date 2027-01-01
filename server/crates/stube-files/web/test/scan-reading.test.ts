import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, expect, it } from "vitest";
import { render } from "@testing-library/svelte";
import { mount } from "./mount.ts";
import ReadScans from "../src/ReadScans.svelte";
import { texts as formal } from "../src/texts/de-formal.ts";
import WithTexts from "./WithTexts.svelte";
import { axeViolations } from "./axe.ts";
import {
  HOME,
  SETTINGS,
  SPACES,
  filesContext,
  folder,
  node,
  problem,
} from "./fixtures.ts";

const SAVE = "PATCH /api/v1/settings/files/household";
const ACCOUNT = { default_view: "list", show_hidden: false, sort: "name" };

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  Reflect.deleteProperty(HTMLElement.prototype, "clientHeight");
  document.body.replaceChildren();
});

function open(role: string, save: unknown = {}) {
  Object.defineProperty(HTMLElement.prototype, "clientHeight", {
    configurable: true,
    get: () => 600,
  });
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route: `/folder/${HOME}`,
    session: { role },
    api: {
      ...SPACES,
      ...folder(node(HOME, ""), []),
      [SETTINGS]: { household: { read_scans: true }, account: ACCOUNT },
      [SAVE]: save,
    },
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  return { ctx };
}

const button = (name: string): HTMLElement | undefined =>
  [
    ...document.body.querySelectorAll<HTMLElement>("button, [role=menuitem]"),
  ].find(
    (found) =>
      (found.getAttribute("aria-label") ?? found.textContent).trim() === name,
  );

async function click(name: string): Promise<void> {
  const target = await waitFor(() => {
    const found = button(name);
    if (!found) throw new Error(`Missing ${name}`);
    return found;
  });
  fireEvent.click(target);
}

async function theSwitch(): Promise<HTMLElement> {
  return waitFor(() => {
    const found = document.body.querySelector<HTMLElement>("[role=switch]");
    if (!found) throw new Error("no switch");
    return found;
  });
}

it.each(["owner", "admin"])(
  "a household %s turns reading off and on",
  async (role) => {
    const saved: unknown[] = [];
    const { ctx } = open(role, async (request: Request) => {
      saved.push(await request.json());
      return Response.json({});
    });
    await click("Upload");
    await click("Read scans");
    const toggle = await theSwitch();
    expect(toggle.getAttribute("aria-checked")).toBe("true");
    const dialog = toggle.closest("dialog") as HTMLElement;
    expect(dialog.textContent.replace(/\s+/g, " ")).toContain(
      "Turning this off erases the words already read",
    );
    expect(await axeViolations(dialog)).toEqual([]);

    fireEvent.click(toggle);
    await waitFor(() => {
      expect(dialog.querySelector("[role=status]")?.textContent).toContain(
        "Reading is off.",
      );
    });
    fireEvent.click(toggle);
    await waitFor(() => {
      expect(dialog.querySelector("[role=status]")?.textContent).toContain(
        "Reading is on.",
      );
    });

    expect(saved).toEqual([{ read_scans: false }, { read_scans: true }]);
    expect(ctx.calls.api.filter((key) => key === SAVE)).toHaveLength(2);
  },
);

it.each(["member", "guest"])("a %s is not offered the switch", async (role) => {
  open(role);
  await click("Upload");
  await waitFor(() => {
    expect(button("File requests")).toBeDefined();
  });

  expect(button("Read scans")).toBeUndefined();
});

it("a refused save puts the switch back and says why", async () => {
  open("admin", () => problem(403, "urn:stube:problem:forbidden", "Forbidden"));
  await click("Upload");
  await click("Read scans");
  const toggle = await theSwitch();

  fireEvent.click(toggle);

  await waitFor(() => {
    expect(toggle.getAttribute("aria-checked")).toBe("true");
    expect(toggle.getAttribute("aria-invalid")).toBe("true");
  });
  const dialog = toggle.closest("dialog") as HTMLElement;
  expect(dialog.textContent).toContain("Forbidden");
  expect(dialog.querySelector("[role=status]")?.textContent).toBe("");
  expect(await axeViolations(dialog)).toEqual([]);
});

it("turns_reading_scans_off_in_german", async () => {
  let answer = (): Response => Response.json({});
  const ctx = filesContext({
    session: { locale: "de-x-formal" },
    api: {
      [SETTINGS]: { household: { read_scans: true }, account: ACCOUNT },
      [SAVE]: () => answer(),
    },
  });
  const ui = render(WithTexts, {
    texts: formal,
    shows: ReadScans as never,
    given: { ctx, onclose: () => undefined },
  });
  const toggle = await ui.findByRole("switch", { name: "Scans lesen" });
  ui.getByText(
    /Wenn Sie das ausschalten, werden die schon gelesenen Wörter gelöscht\./,
  );
  fireEvent.click(toggle);
  await ui.findByText(
    "Das Lesen ist ausgeschaltet. Die schon gelesenen Wörter werden gelöscht.",
  );
  answer = () => {
    throw new TypeError("Connection lost");
  };
  fireEvent.click(toggle);
  await ui.findByText(
    "Nicht gespeichert. Prüfen Sie die Verbindung und versuchen Sie es noch einmal.",
  );
  answer = () => problem(403, "urn:stube:problem:forbidden", "Forbidden");
  await waitFor(() => {
    expect(toggle.getAttribute("aria-checked")).toBe("false");
  });
  fireEvent.click(toggle);
  await ui.findByText("Nicht gespeichert. Der Server meldet: „Forbidden“");
  ui.unmount();
});
