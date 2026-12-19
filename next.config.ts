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
 *
 * This build-time rewrite is the fallback. When `PLACE_ME_API_ORIGIN` is set
 * in the server environment at start time, middleware.ts rewrites `/api/*`
 * to that origin per request (`runtimeApiDestination`), which wins over this
 * table — so one prebuilt frontend bundle can be shipped and pointed at any
 * backend port without rebuilding. See middleware.ts.
 */
const nextConfig: NextConfig = {
  // Standalone output (.next/standalone) is the prebuilt frontend bundle
  // shipped as a release asset: a traced, self-contained server tree that
  // runs with `node server.js` and writes no build cache. `next build` +
  // `next start` from a source checkout keep working unchanged; the bundle
  // is what install.sh/install.ps1 download instead of running npm ci +
  // npm run build. Static assets and public/ are copied into the
  // standalone tree by the release workflow before tarballing.
  output: "standalone",
  async headers() {
    return [
      {
        // The service worker must never be HTTP-cached, or a phone can be
        // stuck on an old worker for up to 24h after an update. `no-cache`
        // forces revalidation; the worker file itself is tiny.
        source: "/sw.js",
        headers: [
          { key: "Cache-Control", value: "no-cache" },
          { key: "Service-Worker-Allowed", value: "/" },
        ],
      },
      {
        source: "/(.*)",
        headers: [
          { key: "X-Content-Type-Options", value: "nosniff" },
          { key: "X-Frame-Options", value: "SAMEORIGIN" },
          { key: "Referrer-Policy", value: "no-referrer" },
          { key: "Permissions-Policy", value: "camera=(), microphone=(), geolocation=()" },
          { key: "Cross-Origin-Opener-Policy", value: "same-origin" },
          {
            key: "Content-Security-Policy",
            // Next.js emits inline scripts for RSC streaming (self.__next_f.push)
            // and the layout's pre-paint theme/appearance scripts, with no
            // per-request nonce available from next.config.ts headers(). Without
            // 'unsafe-inline' the browser blocks them, the RSC stream never
            // finishes, and pages render blank. A nonce-based policy would
            // require middleware to generate it per request and attach it to
            // every <script> tag (including Next's own); hashes rotate on every
            // build. For this loopback, single-user app the tradeoff is
            // acceptable: no user-generated scripts are ever injected, only
            // Next's framework output and the app's own static sources.
            //
            // frame-src must allow 'self': /resume embeds /api/resume/preview
            // (a backend-generated HTML document) in an iframe. child-src
            // 'none' would have blocked it. worker-src/object/child remain
            // locked down otherwise.
            //
            // No 'unsafe-eval': nothing in app/ calls eval/new Function, and
            // the full browser smoke (108 pages, both themes, console-error
            // counted) passes without it — measured 2026-12-07. Do not
            // re-add it without a failing-then-passing smoke run to justify it.
            value:
              "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; frame-src 'self'; frame-ancestors 'self'; object-src 'none'; base-uri 'self'; form-action 'self'; worker-src 'self' blob:; child-src 'none'; manifest-src 'self'",
          },
          // No Strict-Transport-Security here: the default deployment is
          // plain HTTP on loopback, where HSTS is ignored, and an unconditional
          // `preload` would lock a future HTTPS hostname in for years. The Rust
          // API owns this header and sends it only when an https public origin
          // is configured (crates/api/src/hygiene.rs).
        ],
      },
    ];
  },

  async rewrites() {
    return [{ source: "/api/:path*", destination: `${API_ORIGIN}/:path*` }];
  },
};

export default nextConfig;
