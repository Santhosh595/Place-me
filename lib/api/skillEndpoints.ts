/**
 * Endpoint group extracted verbatim from the former single-file client.
 * `lib/api.ts` composes these groups into the public `api` object.
 */

import type { Profile, Skill } from "./types";
import { request } from "./transport";

export const skillEndpoints = {
  createSkill: (input: {
    name: string;
    category?: string;
    status?: string;
    level?: number;
    targetDate?: string | null;
    notes?: string | null;
  }) =>
    request<Skill>("/skills", { method: "POST", body: JSON.stringify(input) }),

  patchSkill: (
    id: string,
    patch: {
      name?: string;
      category?: string;
      status?: string;
      level?: number;
      targetDate?: string | null;
      notes?: string | null;
    },
  ) =>
    request<Skill>(`/skills/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(patch),
    }),

  deleteSkill: (id: string) =>
    request<void>(`/skills/${encodeURIComponent(id)}`, { method: "DELETE" }),

  patchProfile: (patch: {
    name?: string;
    college?: string;
    targetRoles?: string[];
    targetLocations?: string[];
    remoteOk?: boolean;
    timezone?: string;
    graduationYear?: number | null;
  }) =>
    request<Profile>("/profile", { method: "PATCH", body: JSON.stringify(patch) }),
};
