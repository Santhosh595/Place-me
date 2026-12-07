/**
 * Endpoint group extracted verbatim from the former single-file client.
 * `lib/api.ts` composes these groups into the public `api` object.
 */

import type { Application, ApplicationHistoryEntry, ApplicationInput, ApplicationPatch } from "./types";
import { request, asList } from "./transport";

export const applicationEndpoints = {
  createApplication: (input: ApplicationInput) =>
    request<Application>("/applications", {
      method: "POST",
      body: JSON.stringify(input),
    }),

  patchApplication: (id: string, patch: ApplicationPatch) =>
    request<Application>(`/applications/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(patch),
    }),

  applicationHistory: async (id: string) =>
    asList<ApplicationHistoryEntry>(
      await request<unknown>(`/applications/${encodeURIComponent(id)}/history`),
    ),

  logApplicationTouchpoint: (id: string, note: string) =>
    request<void>(`/applications/${encodeURIComponent(id)}/history`, {
      method: "POST",
      body: JSON.stringify({ note }),
    }),

  deleteApplication: (id: string) =>
    request<void>(`/applications/${encodeURIComponent(id)}`, { method: "DELETE" }),
};
