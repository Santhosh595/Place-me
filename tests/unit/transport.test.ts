import { afterEach, describe, expect, it, vi } from "vitest";

import { ApiError, asList, asPage, describeError, request } from "@/lib/api/transport";

afterEach(() => {
  vi.unstubAllGlobals();
});

function jsonResponse(status: number, body: unknown, statusText = ""): Response {
  return {
    ok: status >= 200 && status < 300,
    status,
    statusText,
    json: async () => body,
  } as Response;
}

describe("API transport", () => {
  it("adds JSON content type for string bodies and preserves caller headers", async () => {
    const fetchMock = vi.fn(async () => jsonResponse(200, { ok: true }));
    vi.stubGlobal("fetch", fetchMock);

    await expect(
      request<{ ok: boolean }>("/thing", {
        method: "POST",
        body: JSON.stringify({ a: 1 }),
        headers: { "x-test": "yes" },
      }),
    ).resolves.toEqual({ ok: true });

    const init = (fetchMock.mock.calls as unknown as [string, RequestInit][])[0]?.[1];
    const headers = init?.headers as Record<string, string>;
    expect(headers["content-type"]).toBe("application/json");
    expect(headers["x-test"]).toBe("yes");
    expect(init.cache).toBe("no-store");
  });

  it("does not force JSON content type for FormData uploads", async () => {
    const fetchMock = vi.fn(async () => jsonResponse(201, { id: "1" }));
    vi.stubGlobal("fetch", fetchMock);

    await request("/upload", { method: "POST", body: new FormData() });

    const init = (fetchMock.mock.calls as unknown as [string, RequestInit][])[0]?.[1];
    expect(init?.headers).toEqual({});
  });

  it("maps successful empty responses to undefined", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async () => jsonResponse(204, null)),
    );

    await expect(request<void>("/empty")).resolves.toBeUndefined();
  });

  it("preserves API error status, message, and code", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async () =>
        jsonResponse(409, {
          error: { message: "sign in first", code: "phone_setup_not_signed_in" },
        }),
      ),
    );

    await expect(request("/secure")).rejects.toMatchObject({
      name: "ApiError",
      status: 409,
      message: "sign in first",
      code: "phone_setup_not_signed_in",
    });
  });

  it("falls back to status text for non-JSON errors", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async () => ({
        ok: false,
        status: 502,
        statusText: "Bad Gateway",
        json: async () => {
          throw new Error("not json");
        },
      })),
    );

    await expect(request("/bad")).rejects.toMatchObject({
      status: 502,
      message: "Bad Gateway",
      code: null,
    });
  });

  it("normalizes network failures to ApiError status 0", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async () => {
        throw new TypeError("offline");
      }),
    );

    await expect(request("/offline")).rejects.toMatchObject({
      name: "ApiError",
      status: 0,
      message: "offline",
    });
  });

  it("accepts supported list envelopes and pages", () => {
    expect(asList([1, 2])).toEqual([1, 2]);
    expect(asList({ items: [1] })).toEqual([1]);
    expect(asList({ data: [2] })).toEqual([2]);
    expect(asList({ rows: [3] })).toEqual([3]);
    expect(asList({ results: [4] })).toEqual([4]);
    expect(asList({ nope: [] })).toEqual([]);
    expect(asList(null)).toEqual([]);

    expect(asPage({ items: ["a"], nextCursor: "n1" })).toEqual({
      items: ["a"],
      nextCursor: "n1",
      hasMore: true,
    });
    expect(asPage({ items: ["a"], hasMore: false })).toEqual({
      items: ["a"],
      nextCursor: null,
      hasMore: false,
    });
  });

  it("formats errors with HTTP status only when present", () => {
    expect(describeError(new ApiError(404, "missing"))).toBe("HTTP 404 · missing");
    expect(describeError(new Error("boom"))).toBe("boom");
  });
});
