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

export function middleware(request: NextRequest) {
  const apiKey = process.env.API_KEY;
  if (!apiKey) return NextResponse.next();
  return NextResponse.next({ request: { headers: proxyHeaders(request.headers, apiKey) } });
}

export const config = {
  matcher: ["/api/:path*"],
};
