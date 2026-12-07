/**
 * Endpoint group extracted verbatim from the former single-file client.
 * `lib/api.ts` composes these groups into the public `api` object.
 */

import type { Company } from "./types";
import { request, asList } from "./transport";

export const companyEndpoints = {
  companies: async () => asList<Company>(await request<unknown>("/companies")),

  createCompany: (input: {
    name: string;
    website?: string | null;
    notes?: string | null;
    tier?: string | null;
  }) =>
    request<Company>("/companies", { method: "POST", body: JSON.stringify(input) }),

  patchCompany: (
    id: string,
    patch: { website?: string | null; notes?: string | null; tier?: string | null },
  ) =>
    request<Company>(`/companies/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(patch),
    }),
};
