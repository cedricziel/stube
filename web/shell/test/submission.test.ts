import { expect, it, vi } from "vitest";
import {
  BusyRequest,
  ClosedRequest,
  FullRequest,
  redeemSubmission,
  RejectedFile,
} from "../src/submission.ts";

const redeemed = {
  access_token: "bearer",
  submission_url:
    "/api/files/v1/submissions/0190aa00-0000-7000-8000-000000000001",
};

it("guest form never fetches children and retries the same file safely", async () => {
  const url = "/api/files/v1/submissions/0190aa00-0000-7000-8000-000000000001";
  const send = vi
    .fn<typeof fetch>()
    .mockResolvedValueOnce(
      Response.json({ access_token: "bearer", submission_url: url }),
    )
    .mockRejectedValueOnce(new Error("offline"))
    .mockResolvedValueOnce(new Response(null, { status: 204 }));
  const submit = await redeemSubmission("secret", send);
  const file = new File(["private"], "a & b.pdf");
  await expect(submit(file)).rejects.toThrow();
  await submit(file);
  expect(send.mock.calls.map(([path]) => path)).toEqual([
    "/api/v1/share-links/redeem",
    url + "?name=a%20%26%20b.pdf",
    url + "?name=a%20%26%20b.pdf",
  ]);
  for (const [, init] of send.mock.calls) {
    expect(init?.credentials).toBe("omit");
    expect(init?.method).toBe("POST");
    expect(init?.redirect).toBe("error");
  }
  const headers = send.mock.calls
    .slice(1)
    .map(([, init]) => new Headers(init?.headers));
  expect(headers[0]?.get("authorization")).toBe("Bearer bearer");
  expect(headers[0]?.get("idempotency-key")).toBeTruthy();
  expect(headers[0]?.get("idempotency-key")).toEqual(
    headers[1]?.get("idempotency-key"),
  );
});

it("does not submit to a viewer link or an external destination", async () => {
  for (const submission_url of [undefined, "https://outside.test/upload"]) {
    await expect(
      redeemSubmission("secret", () =>
        Promise.resolve(
          Response.json({ access_token: "bearer", submission_url }),
        ),
      ),
    ).rejects.toThrow();
  }
});

it("renews a short-lived bearer once and stops on a revoked request", async () => {
  const submission_url =
    "/api/files/v1/submissions/0190aa00-0000-7000-8000-000000000001";
  const send = vi
    .fn<typeof fetch>()
    .mockResolvedValueOnce(
      Response.json({ access_token: "first", submission_url }),
    )
    .mockResolvedValueOnce(new Response(null, { status: 401 }))
    .mockResolvedValueOnce(
      Response.json({ access_token: "new", submission_url }),
    )
    .mockResolvedValueOnce(new Response(null, { status: 204 }))
    .mockResolvedValueOnce(new Response(null, { status: 401 }))
    .mockResolvedValueOnce(new Response(null, { status: 404 }));
  const submit = await redeemSubmission("secret", send);
  await submit(new File(["one"], "form.pdf"));
  const headers = [1, 3].map(
    (i) => new Headers(send.mock.calls[i]?.[1]?.headers),
  );
  expect(headers[1]?.get("authorization")).toBe("Bearer new");
  expect(headers[1]?.get("idempotency-key")).toBe(
    headers[0]?.get("idempotency-key"),
  );
  await expect(submit(new File(["two"], "form.pdf"))).rejects.toBeInstanceOf(
    ClosedRequest,
  );
  expect(send).toHaveBeenCalledTimes(6);
});

it("tells a full request apart from one to try again", async () => {
  const submission_url =
    "/api/files/v1/submissions/0190aa00-0000-7000-8000-000000000001";
  const send = vi
    .fn<typeof fetch>()
    .mockResolvedValueOnce(
      Response.json({ access_token: "bearer", submission_url }),
    )
    .mockResolvedValueOnce(new Response(null, { status: 507 }))
    .mockResolvedValueOnce(new Response(null, { status: 429 }));
  const submit = await redeemSubmission("secret", send);
  await expect(submit(new File(["one"], "a.pdf"))).rejects.toBeInstanceOf(
    FullRequest,
  );
  await expect(submit(new File(["two"], "b.pdf"))).rejects.toBeInstanceOf(
    BusyRequest,
  );
});

it("says how long a busy link wants, and waits for a running retry", async () => {
  const send = vi
    .fn<typeof fetch>()
    .mockResolvedValueOnce(Response.json(redeemed))
    .mockResolvedValueOnce(
      new Response(null, { status: 429, headers: { "retry-after": "7" } }),
    )
    .mockResolvedValueOnce(new Response(null, { status: 409 }))
    .mockResolvedValueOnce(new Response(null, { status: 408 }));
  const submit = await redeemSubmission("secret", send);
  const file = new File(["one"], "a.pdf");
  await expect(submit(file)).rejects.toMatchObject({ retryAfter: 7 });
  await expect(submit(file)).rejects.toBeInstanceOf(BusyRequest);
  const broken = await submit(file).catch((error: unknown) => error);
  expect(broken).not.toBeInstanceOf(BusyRequest);
  expect(broken).not.toBeInstanceOf(RejectedFile);
});

it("redeems again before a large upload would start with an old bearer", async () => {
  vi.useFakeTimers();
  try {
    const send = vi
      .fn<typeof fetch>()
      .mockImplementation((path) =>
        Promise.resolve(
          (path as string).endsWith("/redeem")
            ? Response.json(redeemed)
            : new Response(null, { status: 204 }),
        ),
      );
    const submit = await redeemSubmission("secret", send);
    await submit(new File(["one"], "a.pdf"));
    vi.advanceTimersByTime(9 * 60_000);
    await submit(new File(["two"], "b.pdf"));
    expect(
      send.mock.calls.filter(([path]) => (path as string).endsWith("/redeem")),
    ).toHaveLength(2);
  } finally {
    vi.useRealTimers();
  }
});
