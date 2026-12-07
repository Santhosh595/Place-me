/**
 * Endpoint group extracted verbatim from the former single-file client.
 * `lib/api.ts` composes these groups into the public `api` object.
 */

import type { Hackathon, HackathonInput, HackathonList, ProfileEntry } from "./types";
import { request } from "./transport";

export const hackathonEndpoints = {
  hackathons: () => request<HackathonList>("/hackathons"),

  createHackathon: (input: HackathonInput) =>
    request<Hackathon>("/hackathons", { method: "POST", body: JSON.stringify(input) }),

  updateHackathon: (id: string, input: HackathonInput) =>
    request<Hackathon>(`/hackathons/${encodeURIComponent(id)}`, {
      method: "PUT",
      body: JSON.stringify(input),
    }),

  deleteHackathon: (id: string) =>
    request<void>(`/hackathons/${encodeURIComponent(id)}`, { method: "DELETE" }),

  addHackathonToResume: (id: string) =>
    request<{ entry: ProfileEntry; resumeEntryId: string }>(
      `/hackathons/${encodeURIComponent(id)}/resume`,
      { method: "POST" },
    ),
};
