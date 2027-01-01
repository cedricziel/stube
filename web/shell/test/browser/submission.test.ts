import { mount, unmount } from "svelte";
import { expect, it, vi } from "vitest";
import GuestPage from "../../src/GuestPage.svelte";

type Send = (
  path: string,
  init: RequestInit,
  progress: (loaded: number) => void,
) => Response | Promise<Response>;

/** Stands in for the network: the page redeems with `fetch` and uploads with XHR. */
function network(send: Send) {
  vi.stubGlobal("fetch", (path: string, init: RequestInit) =>
    Promise.resolve(send(path, init, () => undefined)),
  );
  vi.stubGlobal(
    "XMLHttpRequest",
    class {
      upload: {
        onprogress?: (event: { loaded: number; total: number }) => void;
      } = {};
      status = 0;
      responseText = "";
      onloadend?: () => void;
      #url = "";
      #headers: Record<string, string> = {};
      #answer?: Response;
      open(_method: string, url: string) {
        this.#url = url;
      }
      setRequestHeader(name: string, value: string) {
        this.#headers[name] = value;
      }
      getResponseHeader(name: string) {
        return this.#answer?.headers.get(name) ?? null;
      }
      send(body: File) {
        void Promise.resolve(
          send(
            this.#url,
            { method: "POST", headers: this.#headers, body },
            (loaded) => this.upload.onprogress?.({ loaded, total: body.size }),
          ),
        ).then(
          async (answer) => {
            this.#answer = answer;
            this.status = answer.status;
            this.responseText = await answer.text();
            this.onloadend?.();
          },
          () => this.onloadend?.(),
        );
      }
    },
  );
}

it("switching requests discards the previous file and credential", async () => {
  const calls: string[] = [];
  const send = async (path: string, init: RequestInit) => {
    calls.push(path);
    if (path.endsWith("/redeem")) {
      const { token, password } = (await new Response(init.body).json()) as {
        token: string;
        password?: string;
      };
      if (token === "second" && !password)
        return new Response(null, { status: 401 });
      return Response.json({
        access_token: token,
        submission_url:
          "/api/files/v1/submissions/0190aa00-0000-7000-8000-00000000000" +
          (token === "first" ? "1" : "2"),
      });
    }
    expect(new Headers(init.headers).get("authorization")).toBe(
      "Bearer second",
    );
    return new Response(null, { status: 204 });
  };
  network(send);
  const target = document.createElement("div");
  document.body.append(target);
  const view = mount(GuestPage, { target, props: { initial: "first" } });
  function choose() {
    const input = target.querySelector<HTMLInputElement>("input[type=file]");
    if (!input) throw new Error("Missing file input");
    const data = new DataTransfer();
    data.items.add(new File(["private"], "a.pdf"));
    input.files = data.files;
    input.dispatchEvent(new Event("change", { bubbles: true }));
  }
  try {
    await vi.waitFor(() => {
      expect(target.querySelector("input[type=file]")).toBeTruthy();
    });
    choose();
    location.hash = "second";
    await vi.waitFor(() => {
      expect(target.querySelector("input[type=password]")).toBeTruthy();
    });
    expect(location.hash).toBe("");
    const password = target.querySelector<HTMLInputElement>(
      "input[type=password]",
    );
    if (!password) throw new Error("Missing password input");
    password.value = "test";
    password.dispatchEvent(new Event("input", { bubbles: true }));
    target.querySelector("form")?.requestSubmit();
    await vi.waitFor(() => {
      expect(target.querySelector("input[type=file]")).toBeTruthy();
    });
    // Nothing chosen for the first request is offered to the second.
    expect(target.textContent).not.toContain("a.pdf");
    choose();
    await press(target, "Send 1 file");
    await vi.waitFor(() => {
      expect(target.textContent).toContain("Done, thank you");
    });
    expect(calls).toEqual([
      ...Array<string>(3).fill("/api/v1/share-links/redeem"),
      "/api/files/v1/submissions/0190aa00-0000-7000-8000-000000000002?name=a.pdf",
    ]);
  } finally {
    vi.unstubAllGlobals();
    await unmount(view);
    target.remove();
  }
});

const redeemed = {
  access_token: "bearer",
  submission_url:
    "/api/files/v1/submissions/0190aa00-0000-7000-8000-000000000001",
};

/** The page over `send`, taken down after `check`. */
async function withPage(
  send: Send,
  check: (target: HTMLElement) => Promise<void>,
) {
  network(send);
  const target = document.createElement("div");
  document.body.append(target);
  const view = mount(GuestPage, { target, props: { initial: "secret" } });
  try {
    await check(target);
  } finally {
    vi.unstubAllGlobals();
    await unmount(view);
    target.remove();
  }
}

async function press(target: HTMLElement, name: string) {
  await vi.waitFor(() => {
    const button = [...target.querySelectorAll("button")].find(
      (found) => found.textContent.trim() === name,
    );
    if (!button) throw new Error(`No button ${name}`);
    button.click();
  });
}

async function pick(target: HTMLElement, ...files: File[]) {
  const input = await vi.waitFor(() => {
    const found = target.querySelector<HTMLInputElement>("input[type=file]");
    if (!found) throw new Error("Missing file input");
    return found;
  });
  const data = new DataTransfer();
  for (const file of files) data.items.add(file);
  input.files = data.files;
  input.dispatchEvent(new Event("change", { bubbles: true }));
}

const says = (target: HTMLElement, words: string, timeout = 1_000) =>
  vi.waitFor(
    () => {
      expect(target.textContent.replace(/\s+/g, " ")).toContain(words);
    },
    { timeout },
  );

it("a guest sends several files and can add more", async () => {
  const uploads: string[] = [];
  await withPage(
    (path) => {
      if (path.endsWith("/redeem")) return Response.json(redeemed);
      uploads.push(path.slice(path.indexOf("?")));
      return new Response(null, { status: 204 });
    },
    async (target) => {
      await says(target, "You can add photos and files here.");
      await pick(
        target,
        new File(["a"], "cake.jpg"),
        new File([new Uint8Array(100 * 1048576 + 1)], "film.mp4"),
        new File(["b"], "hats.jpg"),
      );
      await says(target, "film.mp4 is larger than 100 MB and won't be sent.");
      await press(target, "Send 2 files");
      await says(target, "Done, thank you. 2 files arrived.");
      await says(target, "film.mp4 is larger than 100 MB and was not sent.");
      expect(uploads).toEqual(["?name=cake.jpg", "?name=hats.jpg"]);
      await press(target, "Add more");
      await says(target, "Choose photos or files");
    },
  );
});

it("an upload link speaks German in a German browser", async () => {
  const language = vi
    .spyOn(navigator, "language", "get")
    .mockReturnValue("de-DE");
  const film = () =>
    new File([new Uint8Array(100 * 1048576 + 1)], "Urlaubsfilm.mov");
  let uploads = 0;
  try {
    await withPage(
      (path) => {
        if (path.endsWith("/redeem")) return Response.json(redeemed);
        uploads += 1;
        if (uploads === 1) throw new Error("offline");
        if (uploads === 2) return new Response(null, { status: 422 });
        return new Response(null, { status: uploads === 5 ? 507 : 204 });
      },
      async (target) => {
        await says(target, "Hier kannst du Fotos und Dateien hinzufügen.");
        await says(target, "Jede Datei darf bis zu 100 MB groß sein.");
        expect(document.documentElement.lang).toBe("de");
        await pick(target, new File(["a"], "Kuchen.jpg"), film());
        await says(target, "„Urlaubsfilm.mov“ ist größer als 100 MB und wird");
        await press(target, "1 Datei senden");
        await says(target, "Die Verbindung ist abgebrochen.");
        await press(target, "1 Datei senden");
        await says(target, "„Kuchen.jpg“ wurde nicht angenommen.");
        await pick(
          target,
          new File(["a"], "Hut.jpg"),
          new File(["b"], "Ball.jpg"),
          film(),
        );
        await press(target, "2 Dateien senden");
        await says(target, "Fertig, danke. 2 Dateien sind angekommen.");
        await says(target, "und wurde nicht gesendet.");
        await press(target, "Weitere hinzufügen");
        await pick(target, new File(["a"], "Rest.jpg"));
        await press(target, "1 Datei senden");
        await says(target, "Für diese Dateien ist kein Platz mehr.");
        expect(target.textContent).not.toMatch(/file|send |choose|space/i);
      },
    );
  } finally {
    language.mockRestore();
    document.documentElement.lang = "en";
  }
});

it.each([
  ["en-US", "Send 3 files", "2 files arrived before that.", "Send 1 file"],
  ["de-DE", "3 Dateien senden", "2 Dateien sind vorher", "1 Datei senden"],
])("says in %s what arrived before the connection was lost", async (...row) => {
  const [locale, all, before, rest] = row;
  const language = vi
    .spyOn(navigator, "language", "get")
    .mockReturnValue(locale);
  let uploads = 0;
  try {
    await withPage(
      (path) => {
        if (path.endsWith("/redeem")) return Response.json(redeemed);
        uploads += 1;
        if (uploads === 3) throw new Error("offline");
        return new Response(null, { status: 204 });
      },
      async (target) => {
        const files = ["a.jpg", "b.jpg", "c.jpg"];
        await pick(target, ...files.map((name) => new File(["a"], name)));
        await press(target, all);
        await says(target, before);
        expect(document.activeElement?.textContent).toMatch(/lost|abgebrochen/);
        await press(target, rest);
        await says(target, locale === "en-US" ? "3 files" : "3 Dateien");
        expect(target.textContent).not.toMatch(/before that|vorher/);
      },
    );
  } finally {
    language.mockRestore();
    document.documentElement.lang = "en";
  }
});

it("says there is no space without saying whose or how much", async () => {
  await withPage(
    (path) =>
      path.endsWith("/redeem")
        ? Response.json(redeemed)
        : new Response(null, { status: 507 }),
    async (target) => {
      await pick(target, new File(["a"], "cake.jpg"));
      await press(target, "Send 1 file");
      await says(
        target,
        "There is no space left for this upload. Tell the person who sent you the link.",
      );
    },
  );
});

it.each([
  [404, "ask the person who sent it for a new one."],
  [429, "Too many tries. Wait a few minutes, then try again."],
])("says what to do when opening answers %i", async (status, words) => {
  await withPage(
    () => new Response(null, { status }),
    async (target) => {
      await says(target, words);
    },
  );
});

const busy = (seconds: string) =>
  new Response(null, { status: 429, headers: { "retry-after": seconds } });
const stored = () => new Response(null, { status: 204 });

it("waits out a busy link and carries on by itself", async () => {
  let uploads = 0;
  await withPage(
    (path) => {
      if (path.endsWith("/redeem")) return Response.json(redeemed);
      uploads += 1;
      return uploads === 1 ? busy("1") : stored();
    },
    async (target) => {
      await pick(target, new File(["a"], "cake.jpg"));
      await press(target, "Send 1 file");
      await says(target, "Continuing in a moment…");
      // The server asked for a second, which a wait of a second can miss.
      await says(target, "Done, thank you. 1 file arrived.", 5_000);
      expect(uploads).toBe(2);
    },
  );
});

it("asks the guest only after several waits", async () => {
  let uploads = 0;
  await withPage(
    (path) => {
      if (path.endsWith("/redeem")) return Response.json(redeemed);
      uploads += 1;
      return busy("0");
    },
    async (target) => {
      await pick(target, new File(["a"], "cake.jpg"));
      await press(target, "Send 1 file");
      await says(target, "Wait a minute, then press Send again.");
      expect(uploads).toBe(6);
    },
  );
});

it("moves progress within a file, guards leaving and keeps focus", async () => {
  let halfway: (() => void) | undefined;
  let finish: ((answer: Response) => void) | undefined;
  await withPage(
    (path, _init, progress) => {
      if (path.endsWith("/redeem")) return Response.json(redeemed);
      halfway = () => {
        progress(2);
      };
      return new Promise<Response>((resolve) => (finish = resolve));
    },
    async (target) => {
      const leaving = () => {
        const event = new Event("beforeunload", { cancelable: true });
        window.dispatchEvent(event);
        return event.defaultPrevented;
      };
      await pick(target, new File(["abcd"], "cake.jpg"));
      expect(leaving()).toBe(false);
      await press(target, "Send 1 file");
      await says(target, "Sending 1 of 1…");
      expect(document.activeElement?.textContent).toContain("Sending 1 of 1");
      expect(leaving()).toBe(true);
      halfway?.();
      await vi.waitFor(() => {
        const bar = target.querySelector("[role=progressbar]");
        expect(bar?.getAttribute("aria-valuenow")).toBe("50");
      });
      finish?.(stored());
      await says(target, "Done, thank you.");
      expect(document.activeElement?.textContent).toContain("Done, thank you");
      expect(leaving()).toBe(false);
    },
  );
});

it("keeps the files and says so when storage is not available", async () => {
  let uploads = 0;
  await withPage(
    (path) => {
      if (path.endsWith("/redeem")) return Response.json(redeemed);
      uploads += 1;
      return uploads === 1
        ? Response.json(
            { type: "urn:stube:problem:blobs:storage-unavailable" },
            { status: 503, headers: { "retry-after": "60" } },
          )
        : stored();
    },
    async (target) => {
      await pick(target, new File(["a"], "cake.jpg"));
      await press(target, "Send 1 file");
      await says(
        target,
        "Storage is not available right now. Try again later.",
      );
      await press(target, "Send 1 file");
      await says(target, "Done, thank you. 1 file arrived.");
    },
  );
});
