/**
 * Endpoint group extracted verbatim from the former single-file client.
 * `lib/api.ts` composes these groups into the public `api` object.
 */

import type { AgentSettings, Provider, ProviderInput, ProviderPatch, ProviderPreset, ProviderTest } from "./types";
import { request, asList } from "./transport";

export const providerEndpoints = {
  providerPresets: async () =>
    asList<ProviderPreset>(await request<unknown>("/agent/providers/presets")),

  createProvider: (input: ProviderInput) =>
    request<Provider>("/agent/providers", {
      method: "POST",
      body: JSON.stringify(input),
    }),

  updateProvider: (id: string, patch: ProviderPatch) =>
    request<Provider>(`/agent/providers/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(patch),
    }),

  deleteProvider: (id: string) =>
    request<void>(`/agent/providers/${encodeURIComponent(id)}`, { method: "DELETE" }),

  testProvider: async (id: string) => {
    const raw = await request<Record<string, unknown>>(
      `/agent/providers/${encodeURIComponent(id)}/test`,
      { method: "POST" },
    );
    return {
      ok: Boolean(raw.ok),
      latencyMs: Number(raw.latencyMs ?? raw.latency_ms ?? 0),
      model: (raw.model as string | undefined) ?? undefined,
      error: (raw.error as string | undefined) ?? undefined,
    } satisfies ProviderTest;
  },

  saveAgentSettings: async (input: {
    activeProviderId: string | null;
    externalConsent: boolean;
    sharePersonalDetails: boolean;
    timeoutSecs: number;
    dailyCallCap: number;
  }) => {
    const raw = await request<Record<string, unknown>>("/agent/settings", {
      method: "PUT",
      body: JSON.stringify(input),
    });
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
};
