/**
 * Endpoint group extracted verbatim from the former single-file client.
 * `lib/api.ts` composes these groups into the public `api` object.
 */

import type { AgentRun, AgentSession, AgentSessionDetail, AgentStep } from "./types";
import { request, asList } from "./transport";

export const runEndpoints = {
  runs: async () => asList<AgentRun>(await request<unknown>("/agent/runs")),

  sessions: async () => asList<AgentSession>(await request<unknown>("/agent/sessions")),

  session: (id: string) =>
    request<AgentSessionDetail>(`/agent/sessions/${encodeURIComponent(id)}`),

  renameSession: (id: string, title: string) =>
    request<AgentSession>(`/agent/sessions/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify({ title }),
    }),

  deleteSession: (id: string) =>
    request<void>(`/agent/sessions/${encodeURIComponent(id)}`, { method: "DELETE" }),

  run: (id: string) => request<AgentRun>(`/agent/runs/${id}`),

  runSteps: async (id: string) =>
    asList<AgentStep>(await request<unknown>(`/agent/runs/${id}/steps`)),

  runCopilot: (
    message: string,
    exclude: string[],
    autoApprove = false,
    background = false,
    sessionId: string | null = null,
  ) =>
    request<AgentRun>("/agent/copilot/run", {
      method: "POST",
      body: JSON.stringify({ message, exclude, autoApprove, background, sessionId }),
    }),

  approve: (
    id: string,
    decisions: { index: number; allow: boolean }[],
    background = false,
  ) =>
    request<AgentRun>(`/agent/runs/${id}/approve`, {
      method: "POST",
      body: JSON.stringify({ decisions, background }),
    }),

  cancel: (id: string) =>
    request<AgentRun>(`/agent/runs/${id}/cancel`, { method: "POST" }),

  followUp: (
    id: string,
    message: string,
    exclude: string[],
    autoApprove = false,
    background = false,
  ) =>
    request<AgentRun>(`/agent/runs/${id}/messages`, {
      method: "POST",
      body: JSON.stringify({ message, exclude, autoApprove, background }),
    }),
};
