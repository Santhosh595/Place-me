/**
 * Typed client over the Rust API — public barrel.
 *
 * Implementation lives in `lib/api/`:
 * - `transport.ts` — ApiError, the single fetch wrapper, envelope helpers
 * - `types.ts` — wire shapes mirroring the Rust serde structs
 * - `*Endpoints.ts` — verbatim endpoint groups composed below
 *
 * Existing `from "@/lib/api"` imports keep working unchanged. Every call goes
 * to a same-origin `/api/...` path; `next.config.ts` forwards that prefix to
 * the backend, so the browser never needs the backend's address.
 */

export { ApiError, asList, asPage, describeError } from "./api/transport";
export * from "./api/types";

import { agentEndpoints } from "./api/agentEndpoints";
import { appEndpoints } from "./api/appEndpoints";
import { applicationEndpoints } from "./api/applicationEndpoints";
import { authEndpoints } from "./api/authEndpoints";
import { collegeEndpoints } from "./api/collegeEndpoints";
import { companyEndpoints } from "./api/companyEndpoints";
import { coreEndpoints } from "./api/coreEndpoints";
import { doctorEndpoints } from "./api/doctorEndpoints";
import { gapEndpoints } from "./api/gapEndpoints";
import { growthEndpoints } from "./api/growthEndpoints";
import { hackathonEndpoints } from "./api/hackathonEndpoints";
import { milestoneEndpoints } from "./api/milestoneEndpoints";
import { miscEndpoints } from "./api/miscEndpoints";
import { overviewEndpoints } from "./api/overviewEndpoints";
import { profileDocEndpoints } from "./api/profileDocEndpoints";
import { providerEndpoints } from "./api/providerEndpoints";
import { reminderEndpoints } from "./api/reminderEndpoints";
import { resourceEndpoints } from "./api/resourceEndpoints";
import { roadmapEndpoints } from "./api/roadmapEndpoints";
import { runEndpoints } from "./api/runEndpoints";
import { skillEndpoints } from "./api/skillEndpoints";
import { sourceEndpoints } from "./api/sourceEndpoints";
import { updateEndpoints } from "./api/updateEndpoints";
import { workspaceEndpoints } from "./api/workspaceEndpoints";

export const api = {
  ...coreEndpoints,
  ...agentEndpoints,
  ...authEndpoints,
  ...updateEndpoints,
  ...runEndpoints,
  ...overviewEndpoints,
  ...applicationEndpoints,
  ...providerEndpoints,
  ...sourceEndpoints,
  ...roadmapEndpoints,
  ...hackathonEndpoints,
  ...collegeEndpoints,
  ...growthEndpoints,
  ...milestoneEndpoints,
  ...skillEndpoints,
  ...doctorEndpoints,
  ...profileDocEndpoints,
  ...gapEndpoints,
  ...resourceEndpoints,
  ...companyEndpoints,
  ...reminderEndpoints,
  ...workspaceEndpoints,
  ...appEndpoints,
  ...miscEndpoints,
};
