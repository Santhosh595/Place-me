/**
 * Endpoint group extracted verbatim from the former single-file client.
 * `lib/api.ts` composes these groups into the public `api` object.
 */

import type { Goal, Health, Mission, Opportunity, ProgressSummary } from "./types";
import { request, asList, asPage } from "./transport";

export const coreEndpoints = {
  health: () => request<Health>("/health"),

  progressSummary: () => request<ProgressSummary>("/progress/summary"),

  goals: async () => asList<Goal>(await request<unknown>("/progress/goals")),

  createGoal: (input: {
    title: string;
    metric: string;
    target: number;
    periodStart: string;
    periodEnd: string;
  }) =>
    request<Goal>("/progress/goals", { method: "POST", body: JSON.stringify(input) }),

  deleteGoal: (id: string) =>
    request<void>(`/progress/goals/${encodeURIComponent(id)}`, { method: "DELETE" }),

  mission: (minutes?: number) =>
    request<Mission>(`/mission${minutes ? `?minutes=${minutes}` : ""}`),

  missionDone: (kind: string, target: unknown) =>
    request<{ recorded: boolean; refId: string }>(
      `/mission/tasks/${encodeURIComponent(kind)}/done`,
      { method: "POST", body: JSON.stringify({ target }) },
    ),

  opportunities: async (limit = 24) =>
    asList<Opportunity>(await request<unknown>(`/opportunities?limit=${limit}`)),

  /**
   * Every listed role, not just the first page.
   *
   * The feed is cursor-paged and the page cap is 200; asking once at 200 still
   * leaves a larger database truncated without saying so. This follows the
   * cursor to the end (bounded, and it refuses to loop on a repeated cursor) so
   * the count on the page is the count that exists.
   */
  allOpportunities: async () => {
    const byId = new Map<string, Opportunity>();
    const seenCursors = new Set<string>();
    let cursor: string | null = null;
    for (let page = 0; page < 12; page += 1) {
      const query = new URLSearchParams({ limit: "200" });
      if (cursor) query.set("cursor", cursor);
      const result = asPage<Opportunity>(
        await request<unknown>(`/opportunities?${query.toString()}`),
      );
      for (const item of result.items) byId.set(item.id, item);
      if (!result.hasMore || !result.nextCursor || seenCursors.has(result.nextCursor)) break;
      seenCursors.add(result.nextCursor);
      cursor = result.nextCursor;
    }
    return [...byId.values()];
  },

  closingSoon: async () =>
    asList<Opportunity>(await request<unknown>("/opportunities/closing-soon")),
};
