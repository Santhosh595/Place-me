/**
 * Endpoint group extracted verbatim from the former single-file client.
 * `lib/api.ts` composes these groups into the public `api` object.
 */

import type {
  AgentRun,
  BackupStatus,
  DriveBackupFile,
  ImportReport,
  McpStatus,
  OfferAnalysis,
  ProviderModels,
} from "./types";
import { request } from "./transport";

export const miscEndpoints = {
  importOpportunities: async (body: string, format: "csv" | "json") => {
    const raw = await request<ImportReport>(`/import/opportunities?format=${format}`, {
      method: "POST",
      body,
      headers: { "content-type": format === "csv" ? "text/csv" : "application/json" },
    });
    return raw;
  },

  notificationStatus: () =>
    request<{ enabled: boolean; channels: Record<string, boolean>; fromSet: boolean }>(
      "/settings/notifications",
    ),

  setNotifications: (input: {
    enabled: boolean;
    telegramBotToken?: string;
    telegramChatId?: string;
    discordWebhook?: string;
    ntfyUrl?: string;
    ntfyTopic?: string;
    smtpHost?: string;
    smtpPort?: number;
    smtpUsername?: string;
    smtpPassword?: string;
    smtpFrom?: string;
    notifyEmail?: string;
  }) =>
    request<{ enabled: boolean; channels: Record<string, boolean> }>("/settings/notifications", {
      method: "POST",
      body: JSON.stringify(input),
    }),

  resetData: (confirmation: string) =>
    request<{ reset: boolean; deletedRows: number }>("/settings/reset-data", {
      method: "POST",
      body: JSON.stringify({ confirmation }),
    }),

  // --- Settings → Backup (Google Drive) ---
  backupStatus: () => request<BackupStatus>("/settings/backup"),

  saveBackupSettings: (input: {
    googleClientId?: string | null;
    googleClientSecret?: string | null;
    cadence?: string;
  }) =>
    request<BackupStatus>("/settings/backup", {
      method: "POST",
      body: JSON.stringify(input),
    }),

  backupConnectUrl: () => request<{ url: string }>("/settings/backup/connect"),

  backupDisconnect: () => request<BackupStatus>("/settings/backup/disconnect", { method: "POST" }),

  backupNow: (passphrase: string) =>
    request<{ ok: boolean; file: string; bytes: number; at: string }>("/settings/backup/now", {
      method: "POST",
      body: JSON.stringify({ passphrase }),
    }),

  backupList: () => request<{ files: DriveBackupFile[] }>("/settings/backup/list"),

  backupDownloadUrl: (id: string) => `/api/settings/backup/download/${encodeURIComponent(id)}`,

  stageBackupRestore: (fileId: string, passphrase: string) =>
    request<{ staged: boolean; createdAt: string; appVersion: string; files: string[] }>(
      "/settings/backup/restore",
      { method: "POST", body: JSON.stringify({ fileId, passphrase }) },
    ),

  stageBackupRestoreFile: async (file: File, passphrase: string) => {
    const bytes = new Uint8Array(await file.arrayBuffer());
    return request<{ staged: boolean; createdAt: string; appVersion: string; files: string[] }>(
      `/settings/backup/restore-file?passphrase=${encodeURIComponent(passphrase)}`,
      { method: "POST", body: bytes as unknown as BodyInit },
    );
  },

  applyBackupRestore: (confirmation: string) =>
    request<{ started: boolean; runId: string; message: string }>(
      "/settings/backup/restore/apply",
      { method: "POST", body: JSON.stringify({ confirmation }) },
    ),

  // --- Settings → MCP ---
  mcpStatus: () => request<McpStatus>("/settings/mcp"),

  doctorChat: (messages: { role: "user" | "assistant"; content: string }[]) =>
    request<AgentRun>("/agent/doctor/chat", {
      method: "POST",
      body: JSON.stringify({ messages }),
    }),


  providerModels: (id: string) =>
    request<ProviderModels>(`/agent/providers/${encodeURIComponent(id)}/models`),

  offerAnalyze: async (input: { file: File; url?: string; company?: string }) => {
    const form = new FormData();
    form.append("file", input.file);
    if (input.url) form.append("url", input.url);
    if (input.company) form.append("company", input.company);
    return request<OfferAnalysis>("/analyze/offer", { method: "POST", body: form });
  },
};
