import type { NextConfig } from "next";

const API_ORIGIN = process.env.PLACE_ME_API_ORIGIN ?? "http://127.0.0.1:4000";

/**
 * One catch-all proxy instead of a hand-listed table.
 *
 * The old frontend enumerated every backend path in `rewrites()` and drifted:
 * a route added on the Rust side 404s from Next until someone remembers to add
 * a line. A single `/api/:path*` rule forwards everything and cannot drift.
 *
 * The `/api` prefix is still load-bearing. Next only rewrites after filesystem
 * routes miss, and every page lives under `app/`, so a raw `/opportunities`
 * request would be answered by the page instead of the API. Namespacing keeps
 * every request in a directory no page owns.
 *
 * `destination` is the BARE backend path: Next strips the matched `/api` prefix
 * and forwards the remainder, so a doubled `/api` would ask for a path the
 * backend does not serve.
 */
const nextConfig: NextConfig = {
  async headers() {
    return [
      {
        source: "/(.*)",
        headers: [
          { key: "X-Content-Type-Options", value: "nosniff" },
          { key: "X-Frame-Options", value: "SAMEORIGIN" },
          { key: "Referrer-Policy", value: "same-origin" },
          { key: "Permissions-Policy", value: "camera=(), microphone=(), geolocation=()" },
          { key: "Cross-Origin-Opener-Policy", value: "same-origin" },
          {
            key: "Content-Security-Policy",
            value:
              "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; frame-ancestors 'self'; object-src 'none'; base-uri 'self'; form-action 'self'; worker-src 'self' blob:; child-src 'none'; manifest-src 'self'",
          },
          {
            key: "Strict-Transport-Security",
            value: "max-age=31536000; includeSubDomains; preload",
          },
        ],
      },
    ];
  },

  async rewrites() {
    return [{ source: "/api/:path*", destination: `${API_ORIGIN}/:path*` }];
  },
};

export default nextConfig;
