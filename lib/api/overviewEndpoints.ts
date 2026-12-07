/**
 * Endpoint group extracted verbatim from the former single-file client.
 * `lib/api.ts` composes these groups into the public `api` object.
 */

import type { Application, BlockedDomain, Heatmap, Opportunity, OpportunityDetail, Perk, PhoneActionAccepted, PhoneProgress, Preferences, Profile, QuarantineItem, RecheckResult, RemoteAccess, ResumeDoc, ResumeTailorResult, Roadmap, ScoreBreakdown, Skill, SkillGap, Streak, TrustAnalysis, TrustReport, VerifyReport } from "./types";
import { request, asList } from "./transport";

export const overviewEndpoints = {
  applications: async () => asList<Application>(await request<unknown>("/applications")),

  roadmap: () => request<Roadmap>("/roadmap"),

  skills: async () => asList<Skill>(await request<unknown>("/skills")),

  skillGap: async () => asList<SkillGap>(await request<unknown>("/skills/gap")),

  perks: async () => asList<Perk>(await request<unknown>("/perks")),

  profile: () => request<Profile>("/profile"),

  preferences: () => request<Preferences>("/preferences"),

  verify: () => request<VerifyReport>("/verify"),

  remoteAccess: () => request<RemoteAccess>("/remote-access"),

  installPhoneAccess: () =>
    request<PhoneActionAccepted>("/remote-access/install", { method: "POST" }),

  loginPhoneAccess: () =>
    request<PhoneActionAccepted>("/remote-access/login", { method: "POST" }),

  publishPhoneAccess: () => request<RemoteAccess>("/remote-access/publish", { method: "POST" }),

  unpublishPhoneAccess: () =>
    request<RemoteAccess>("/remote-access/unpublish", { method: "POST" }),

  allowPhoneOperator: () =>
    request<PhoneActionAccepted>("/remote-access/allow-operator", { method: "POST" }),

  phoneAccessProgress: () => request<PhoneProgress>("/remote-access/progress"),

  heatmap: (range = "180d") => request<Heatmap>(`/progress/heatmap?range=${range}`),

  streaks: async () => asList<Streak>(await request<unknown>("/progress/streaks")),

  resume: () => request<ResumeDoc>("/resume/json"),

  resumeTailor: (jobDescription: string) =>
    request<ResumeTailorResult>("/resume/tailor", {
      method: "POST",
      body: JSON.stringify({ jobDescription }),
    }),

  needsDate: async () => asList<Opportunity>(await request<unknown>("/needs-date")),

  opportunity: (id: string) =>
    request<OpportunityDetail>(`/opportunities/${encodeURIComponent(id)}`),

  scoreBreakdown: (id: string) =>
    request<ScoreBreakdown>(`/opportunities/${encodeURIComponent(id)}/score-breakdown`),

  patchOpportunity: (
    id: string,
    patch: { status?: string; relevanceScore?: number; deadlineAt?: string },
  ) =>
    request<OpportunityDetail>(`/opportunities/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(patch),
    }),

  trustAnalyze: (input: {
    message?: string;
    url?: string;
    senderEmail?: string;
    company?: string;
    knownCompanies?: string[];
    postedAt?: string;
    duplicateCount?: number;
    source?: string;
  }) =>
    request<TrustAnalysis>("/trust/analyze", {
      method: "POST",
      body: JSON.stringify(input),
    }),

  quarantine: async (limit = 50) =>
    asList<QuarantineItem>(await request<unknown>(`/trust/quarantine?limit=${limit}`)),

  releaseQuarantine: (id: string) =>
    request<unknown>(`/trust/quarantine/${encodeURIComponent(id)}/release`, {
      method: "POST",
    }),

  confirmScam: (id: string, blockDomain = true, reason?: string) =>
    request<unknown>(`/trust/quarantine/${encodeURIComponent(id)}/confirm`, {
      method: "POST",
      body: JSON.stringify({ blockDomain, reason: reason || undefined }),
    }),

  blocklist: async (limit = 200) =>
    asList<BlockedDomain>(await request<unknown>(`/trust/blocklist?limit=${limit}`)),

  unblockDomain: (domain: string) =>
    request<void>(`/trust/blocklist/${encodeURIComponent(domain)}`, { method: "DELETE" }),

  trustRecheck: () =>
    request<RecheckResult>("/trust/recheck", { method: "POST" }),

  trustReports: async (id: string) =>
    asList<TrustReport>(
      await request<unknown>(`/trust/opportunities/${encodeURIComponent(id)}/reports`),
    ),
};
