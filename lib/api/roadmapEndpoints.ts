/**
 * Endpoint group extracted verbatim from the former single-file client.
 * `lib/api.ts` composes these groups into the public `api` object.
 */

import type { RoadmapTemplate } from "./types";
import { request, asList } from "./transport";

export const roadmapEndpoints = {
  roadmapTemplates: async () =>
    asList<RoadmapTemplate>(await request<unknown>("/roadmap/templates")),

  copyRoadmapTemplate: (id: string) =>
    request<unknown>(`/roadmap/templates/${encodeURIComponent(id)}/copy`, {
      method: "POST",
    }),
};
