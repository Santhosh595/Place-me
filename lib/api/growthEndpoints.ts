/**
 * Endpoint group extracted verbatim from the former single-file client.
 * `lib/api.ts` composes these groups into the public `api` object.
 */

import type { EligibilityFacts, EligibilityReport, EvidenceLedger, GrowthInput, GrowthItem, GrowthKind, GrowthKindMeta, GrowthOverview, GrowthShare, OutcomeAnalytics } from "./types";
import { request } from "./transport";

export const growthEndpoints = {
  growthKinds: async () =>
    (await request<{ kinds: GrowthKindMeta[] }>("/growth/kinds")).kinds,

  evidenceLedger: () => request<EvidenceLedger>("/evidence/ledger"),

  outcomeAnalytics: () => request<OutcomeAnalytics>("/analytics/outcomes"),

  eligibilityCheck: (input: { text: string; facts?: EligibilityFacts }) =>
    request<EligibilityReport>("/eligibility/check", {
      method: "POST",
      body: JSON.stringify(input),
    }),

  growthOverview: () => request<GrowthOverview>("/growth/overview"),

  growthItems: (kind?: GrowthKind) =>
    request<GrowthItem[]>(kind ? `/growth/items?kind=${encodeURIComponent(kind)}` : "/growth/items"),

  createGrowthItem: (input: GrowthInput) =>
    request<GrowthItem>("/growth/items", {
      method: "POST",
      body: JSON.stringify(input),
    }),

  updateGrowthItem: (id: string, input: GrowthInput) =>
    request<GrowthItem>(`/growth/items/${encodeURIComponent(id)}`, {
      method: "PUT",
      body: JSON.stringify(input),
    }),

  deleteGrowthItem: (id: string) =>
    request<void>(`/growth/items/${encodeURIComponent(id)}`, { method: "DELETE" }),

  growthShare: () => request<GrowthShare>("/growth/share"),
};
