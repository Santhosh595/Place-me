import { afterEach, describe, expect, it, vi } from "vitest";
import { proxyHeaders, runtimeApiDestination } from "@/middleware";

afterEach(() => vi.unstubAllEnvs());

describe("API proxy bearer header", () => {
  it("attaches the configured key to the upstream request", () => {
    const headers = proxyHeaders(new Headers({ accept: "application/json" }), "local-secret");
    expect(headers.get("authorization")).toBe("Bearer local-secret");
    expect(headers.get("accept")).toBe("application/json");
  });

  it("leaves the request alone when no key is configured", () => {
    const headers = proxyHeaders(new Headers({ accept: "application/json" }), undefined);
    expect(headers.has("authorization")).toBe(false);
    expect(headers.get("accept")).toBe("application/json");
  });

  it("reads the key from the server environment only", () => {
    vi.stubEnv("API_KEY", "from-env");
    expect(process.env.API_KEY).toBe("from-env");
    expect(proxyHeaders(new Headers(), process.env.API_KEY).get("authorization")).toBe(
      "Bearer from-env",
    );
  });
});

describe("runtime API origin (prebuilt frontend)", () => {
  const req = (path: string) => new URL(`http://127.0.0.1:3000${path}`);

  it("rewrites /api/* to the runtime origin with the prefix stripped", () => {
    expect(runtimeApiDestination(req("/api/opportunities?x=1"), "http://127.0.0.1:4100")?.href).toBe(
      "http://127.0.0.1:4100/opportunities?x=1",
    );
    expect(runtimeApiDestination(req("/api/health"), "http://127.0.0.1:4100/")?.href).toBe(
      "http://127.0.0.1:4100/health",
    );
  });

  it("falls back to the build-time rewrite when the env var is unset or invalid", () => {
    expect(runtimeApiDestination(req("/api/health"), undefined)).toBeNull();
    expect(runtimeApiDestination(req("/api/health"), "")).toBeNull();
    expect(runtimeApiDestination(req("/api/health"), "not a url")).toBeNull();
    expect(runtimeApiDestination(req("/api/health"), "ftp://127.0.0.1:4000")).toBeNull();
  });
});
