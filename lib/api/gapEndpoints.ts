/**
 * Endpoint group extracted verbatim from the former single-file client.
 * `lib/api.ts` composes these groups into the public `api` object.
 */

import type { CustomGapSkill, GapAnalyzeResult, GapSummary } from "./types";
import { request, asList } from "./transport";

export const gapEndpoints = {
  gapAnalyze: (text: string) =>
    request<GapAnalyzeResult>("/gap/analyze", {
      method: "POST",
      body: JSON.stringify({ text }),
    }),

  gapSummary: () => request<GapSummary>("/gap/summary"),

  customGapSkills: async () =>
    asList<CustomGapSkill>(await request<unknown>("/gap/skills")),

  addGapSkill: (canonical: string, aliases: string[]) =>
    request<CustomGapSkill>("/gap/skills", {
      method: "POST",
      body: JSON.stringify({ canonical, aliases }),
    }),

  deleteGapSkill: (id: string) =>
    request<void>(`/gap/skills/${encodeURIComponent(id)}`, { method: "DELETE" }),
};
