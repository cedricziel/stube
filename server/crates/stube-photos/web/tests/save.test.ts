import { describe, expect, it } from "vitest";
import { clipName, filenameFrom } from "../src/save.ts";

describe("filenameFrom", () => {
  const fallback = "00000000-0000-7000-8000-000000000001";

  it("prefers_the_utf8_filename_star", () => {
    expect(
      filenameFrom(
        `attachment; filename="fallback.jpg"; filename*=UTF-8''Caf%C3%A9.jpg`,
        fallback,
      ),
    ).toBe("Café.jpg");
    expect(
      filenameFrom(`attachment; filename*=utf-8'en'a%20b.jpg`, fallback),
    ).toBe("a b.jpg");
  });

  it("reads_quoted_and_bare_filenames", () => {
    expect(filenameFrom('inline; filename="IMG 1.jpg"', fallback)).toBe(
      "IMG 1.jpg",
    );
    expect(filenameFrom("attachment; filename=plain.jpg", fallback)).toBe(
      "plain.jpg",
    );
    expect(filenameFrom('attachment; filename="a\\"b.jpg"', fallback)).toBe(
      'a"b.jpg',
    );
  });

  it("strips_path_separators_and_controls", () => {
    expect(
      filenameFrom('attachment; filename="../../etc/passwd"', fallback),
    ).toBe("....etcpasswd");
    expect(
      filenameFrom(`attachment; filename*=UTF-8''a%5Cb%2Fc.jpg`, fallback),
    ).toBe("abc.jpg");
    expect(
      filenameFrom(`attachment; filename*=UTF-8''a%00b%0A.jpg`, fallback),
    ).toBe("ab.jpg");
  });

  it("falls_back_when_missing_or_unusable", () => {
    expect(filenameFrom(null, fallback)).toBe(fallback);
    expect(filenameFrom("attachment", fallback)).toBe(fallback);
    expect(filenameFrom('attachment; filename=""', fallback)).toBe(fallback);
    expect(filenameFrom('attachment; filename=".."', fallback)).toBe(fallback);
    expect(
      filenameFrom(`attachment; filename*=UTF-8''%E0%A4%A`, fallback),
    ).toBe(fallback);
    expect(
      filenameFrom(
        `attachment; filename*=ISO-8859-1''x.jpg; filename="y.jpg"`,
        fallback,
      ),
    ).toBe("y.jpg");
  });
});

describe("clipName", () => {
  it("names_the_clip_after_its_still_with_the_extension_of_its_type", () => {
    expect(clipName("IMG_0100.heic", "video/quicktime")).toBe("IMG_0100.mov");
    expect(clipName("IMG_0100.heic", "video/mp4; codecs=avc1")).toBe(
      "IMG_0100.mp4",
    );
    expect(clipName("IMG_0100.heic", null)).toBe("IMG_0100.mov");
    expect(clipName("a.b.jpg", "video/quicktime")).toBe("a.b.mov");
    expect(clipName("noextension", "video/quicktime")).toBe("noextension.mov");
    expect(clipName(".hidden", "video/mp4")).toBe(".hidden.mp4");
  });
});
