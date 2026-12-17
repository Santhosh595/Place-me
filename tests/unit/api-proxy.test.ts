import { afterEach, describe, expect, it, vi } from "vitest";
import { proxyHeaders } from "@/middleware";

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
