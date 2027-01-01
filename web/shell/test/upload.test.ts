import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { uploadWithProgress } from "../src/upload.ts";

/** An upload as a browser runs it: `timeout` may change on the way and counts from the start. */
class Request {
  static last: Request;
  upload: { onprogress?: (at: { loaded: number; total: number }) => void } = {};
  timeout = 0;
  status = 0;
  responseText = "";
  retry: string | null = null;
  onloadend?: () => void;
  #start = 0;
  #over = false;
  constructor() {
    Request.last = this;
  }
  open() {
    return undefined;
  }
  setRequestHeader() {
    return undefined;
  }
  getResponseHeader() {
    return this.retry;
  }
  send() {
    this.#start = Date.now();
    const look = setInterval(() => {
      if (this.timeout && Date.now() - this.#start >= this.timeout) this.end(0);
      if (this.#over) clearInterval(look);
    }, 1000);
  }
  end(status: number) {
    if (this.#over) return;
    this.#over = true;
    this.status = status;
    this.onloadend?.();
  }
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal("XMLHttpRequest", Request);
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

function start() {
  const seen: number[] = [];
  let outcome = "under way";
  void uploadWithProgress(
    "/x",
    { headers: {}, body: new File(["a"], "a.jpg") },
    (loaded) => seen.push(loaded),
  ).then(
    (answer) =>
      (outcome = `${String(answer.status)} ${answer.headers.get("retry-after") ?? ""}`),
    () => (outcome = "lost"),
  );
  const request = Request.last;
  return {
    request,
    seen,
    moved: (loaded: number) =>
      request.upload.onprogress?.({ loaded, total: 100 }),
    after: async (seconds: number) => {
      await vi.advanceTimersByTimeAsync(seconds * 1000);
      return outcome;
    },
  };
}

it("a file that stands still for a minute is lost, however far it came", async () => {
  const silent = start();
  expect(await silent.after(58)).toBe("under way");
  expect(await silent.after(3)).toBe("lost");

  const slow = start();
  for (let loaded = 10; loaded < 100; loaded += 10) {
    expect(await slow.after(50)).toBe("under way");
    slow.moved(loaded);
  }
  expect(slow.seen).toEqual([10, 20, 30, 40, 50, 60, 70, 80, 90]);
  expect(await slow.after(58)).toBe("under way");
  expect(await slow.after(3)).toBe("lost");
});

it("storing a file whose bytes have all left may take ten minutes", async () => {
  const stored = start();
  stored.moved(100);
  expect(await stored.after(590)).toBe("under way");
  stored.request.end(204);
  expect(await stored.after(0)).toBe("204 ");

  const hanging = start();
  await hanging.after(30);
  hanging.moved(100);
  expect(await hanging.after(598)).toBe("under way");
  expect(await hanging.after(3)).toBe("lost");
});

it("hands on when a busy link takes the next try", async () => {
  const busy = start();
  busy.request.retry = "15";
  busy.request.end(409);
  expect(await busy.after(0)).toBe("409 15");
});
