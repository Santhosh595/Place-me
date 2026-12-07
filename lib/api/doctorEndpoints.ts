/**
 * Endpoint group extracted verbatim from the former single-file client.
 * `lib/api.ts` composes these groups into the public `api` object.
 */

import type { AuditEntry, Delivery, Digest, DoctorReport, Jobs, RejectRow, SearchResponse } from "./types";
import { request, asList } from "./transport";

export const doctorEndpoints = {
  search: (q: string, limit = 20) =>
    request<SearchResponse>(
      `/search?q=${encodeURIComponent(q)}&limit=${limit}`,
    ),

  doctor: () => request<DoctorReport>("/agent/doctor"),

  doctorAction: (input: {
    action: string;
    confirm?: boolean;
    sourceId?: string;
    limit?: number;
  }) =>
    request<{ ok: boolean; detail: string }>("/agent/doctor/actions", {
      method: "POST",
      body: JSON.stringify(input),
    }),

  audit: async (limit = 50) =>
    asList<AuditEntry>(await request<unknown>(`/audit?limit=${limit}`)),

  deliveries: async (limit = 50) =>
    asList<Delivery>(await request<unknown>(`/deliveries?limit=${limit}`)),

  jobs: (limit = 50) => request<Jobs>(`/jobs?limit=${limit}`),

  rejects: async (limit = 50) =>
    asList<RejectRow>(await request<unknown>(`/rejects?limit=${limit}`)),

  digest: (kind: "daily" | "weekly" = "daily") =>
    request<Digest>(`/digest?kind=${kind}`),

  notifyTest: (channel: string) =>
    request<{ channel: string; delivered: boolean; detail: string }>("/notify/test", {
      method: "POST",
      body: JSON.stringify({ channel }),
    }),
};
