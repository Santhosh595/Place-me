/**
 * Endpoint group extracted verbatim from the former single-file client.
 * `lib/api.ts` composes these groups into the public `api` object.
 */

import type {
  Facets,
  PipelineSources,
  QuickStartResult,
  SourceKind,
  SyncAllResult,
} from "./types";
import { request, asList } from "./transport";

export const sourceEndpoints = {
  pipelineSources: () => request<PipelineSources>("/pipeline/sources"),

  facets: () => request<Facets>("/opportunities/facets"),

  sourceKinds: async () =>
    asList<SourceKind>(await request<unknown>("/sources/kinds")),

  createSource: (input: {
    kind: string;
    name?: string;
    schedule?: string;
    config: Record<string, string>;
    enabled?: boolean;
  }) =>
    request<{ id: string; kind: string; name: string; schedule: string; enabled: boolean }>(
      "/sources",
      { method: "POST", body: JSON.stringify(input) },
    ),

  patchSource: (
    id: string,
    patch: { enabled?: boolean; schedule?: string; config?: Record<string, string> },
  ) =>
    request<unknown>(`/sources/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(patch),
    }),

  deleteSource: (id: string) =>
    request<{ deleted: boolean; id: string }>(`/sources/${encodeURIComponent(id)}`, { method: "DELETE" }),

  syncSource: (id: string) =>
    request<unknown>(`/sources/${encodeURIComponent(id)}/sync`, { method: "POST" }),

  syncAll: () =>
    request<SyncAllResult>("/sources/sync-all", { method: "POST" }),

  quickStart: () =>
    request<QuickStartResult>("/sources/quick-start", { method: "POST" }),
};
