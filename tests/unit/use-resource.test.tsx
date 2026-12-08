import { act, renderHook, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { ApiError } from "@/lib/api";
import { useResource } from "@/lib/use-resource";

describe("useResource", () => {
  it("starts loading and publishes loaded data", async () => {
    const load = vi.fn(async () => "ready");
    const { result } = renderHook(() => useResource(load));

    expect(result.current).toMatchObject({ data: null, error: null, loading: true });
    await waitFor(() => expect(result.current.loading).toBe(false));
    expect(load).toHaveBeenCalledTimes(1);
    expect(result.current).toMatchObject({ data: "ready", error: null, loading: false });
  });

  it("retains ApiError status on failure", async () => {
    const failure = new ApiError(409, "not configured", "not_ready");
    const { result } = renderHook(() =>
      useResource(async () => {
        throw failure;
      }),
    );

    await waitFor(() => expect(result.current.loading).toBe(false));
    expect(result.current.data).toBeNull();
    expect(result.current.error).toBe(failure);
    expect(result.current.error?.status).toBe(409);
    expect(result.current.error?.code).toBe("not_ready");
  });

  it("wraps unknown failures as status 0 ApiError", async () => {
    const { result } = renderHook(() =>
      useResource(async () => {
        throw "broken";
      }),
    );

    await waitFor(() => expect(result.current.loading).toBe(false));
    expect(result.current.error).toBeInstanceOf(ApiError);
    expect(result.current.error?.status).toBe(0);
    expect(result.current.error?.message).toBe("broken");
  });

  it("reloads only the latest load and ignores stale completions", async () => {
    let resolveFirst!: (value: string) => void;
    let resolveSecond!: (value: string) => void;
    const first = new Promise<string>((resolve) => (resolveFirst = resolve));
    const second = new Promise<string>((resolve) => (resolveSecond = resolve));
    const load = vi
      .fn()
      .mockImplementationOnce(() => first)
      .mockImplementationOnce(() => second);

    const { result } = renderHook(() => useResource(load));
    await act(async () => result.current.reload());

    await act(async () => {
      resolveSecond("second");
      await second;
    });
    expect(result.current.data).toBe("second");

    await act(async () => {
      resolveFirst("first");
      await first;
    });
    expect(result.current.data).toBe("second");
  });
});
