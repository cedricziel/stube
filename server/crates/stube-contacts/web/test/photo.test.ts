import { cleanup, fireEvent, waitFor } from "@testing-library/svelte";
import { afterEach, expect, test } from "vitest";
import { ada, Fake, person, problem, shop, show, sound } from "./fake.ts";

afterEach(() => {
  cleanup();
  document.body.replaceChildren();
});

/** A picture in one colour, see-through in its right half. */
async function drawing(width: number, height: number) {
  const canvas = document.createElement("canvas");
  Object.assign(canvas, { width, height });
  const pen = canvas.getContext("2d");
  if (!pen) throw new Error("no canvas");
  pen.fillStyle = "#336699";
  pen.fillRect(0, 0, width / 2, height);
  return new Promise<Blob>((resolve, reject) => {
    canvas.toBlob((blob) => {
      if (blob) resolve(blob);
      else reject(new Error("no picture"));
    });
  });
}
/** The size of a sent picture, and a colour near its right edge. */
async function sentPicture(body: unknown) {
  const { photo } = body as { photo: string };
  const answer = await fetch("data:image/jpeg;base64," + photo);
  const picture = await createImageBitmap(await answer.blob());
  const { width, height } = picture;
  const canvas = document.createElement("canvas");
  Object.assign(canvas, { width, height });
  const pen = canvas.getContext("2d");
  pen?.drawImage(picture, 0, 0);
  const edge = [...(pen?.getImageData(width - 2, 2, 1, 1).data ?? [])];
  return { width, height, edge };
}

async function open(name: RegExp) {
  const fake = new Fake({ "ada.vcf": ada, "shop.vcf": shop });
  const shown = show(fake);
  await shown.choose(name);
  await shown.press("Edit");
  await shown.view.findByRole("form");
  return {
    fake,
    ...shown,
    pick: async (content: Blob | string) =>
      fireEvent.change(shown.view.getByLabelText("Photo file"), {
        target: { files: [new File([content], "me.jpg")] },
      }),
    picture: () => shown.container.querySelector("form img"),
  };
}

test("scales a chosen picture", async () => {
  const { fake, container, view, press, pick, picture } =
    await open(/Corner shop/);
  expect(picture()).toBeNull();
  await pick(await drawing(2000, 1500));
  await view.findByRole("button", { name: "Change photo" });
  expect(picture()?.getAttribute("src")).toMatch(/^data:image\/jpeg/);
  await sound(container);
  await press("Save");
  await view.findByRole("article");
  const white = [255, 255, 255, 255];
  const body = fake.sent("PATCH")[0]?.body;
  expect(Object.keys(body as object)).toEqual(["photo"]);
  expect(await sentPicture(body)).toEqual({
    width: 512,
    height: 384,
    edge: white,
  });
  expect(fake.cards.get("shop.vcf")?.contact.has_photo).toBe(true);
  // A small one is not made larger.
  await press("Edit");
  await pick(await drawing(40, 30));
  await waitFor(() => {
    expect(picture()?.getAttribute("src")).toMatch(/^data:image\/jpeg/);
  });
  await press("Save");
  await view.findByRole("article");
  expect(await sentPicture(fake.sent("PATCH")[1]?.body)).toMatchObject({
    width: 40,
    height: 30,
  });
});

test("removes a photo and says when a file is no picture", async () => {
  const { fake, view, press, pick, picture } = await open(/Ada Example/);
  const saved = picture()?.getAttribute("src");
  expect(saved).toContain("/photo?revision=");
  await pick("a letter");
  expect((await view.findByRole("alert")).textContent).toContain(
    "cannot be shown as a picture",
  );
  expect(picture()?.getAttribute("src")).toBe(saved);
  await press("Remove photo");
  expect(picture()).toBeNull();
  expect(document.activeElement?.textContent).toContain("Choose photo");
  await press("Save");
  await view.findByRole("article");
  expect(fake.sent("PATCH")[0]?.body).toEqual({ photo: "" });
});

test("a chosen picture survives a newer version and asks before it is lost", async () => {
  const { fake, view, press, pick, picture } = await open(/Corner shop/);
  await pick(await drawing(600, 600));
  await view.findByRole("button", { name: "Change photo" });
  fake.put("shop.vcf", person({ name: "Corner shop", notes: "Closed Monday" }));
  await press("Save");
  expect((await view.findByRole("alert")).textContent).toContain(
    "A new picture",
  );
  expect(picture()?.getAttribute("src")).toMatch(/^data:image\/jpeg/);
  fake.next.push(() => problem(413, "Too large"));
  await press("Save");
  await view.findByText(/Shorten the notes or remove the photo/);
  const leave = new Event("beforeunload", { cancelable: true });
  window.dispatchEvent(leave);
  expect(leave.defaultPrevented).toBe(true);
  await press("Save");
  await view.findByRole("article");
  expect(fake.cards.get("shop.vcf")?.contact).toMatchObject({
    notes: "Closed Monday",
    has_photo: true,
  });
});
