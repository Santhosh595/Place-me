/**
 * Endpoint group extracted verbatim from the former single-file client.
 * `lib/api.ts` composes these groups into the public `api` object.
 */

import { request } from "./transport";

export const milestoneEndpoints = {
  createMilestone: (input: {
    title: string;
    description: string;
    tag: string;
    weekStart?: number | null;
    weekEnd?: number | null;
    definitionOfDone: string;
    evidenceUrl?: string | null;
    skillId?: string | null;
  }) =>
    request<unknown>("/roadmap", { method: "POST", body: JSON.stringify(input) }),

  patchMilestone: (id: string, patch: Record<string, unknown>) =>
    request<unknown>(`/roadmap/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(patch),
    }),

  deleteMilestone: (id: string) =>
    request<void>(`/roadmap/${encodeURIComponent(id)}`, { method: "DELETE" }),
};
