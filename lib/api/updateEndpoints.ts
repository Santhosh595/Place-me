/**
 * Endpoint group extracted verbatim from the former single-file client.
 * `lib/api.ts` composes these groups into the public `api` object.
 */

import type { UpdateApply, UpdateProgress, UpdateStatus } from "./types";
import { request } from "./transport";

export const updateEndpoints = {
  updateStatus: () => request<UpdateStatus>("/updates/status"),

  checkUpdates: () => request<UpdateStatus>("/updates/check", { method: "POST" }),

  applyUpdate: () => request<UpdateApply>("/updates/apply", { method: "POST" }),

  setAutoUpdate: (enabled: boolean) =>
    request<{ autoUpdate: boolean }>("/updates/auto-update", {
      method: "POST",
      body: JSON.stringify({ enabled }),
    }),

  setSelfUpdate: (enabled: boolean) =>
    request<{ selfUpdate: boolean }>("/updates/self-update", {
      method: "POST",
      body: JSON.stringify({ enabled }),
    }),

  updateProgress: (runId?: string) =>
    request<UpdateProgress>(
      `/updates/progress${runId ? `?runId=${encodeURIComponent(runId)}` : ""}`,
    ),
};
