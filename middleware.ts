import { NextRequest, NextResponse } from "next/server";

/**
 * The browser talks only to the Next server. When a local/backing backend has
 * an API_KEY, the proxy must present it: the Rust API checks a bearer token on
 * every non-public route and the browser has no way to know the key.
 *
 * The key stays server-side — middleware runs on the Next server and this
 * header is attached to the upstream request, never to the response sent to
 * the browser. With no key configured, loopback mode needs no header.
 */
export function proxyHeaders(original: Headers, apiKey: string | undefined): Headers {
  const headers = new Headers(original);
  if (apiKey) headers.set("authorization", `Bearer ${apiKey}`);
  return headers;
}

/**
 * Runtime backend origin for `/api/*`, read per request on the server.
 *
 * `next.config.ts` also declares a `/api/:path*` rewrite, but that rewrite is
 * frozen at build time from `PLACE_ME_API_ORIGIN` — which is what stops a
 * prebuilt frontend bundle from being shipped and pointed at whatever port
 * the backend actually landed on. When `PLACE_ME_API_ORIGIN` is set in the
 * *server* environment at start time, this rewrite wins and the same build
 * works on any backend port. Unset (or not a bare http(s) origin), it falls
 * back to the build-time rewrite, i.e. today's behaviour.
 *
 * The `/api` prefix is stripped for the same reason as in `next.config.ts`:
 * the backend serves bare paths, and the prefix only exists to keep the
 * catch-all away from page routes.
 */
export function runtimeApiDestination(requestUrl: URL, originEnv: string | undefined): URL | null {
  if (!originEnv) return null;
  let origin: URL;
  try {
    origin = new URL(originEnv);
  } catch {
    return null;
  }
  if (origin.protocol !== "http:" && origin.protocol !== "https:") return null;
  const path = requestUrl.pathname.replace(/^\/api(?=\/|$)/, "") || "/";
  return new URL(`${path}${requestUrl.search}`, origin.origin);
}

export function middleware(request: NextRequest) {
  const headers = proxyHeaders(request.headers, process.env.API_KEY);
  const destination = runtimeApiDestination(request.nextUrl, process.env.PLACE_ME_API_ORIGIN);
  if (destination) {
    return NextResponse.rewrite(destination, { request: { headers } });
  }
  return NextResponse.next({ request: { headers } });
}

export const config = {
  matcher: ["/api/:path*"],
};
