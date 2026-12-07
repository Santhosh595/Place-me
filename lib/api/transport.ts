/**
 * Transport primitives for the typed Rust API client.
 *
 * This module owns the error type, the single `fetch` wrapper, and the
 * envelope-tolerance helpers. Endpoint modules and wire types live beside it;
 * `lib/api.ts` re-exports this surface so existing imports do not churn.
 */

export class ApiError extends Error {
  readonly status: number;
  readonly code: string | null;
  constructor(status: number, message: string, code: string | null = null) {
    super(message);
    this.status = status;
    this.code = code;
    this.name = "ApiError";
  }
}

const BASE = "/api";

export async function request<T>(path: string, init?: RequestInit): Promise<T> {
  let res: Response;
  try {
    res = await fetch(`${BASE}${path}`, {
      ...init,
      headers: {
        ...(typeof init?.body === "string" ? { "content-type": "application/json" } : {}),
        ...init?.headers,
      },
      cache: "no-store",
    });
  } catch (cause) {
    throw new ApiError(0, cause instanceof Error ? cause.message : "network request failed");
  }

  if (!res.ok) {
    let detail = res.statusText;
    let code: string | null = null;
    try {
      const body = (await res.json()) as { error?: { message?: string; code?: string } };
      detail = body.error?.message ?? detail;
      code = body.error?.code ?? null;
    } catch {
      /* non-JSON error body; keep the status text */
    }
    throw new ApiError(res.status, detail, code);
  }

  if (res.status === 204) return undefined as T;
  return (await res.json()) as T;
}

/** Accepts a bare array, `{ items }`, or `{ data }` — never guesses wrong. */
export function asList<T>(value: unknown): T[] {
  if (Array.isArray(value)) return value as T[];
  if (value && typeof value === "object") {
    const record = value as Record<string, unknown>;
    for (const key of ["items", "data", "rows", "results"]) {
      if (Array.isArray(record[key])) return record[key] as T[];
    }
  }
  return [];
}

/** Reads the cursor envelope without discarding it. */
export function asPage<T>(value: unknown): {
  items: T[];
  nextCursor: string | null;
  hasMore: boolean;
} {
  const items = asList<T>(value);
  const record =
    value && typeof value === "object" && !Array.isArray(value)
      ? (value as Record<string, unknown>)
      : {};
  const nextCursor =
    typeof record.nextCursor === "string" && record.nextCursor.length > 0
      ? record.nextCursor
      : null;
  return { items, nextCursor, hasMore: Boolean(record.hasMore) || Boolean(nextCursor) };
}

export function describeError(error: ApiError | Error): string {
  const status = error instanceof ApiError ? error.status : 0;
  return `${status ? `HTTP ${status} · ` : ""}${error.message}`;
}
