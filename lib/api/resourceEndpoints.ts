/**
 * Endpoint group extracted verbatim from the former single-file client.
 * `lib/api.ts` composes these groups into the public `api` object.
 */

import type { Resource, Skill } from "./types";
import { request, asList } from "./transport";

export const resourceEndpoints = {
  resources: async () => asList<Resource>(await request<unknown>("/resources")),

  createResource: (input: {
    url: string;
    title?: string;
    description?: string | null;
    type?: string;
    skillTags?: string[];
    status?: string;
  }) =>
    request<Resource>("/resources", { method: "POST", body: JSON.stringify(input) }),

  patchResource: (
    id: string,
    patch: {
      title?: string;
      description?: string | null;
      type?: string;
      skillTags?: string[];
      status?: string;
    },
  ) =>
    request<Resource>(`/resources/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(patch),
    }),

  deleteResource: (id: string) =>
    request<void>(`/resources/${encodeURIComponent(id)}`, { method: "DELETE" }),

  nextSkill: () => request<Skill | null>("/skills/next"),

  skillSuggestions: async () =>
    asList<string>(await request<unknown>("/skills/suggestions")),
};
