/**
 * Endpoint group extracted verbatim from the former single-file client.
 * `lib/api.ts` composes these groups into the public `api` object.
 */

import type { AgentMemory, AgentSchedule, AgentSettings, AgentUsage, PageAgentPage, PageAssistReply, Provider } from "./types";
import { request, asList } from "./transport";

export const agentEndpoints = {
  usage: () => request<AgentUsage>("/agent/usage"),

  providers: async () => asList<Provider>(await request<unknown>("/agent/providers")),

  pageAgentPages: async () => {
    const raw = await request<Record<string, unknown>>("/agent/pages");
    return Array.isArray(raw.pages) ? (raw.pages as PageAgentPage[]) : [];
  },

  pageAgentAsk: (input: { page: string; message: string; context: string }) =>
    request<PageAssistReply>("/agent/page", {
      method: "POST",
      body: JSON.stringify(input),
    }),

  settings: async () => {
    const raw = await request<Record<string, unknown>>("/agent/settings");
    return {
      activeProviderId: (raw.activeProviderId ?? raw.active_provider_id ?? null) as string | null,
      externalConsent: Boolean(raw.externalConsent ?? raw.external_consent ?? false),
      sharePersonalDetails: Boolean(
        raw.sharePersonalDetails ?? raw.share_personal_details ?? false,
      ),
      timeoutSecs: Number(raw.timeoutSecs ?? raw.timeout_secs ?? 60),
      dailyCallCap: Number(raw.dailyCallCap ?? raw.daily_call_cap ?? 200),
    } satisfies AgentSettings;
  },

  memories: async () => asList<AgentMemory>(await request<unknown>("/agent/memories")),

  createMemory: (input: { kind: string; content: string }) =>
    request<AgentMemory>("/agent/memories", {
      method: "POST",
      body: JSON.stringify(input),
    }),

  deleteMemory: (id: string) =>
    request<void>(`/agent/memories/${encodeURIComponent(id)}`, { method: "DELETE" }),

  schedules: async () => asList<AgentSchedule>(await request<unknown>("/agent/schedules")),

  createSchedule: (input: {
    name: string;
    prompt: string;
    cron: string;
    exclude: string[];
    enabled: boolean;
  }) =>
    request<AgentSchedule>("/agent/schedules", {
      method: "POST",
      body: JSON.stringify(input),
    }),

  updateSchedule: (
    id: string,
    input: Partial<{
      name: string;
      prompt: string;
      cron: string;
      exclude: string[];
      enabled: boolean;
    }>,
  ) =>
    request<AgentSchedule>(`/agent/schedules/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(input),
    }),

  deleteSchedule: (id: string) =>
    request<void>(`/agent/schedules/${encodeURIComponent(id)}`, { method: "DELETE" }),

  runSchedule: (id: string) =>
    request<AgentSchedule>(`/agent/schedules/${encodeURIComponent(id)}/run`, {
      method: "POST",
    }),
};
