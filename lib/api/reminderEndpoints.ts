/**
 * Endpoint group extracted verbatim from the former single-file client.
 * `lib/api.ts` composes these groups into the public `api` object.
 */

import type { Reminder } from "./types";
import { request, asList } from "./transport";

export const reminderEndpoints = {
  reminders: async (includeTerminal = false) =>
    asList<Reminder>(
      await request<unknown>(`/reminders?includeTerminal=${includeTerminal ? "true" : "false"}`),
    ),

  createReminder: (input: {
    targetType: string;
    targetId: string;
    dueAt: string;
    channel?: string;
  }) =>
    request<Reminder>("/reminders", { method: "POST", body: JSON.stringify(input) }),

  patchReminder: (id: string, patch: { dueAt?: string; channel?: string; status?: string }) =>
    request<Reminder>(`/reminders/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(patch),
    }),

  deleteReminder: (id: string) =>
    request<void>(`/reminders/${encodeURIComponent(id)}`, { method: "DELETE" }),

  needsDateCount: () => request<{ count: number }>("/needs-date/count"),
};
