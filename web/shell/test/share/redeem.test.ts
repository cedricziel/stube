import { afterEach, beforeEach, expect, it, vi } from "vitest";
import {
  BusyRequest,
  ClosedRequest,
  type Grant,
  LinkSession,
  PasswordRequired,
  redeem,
} from "../../src/share/redeem.ts";

const grant = (token: string): Grant => ({
  access_token: token,
  expires_in: 600,
  object: "stube:files:folder:0190aa00-0000-7000-8000-000000000001",
  role: "viewer",
});

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

it("redeems without cookies and tells the answers apart", async () => {
  const send = vi
    .fn<typeof fetch>()
    .mockResolvedValueOnce(Response.json(grant("first")))
    .mockResolvedValueOnce(new Response(null, { status: 401 }))
    .mockResolvedValueOnce(new Response(null, { status: 404 }))
    .mockResolvedValueOnce(
      new Response(null, { status: 429, headers: { "retry-after": "600" } }),
    );
  await expect(redeem("secret", send)).resolves.toEqual(grant("first"));
  expect(send.mock.calls[0]?.[1]).toMatchObject({
    credentials: "omit",
    referrerPolicy: "no-referrer",
    redirect: "error",
  });
  await expect(redeem("secret", send)).rejects.toBeInstanceOf(PasswordRequired);
  await expect(redeem("secret", send)).rejects.toBeInstanceOf(ClosedRequest);
  await expect(redeem("secret", send)).rejects.toEqual(new BusyRequest(600));
});

it("refuses an answer that names no object", async () => {
  const answer = { ...grant("x"), object: "stube:files:folder:../../secret" };
  await expect(
    redeem("secret", () => Promise.resolve(Response.json(answer))),
  ).rejects.toBeInstanceOf(ClosedRequest);
});

it("renews_before_expiry", async () => {
  const again = vi.fn(() => Promise.resolve(grant("second")));
  const lost = vi.fn();
  const link = new LinkSession(grant("first"), again, lost);
  await vi.advanceTimersByTimeAsync(539_000);
  expect(again).not.toHaveBeenCalled();
  await vi.advanceTimersByTimeAsync(1_000);
  await expect(link.token()).resolves.toBe("second");
  expect(again).toHaveBeenCalledTimes(1);
  expect(lost).not.toHaveBeenCalled();
});

it("failed_renewal_unmounts", async () => {
  const lost = vi.fn();
  new LinkSession(
    grant("first"),
    () => Promise.reject(new ClosedRequest()),
    lost,
  );
  await vi.advanceTimersByTimeAsync(540_000);
  expect(lost).toHaveBeenCalledTimes(1);
});

/** A phone that lost its connection for a moment keeps what it shows. */
it("tries a renewal again while the token still works", async () => {
  const again = vi
    .fn<() => Promise<Grant>>()
    .mockRejectedValueOnce(new TypeError("offline"))
    .mockResolvedValue(grant("second"));
  const lost = vi.fn();
  const link = new LinkSession(grant("first"), again, lost);
  await vi.advanceTimersByTimeAsync(551_000);
  await expect(link.token()).resolves.toBe("second");
  expect(lost).not.toHaveBeenCalled();
});

it("gives up once the token has run out", async () => {
  const lost = vi.fn();
  new LinkSession(
    grant("first"),
    () => Promise.reject(new TypeError("offline")),
    lost,
  );
  await vi.advanceTimersByTimeAsync(700_000);
  expect(lost).toHaveBeenCalledTimes(1);
});

/** A sleeping phone runs no timers; the next request notices. */
it("renews before a request when the timer did not run", async () => {
  const again = vi.fn(() => Promise.resolve(grant("second")));
  const link = new LinkSession(grant("first"), again, vi.fn());
  vi.setSystemTime(Date.now() + 3_600_000);
  await expect(link.token()).resolves.toBe("second");
  link.stop();
});

it("a refused request renews at once and finds a withdrawn link", async () => {
  const again = vi.fn(() => Promise.reject(new ClosedRequest()));
  const lost = vi.fn();
  const link = new LinkSession(grant("first"), again, lost);
  await link.refused();
  expect(lost).toHaveBeenCalledTimes(1);
});

it("requests refused one after another redeem once", async () => {
  const again = vi.fn(() => Promise.resolve(grant("second")));
  const link = new LinkSession(grant("first"), again, vi.fn());
  await link.refused();
  await link.refused();
  expect(again).toHaveBeenCalledTimes(1);
  link.stop();
});
