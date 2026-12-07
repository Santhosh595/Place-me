/**
 * Endpoint group extracted verbatim from the former single-file client.
 * `lib/api.ts` composes these groups into the public `api` object.
 */

import type { AppEntry, AppsView } from "./types";
import { request } from "./transport";

export const appEndpoints = {
  apps: () => request<AppsView>("/apps"),

  addApp: (input: {
    name: string;
    category: string;
    webUrl: string;
    appScheme?: string | null;
    icon?: string;
  }) =>
    request<AppEntry>("/apps", { method: "POST", body: JSON.stringify(input) }),

  deleteApp: (id: string) =>
    request<void>(`/apps/${encodeURIComponent(id)}`, { method: "DELETE" }),

  openApp: (id: string) =>
    request<{ recorded: boolean; name: string; kind: string }>(
      `/apps/${encodeURIComponent(id)}/open`,
      { method: "POST" },
    ),
};
