/**
 * Endpoint group extracted verbatim from the former single-file client.
 * `lib/api.ts` composes these groups into the public `api` object.
 */

import type { CollegeList, CollegeRecord, CollegeSubjectInput, ProfileEntry } from "./types";
import { request } from "./transport";

export const collegeEndpoints = {
  collegeRecords: async () =>
    (await request<CollegeList>("/college/records")).items,

  extractCollegeRecord: async (input: { file: File; title?: string }) => {
    const form = new FormData();
    form.append("file", input.file);
    if (input.title) form.append("title", input.title);
    return request<CollegeRecord>("/college/records/extract", {
      method: "POST",
      body: form,
    });
  },

  updateCollegeRecord: (
    id: string,
    input: { fields: { field: string; value: string | null }[]; subjects: CollegeSubjectInput[] },
  ) =>
    request<CollegeRecord>(`/college/records/${encodeURIComponent(id)}`, {
      method: "PUT",
      body: JSON.stringify(input),
    }),

  deleteCollegeRecord: (id: string) =>
    request<void>(`/college/records/${encodeURIComponent(id)}`, { method: "DELETE" }),

  addCollegeToResume: (id: string) =>
    request<{ entry: ProfileEntry; resumeEntryId: string }>(
      `/college/records/${encodeURIComponent(id)}/resume`,
      { method: "POST" },
    ),
};
