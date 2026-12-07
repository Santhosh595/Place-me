/**
 * Endpoint group extracted verbatim from the former single-file client.
 * `lib/api.ts` composes these groups into the public `api` object.
 */

import type { JdRequirement, WorkspaceDoc, WorkspaceFolder } from "./types";
import { request, asList } from "./transport";

export const workspaceEndpoints = {
  workspaceFolders: async () =>
    asList<WorkspaceFolder>(await request<unknown>("/workspace/folders")),

  createWorkspaceFolder: (name: string) =>
    request<WorkspaceFolder>("/workspace/folders", {
      method: "POST",
      body: JSON.stringify({ name }),
    }),

  patchWorkspaceFolder: (id: string, name: string) =>
    request<WorkspaceFolder>(`/workspace/folders/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify({ name }),
    }),

  deleteWorkspaceFolder: (id: string) =>
    request<{ deleted: boolean }>(`/workspace/folders/${encodeURIComponent(id)}`, {
      method: "DELETE",
    }),

  workspaceDocs: async () => asList<WorkspaceDoc>(await request<unknown>("/workspace/docs")),

  uploadWorkspaceDoc: async (input: {
    file: File;
    title?: string;
    organization?: string;
    folderId?: string;
    docKind?: string;
  }) => {
    const form = new FormData();
    form.append("file", input.file);
    if (input.title) form.append("title", input.title);
    if (input.organization) form.append("organization", input.organization);
    if (input.folderId) form.append("folder_id", input.folderId);
    if (input.docKind) form.append("doc_kind", input.docKind);
    return request<WorkspaceDoc>("/workspace/docs", { method: "POST", body: form });
  },

  patchWorkspaceDoc: (
    id: string,
    patch: { folderId?: string | null; title?: string; organization?: string | null; ready?: boolean },
  ) =>
    request<WorkspaceDoc>(`/workspace/docs/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(patch),
    }),

  deleteWorkspaceDoc: (id: string) =>
    request<{ deleted: boolean }>(`/workspace/docs/${encodeURIComponent(id)}`, {
      method: "DELETE",
    }),

  createTextDoc: (input: {
    title: string;
    text: string;
    organization?: string;
    folderId?: string;
    docKind?: string;
  }) =>
    request<WorkspaceDoc>("/workspace/docs/text", {
      method: "POST",
      body: JSON.stringify(input),
    }),

  patchTextDoc: (id: string, text: string) =>
    request<WorkspaceDoc>(`/workspace/docs/${encodeURIComponent(id)}/text`, {
      method: "PATCH",
      body: JSON.stringify({ text }),
    }),

  workspaceFileUrl: (id: string) =>
    `/api/workspace/docs/${encodeURIComponent(id)}/file`,

  matchJd: async (jd: string) =>
    asList<JdRequirement>(await request<unknown>("/workspace/match", {
      method: "POST",
      body: JSON.stringify({ jd }),
    })),
};
