/**
 * Endpoint group extracted verbatim from the former single-file client.
 * `lib/api.ts` composes these groups into the public `api` object.
 */

import type { AtsCheck, ProfileUpload, ResumeProfileDoc, ResumeTemplateMeta } from "./types";
import { request } from "./transport";

export const profileDocEndpoints = {
  resumeProfile: async () => {
    const raw = await request<{ profile: ResumeProfileDoc }>("/resume/profile");
    return raw.profile;
  },

  saveResumeProfile: async (doc: ResumeProfileDoc) => {
    const raw = await request<{ profile: ResumeProfileDoc }>("/resume/profile", {
      method: "PUT",
      body: JSON.stringify(doc),
    });
    return raw.profile;
  },

  profileUploads: async () => {
    const raw = await request<{ uploads: ProfileUpload[] }>("/resume/profile/uploads");
    return raw.uploads;
  },

  uploadProfileFile: async (file: File) => {
    const form = new FormData();
    form.append("file", file);
    return request<ProfileUpload>("/resume/profile/uploads", { method: "POST", body: form });
  },

  deleteProfileUpload: (id: string) =>
    request<{ deleted: boolean }>(`/resume/profile/uploads/${encodeURIComponent(id)}`, {
      method: "DELETE",
    }),

  resumeTemplates: async () => {
    const raw = await request<{ templates: ResumeTemplateMeta[] }>("/resume/templates");
    return raw.templates;
  },

  resumeAts: (template = "ats") =>
    request<AtsCheck>(`/resume/ats?template=${encodeURIComponent(template)}`),
};
