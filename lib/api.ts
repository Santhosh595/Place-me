/**
 * One small typed client over the Rust API.
 *
 * Every call goes to a same-origin `/api/...` path. `next.config.ts` forwards
 * that prefix to the backend, so the browser never needs the backend's address
 * and there is no CORS surface.
 *
 * The client is deliberately tolerant about envelopes: the list endpoint has
 * returned both a bare array and `{ items }` across versions, and a page that
 * renders nothing because it guessed the wrapper wrong is worse than one that
 * accepts either. Shapes are otherwise typed and are NOT invented here — each
 * type below mirrors a `*Wire` struct in `crates/api`.
 */

export class ApiError extends Error {
  readonly status: number;
  readonly code: string | null;
  constructor(status: number, message: string, code: string | null = null) {
    super(message);
    this.status = status;
    this.code = code;
    this.name = "ApiError";
  }
}

const BASE = "/api";

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  let res: Response;
  try {
    res = await fetch(`${BASE}${path}`, {
      ...init,
      headers: {
        ...(typeof init?.body === "string" ? { "content-type": "application/json" } : {}),
        ...init?.headers,
      },
      cache: "no-store",
    });
  } catch (cause) {
    throw new ApiError(0, cause instanceof Error ? cause.message : "network request failed");
  }

  if (!res.ok) {
    let detail = res.statusText;
    let code: string | null = null;
    try {
      const body = (await res.json()) as { error?: { message?: string; code?: string } };
      detail = body.error?.message ?? detail;
      code = body.error?.code ?? null;
    } catch {
      /* non-JSON error body; keep the status text */
    }
    throw new ApiError(res.status, detail, code);
  }

  if (res.status === 204) return undefined as T;
  return (await res.json()) as T;
}

/** Accepts a bare array, `{ items }`, or `{ data }` — never guesses wrong. */
export function asList<T>(value: unknown): T[] {
  if (Array.isArray(value)) return value as T[];
  if (value && typeof value === "object") {
    const record = value as Record<string, unknown>;
    for (const key of ["items", "data", "rows", "results"]) {
      if (Array.isArray(record[key])) return record[key] as T[];
    }
  }
  return [];
}

/** Reads the cursor envelope without discarding it. */
export function asPage<T>(value: unknown): {
  items: T[];
  nextCursor: string | null;
  hasMore: boolean;
} {
  const items = asList<T>(value);
  const record =
    value && typeof value === "object" && !Array.isArray(value)
      ? (value as Record<string, unknown>)
      : {};
  const nextCursor =
    typeof record.nextCursor === "string" && record.nextCursor.length > 0
      ? record.nextCursor
      : null;
  return { items, nextCursor, hasMore: Boolean(record.hasMore) || Boolean(nextCursor) };
}

/* ------------------------------------------------------------------ shapes */

export type Health = { status?: string; ok?: boolean; version?: string };

/**
 * The Rust wire types share `#[serde(rename_all = "camelCase")]`, so every
 * field below is camelCase on the wire. Measured against `/api/mission` and
 * `/api/opportunities/closing-soon`, not assumed.
 */
export type CombinedStreak = {
  source?: string;
  current?: number;
  longest?: number;
  activeToday?: boolean;
  [key: string]: unknown;
};

export type ProgressSummary = {
  streak: CombinedStreak;
  totals: [string, number][];
  today: string;
};

export type Opportunity = {
  id: string;
  type?: string;
  title: string;
  organizer: string;
  companyName: string;
  companyNameKnown: boolean;
  url: string;
  deadlineAt: string | null;
  daysLeft: number | null;
  location: string | null;
  remote: boolean;
  bucket?: "india" | "remote" | "international" | string;
  prize: string | null;
  eligibility: string | null;
  skills: string[];
  source: string;
};

export type MissionTask = {
  kind: string;
  key: string;
  target: unknown;
  title: string;
  due: string | null;
  estimateMinutes: number;
  postponedCount: number;
  daysUntilDue: number | null;
  why?: string;
  action?: string;
  href?: string;
  isEvent: boolean;
  done: boolean;
};

export type Mission = {
  date: string;
  availableMinutes: number;
  tasks: MissionTask[];
  plannedMinutes: number;
  deferred: number;
  nothingToDo: boolean;
  minuteOptions: number[];
};

export type Goal = {
  id: string;
  title: string;
  metric: string;
  target: number;
  periodStart: string;
  periodEnd: string;
  progress: number;
  updatedAt: string;
};

export type AgentUsage = { day: string; calls: number; cap: number };

export type PageAgentPage = { key: string; title: string; focus: string };

export type PageAssistReply = {
  page: string;
  reply: string;
  model: string;
  finishReason?: string;
};

export type Provider = {
  id: string;
  label: string;
  model: string;
  preset?: string;
  enabled?: boolean;
  has_key?: boolean;
  is_local?: boolean;
  key_hint?: string | null;
  fallback_models?: string[];
  base_url?: string;
  isLocal?: boolean;
  keyHint?: string | null;
  fallbackModels?: string[];
  baseUrl?: string;
};

export type AgentSettings = {
  activeProviderId: string | null;
  externalConsent: boolean;
  sharePersonalDetails: boolean;
  timeoutSecs: number;
  dailyCallCap?: number;
};

export type AuthStatus = {
  enabled: boolean;
  authenticated: boolean;
};

export type AgentRun = {
  id: string;
  status: "running" | "waiting" | "done" | "error" | "cancelled" | string;
  kind?: string;
  sessionId?: string | null;
  model?: string | null;
  output?: { content?: string; model?: string } | null;
  error?: string | null;
  createdAt?: string;
  updatedAt?: string;
  finishedAt?: string | null;
};

export type AgentSession = {
  id: string;
  agent: string;
  title: string;
  createdAt: string;
  updatedAt: string;
  runCount: number;
  lastRunId: string | null;
  lastStatus: string | null;
};

export type AgentSessionDetail = {
  session: AgentSession;
  runs: AgentRun[];
};

export type AgentSchedule = {
  id: string;
  name: string;
  prompt: string;
  cron: string;
  enabled: boolean;
  exclude: string[];
  nextRunAt: string | null;
  lastRunAt: string | null;
  lastRunId: string | null;
  lastRunStatus: string | null;
  lastError: string | null;
  createdAt: string;
  updatedAt: string;
};

export type ContentPlatform = {
  platform: string;
  label: string;
  mode: "api" | "manual" | string;
  composeUrl: string;
  audience: string;
  env: string[];
  ready: boolean;
  enabled: boolean;
  handle: string | null;
  notes: string | null;
  updatedAt: string;
};

export type ContentPost = {
  id: string;
  batchId: string;
  platform: string;
  kind: string;
  title: string;
  body: string;
  mediaNote: string | null;
  mediaUrl: string | null;
  mediaPath: string | null;
  mediaKind: "image" | "video" | string | null;
  mediaName: string | null;
  link: string | null;
  scheduledFor: string | null;
  status: "draft" | "approved" | "published" | "skipped" | "failed" | string;
  externalUrl: string | null;
  error: string | null;
  publishAttempts: number;
  createdAt: string;
  updatedAt: string;
};

export type ContentBatch = {
  id: string;
  weekStart: string;
  status: "draft" | "approved" | "archived" | string;
  brief: string;
  model: string | null;
  manual: boolean;
  createdAt: string;
  approvedAt: string | null;
  posts: ContentPost[];
};

export type ContentMedia = {
  path: string;
  url: string;
  kind: "image" | "video" | string;
  name: string;
  bytes: number;
};

export type ContentSchedule = {
  id: string;
  name: string;
  brief: string;
  cron: string;
  enabled: boolean;
  nextRunAt: string | null;
  lastRunAt: string | null;
  lastBatchId: string | null;
  lastError: string | null;
  createdAt: string;
  updatedAt: string;
};

export type GmailStatus = {
  configured: boolean;
  connected: boolean;
  credentialSource: "stored" | "environment" | "none" | string;
  clientId: string | null;
  redirectUri: string | null;
  tokenStorage: string;
  scopes: string[];
  env: string[];
  message: string;
  expiresAt: string | null;
};

export type GmailConnect = {
  authUrl: string;
  state: string;
};

export type GmailMessage = {
  id: string;
  threadId: string | null;
  subject: string;
  from: string;
  date: string | null;
  snippet: string;
  receivedAt: string | null;
  labels: string[];
};

export type GmailMessages = {
  messages: GmailMessage[];
  count: number;
};

export type UpdateStatus = {
  available: boolean;
  repo: string;
  version: string;
  commit: string | null;
  latest: string | null;
  branch: string | null;
  upstream: string | null;
  dirty: boolean;
  behind: number;
  ahead: number;
  commits: string[];
  checkedAt: string;
  autoUpdate: boolean;
  selfUpdate: boolean;
  updateCommand: string;
  error: string | null;
};

export type UpdateApply = {
  started: boolean;
  log: string;
  message: string;
};

export type AgentMemory = {
  id: string;
  kind: "preference" | "fact" | "decision" | "focus" | "follow_up" | string;
  content: string;
  sourceRunId: string | null;
  createdAt: string;
  updatedAt: string;
};

export type AgentStep = {
  kind: "user" | "assistant" | "tool" | string;
  text?: string;
  name?: string;
  status?: string;
  arguments?: unknown;
  result?: unknown;
  model?: string;
  toolCalls?: { id?: string; name: string; arguments?: unknown }[];
};

export type ApplicationHistoryEntry = {
  id: string;
  kind: string;
  summary: string;
  happenedAt: string;
};

export type Application = {
  id: string;
  opportunityId: string | null;
  company: string;
  companyName: string;
  companyNameKnown: boolean;
  role: string;
  status: string;
  appliedAt: string | null;
  source: string | null;
  resumeVariantId: string | null;
  nextStep: string | null;
  nextStepAt: string | null;
  notes: string | null;
  links: string[];
  createdAt: string;
  updatedAt: string;
  forced?: boolean;
};


export type BrowserSite = {
  id: string;
  label: string;
  submitSupported: boolean;
  connected: boolean;
  origin: string | null;
  savedAt: string | null;
  loginOpen: boolean;
};

export type BrowserDraft = {
  id: string;
  site: string;
  siteLabel?: string;
  ref: string;
  title: string;
  url: string;
  finalUrl?: string;
  screenshot: string | null;
  screenshotUrl?: string;
  status: string;
  createdAt: string;
  expiresAt: string;
  missing: number | { label: string; required?: boolean }[];
  filled?: string[];
  failed?: { label: string; reason: string }[];
  manual?: { index: number; label: string; reason: string }[];
  sensitive?: { index: number; label: string; required: boolean }[];
  submitSupported?: boolean;
  application?: { id: string; company: string; role: string; status?: string };
};

export type BrowserStatus = {
  running: boolean;
  keySource?: string;
  headless?: boolean;
  error?: string;
  sites: BrowserSite[];
  drafts: BrowserDraft[];
};

export type BrowserQueueJob = {
  id: string;
  kind: string;
  payload: {
    applicationId?: string | null;
    site?: string | null;
    url?: string | null;
    includePhone?: boolean;
  };
  state: string;
  runAt: string;
  attempts: number;
  lastError: string | null;
  createdAt: string;
};

export type BrowserSubmitResult = {
  ok: boolean;
  confirmed: boolean;
  reason?: string | null;
  finalUrl?: string;
  title?: string;
  screenshot?: string | null;
  screenshotUrl?: string | null;
  beforeScreenshot?: string | null;
  beforeScreenshotUrl?: string | null;
  button?: string;
  missing?: { label: string }[];
  application?: { id: string; status: string };
};

export type PrivateBrowserSite = {
  id: string;
  label: string;
  startUrl: string;
  connected: boolean;
  origin: string | null;
  savedAt: string | null;
  loginOpen: boolean;
};

export type PrivateBrowserAction = {
  id: string;
  action: string;
  selector: string | null;
  text: string | null;
  key: string | null;
  url: string | null;
  amount: number | null;
  valuePreview: string | null;
  reason: string;
  createdAt: string;
};

export type PrivateBrowserRun = {
  id: string;
  site: string;
  siteLabel: string;
  url: string;
  finalUrl: string;
  title: string;
  screenshot: string | null;
  screenshotUrl?: string;
  status: string;
  agentAccess: boolean;
  pendingAction: PrivateBrowserAction | null;
  createdAt: string;
  expiresAt: string;
};

export type PrivateBrowserAudit = {
  at: string;
  event: string;
  site?: string;
  run?: string;
  action?: string;
  reason?: string;
  enabled?: boolean;
};

export type PrivateBrowserStatus = {
  running: boolean;
  keySource?: string;
  headless?: boolean;
  error?: string;
  sites: PrivateBrowserSite[];
  runs: PrivateBrowserRun[];
  audit: PrivateBrowserAudit[];
};

export type PrivateBrowserSnapshot = {
  run: PrivateBrowserRun;
  page: {
    title: string;
    url: string;
    body: string;
    controls?: {
      index: number;
      tag: string;
      type: string;
      label: string;
      aria: string;
      placeholder: string;
      name: string;
      id: string;
      required: boolean;
      disabled: boolean;
    }[];
  };
};

export type Milestone = {
  id: string;
  position: number;
  title: string;
  description: string;
  tag: string;
  weekStart: number | null;
  weekEnd: number | null;
  status: string;
  definitionOfDone: string;
  evidenceUrl: string | null;
  skillId: string | null;
  completedAt: string | null;
  weekLabel: string;
};

export type Roadmap = {
  milestones: Milestone[];
  completed: number;
  total: number;
  empty: boolean;
};

export type Skill = {
  id: string;
  name: string;
  category: string;
  status: string;
  level: number;
  targetDate: string | null;
  notes: string | null;
  source: string;
  completedAt: string | null;
};

export type SkillGap = { name: string; demand: number; owned: boolean; priority: number };

export type Perk = {
  id: string;
  title: string;
  category: string;
  description: string;
  offerUrl: string;
  sourceUrl: string;
  isStudent: boolean;
  postedAt: string;
};

export type Profile = {
  id: string;
  name: string;
  college: string;
  targetRoles: string[];
  targetLocations: string[];
  remoteOk: boolean;
  timezone: string;
  graduationYear: number | null;
};

export type Preferences = {
  schemaVersion: number;
  template: string;
  themeId: string;
  motion: string;
  colorMode: string;
  timezone: string;
  today: string;
};

export type VerifyReport = {
  ok: boolean;
  counts: Record<string, number>;
  sourceHealth: [string, string][];
  searchConsistent: boolean;
  problems: string[];
};

export type Heatmap = {
  from: string;
  to: string;
  activeDays: number;
  days: { date: string; total: number; perSource: [string, number][] }[];
};

export type Streak = {
  source: string;
  current: number;
  longest: number;
  activeToday: boolean;
};

export type ResumeDoc = {
  contact: { name: string; email: string; links: string[] };
  generatedAt: string;
  schemaVersion: number;
  sections: { title: string; entries: { title: string; detail?: string | null }[] }[];
};

export type TrustVerdict = "safe" | "cautious" | "suspicious" | "scam";

export type TrustReason = { code: string; weight: number; detail: string };

export type DomainReport = {
  domain: string;
  ageDays: number | null;
  privacyRedacted: boolean;
  hasMx: boolean | null;
  hasSpf: boolean | null;
  hasDmarc: boolean | null;
  reachable: boolean;
  certValid: boolean;
  finalUrl: string | null;
  redirectCount: number;
  status: number | null;
  findings: TrustReason[];
};

export type TrustAnalysis = {
  verdict: TrustVerdict;
  score: number;
  reasons: TrustReason[];
  explanation: string;
  checkedAt: string;
  domain: DomainReport | null;
  domainIncomplete: boolean;
};

export type QuarantineItem = {
  opportunityId: string;
  score: number;
  verdict: TrustVerdict;
  reasons: TrustReason[];
  checkedAt: string;
  quarantined: boolean;
  blockedDomain?: string;
  title?: string;
  company?: string;
  url?: string;
};

export type BlockedDomain = {
  domain: string;
  reason: string | null;
  sourceOpportunityId: string | null;
  addedAt: string;
  addedBy: string;
};

export type TrustReport = {
  id: string;
  opportunityId?: string;
  url?: string;
  domain?: string;
  score: number;
  verdict: TrustVerdict;
  reasons: TrustReason[];
  explanation: string;
  source: string;
  checkedAt: string;
};

export type RecheckResult = {
  checked: number;
  movedToQuarantine: number;
  released: number;
};

export type ScoreComponent = {
  name: string;
  contribution: number;
  weight: number;
  raw: number;
  reason: string;
};

export type ScoreBreakdown = { total: number; components: ScoreComponent[] };

export type OpportunityDetail = Opportunity & {
  canonicalUrl?: string;
  startsAt?: string | null;
  endsAt?: string | null;
  status?: string;
  relevanceScore?: number | null;
  verified?: string;
  firstSeenAt?: string;
  lastSeenAt?: string;
  postedAt?: string | null;
  country?: string | null;
  postedDaysAgo?: number | null;
  trust?: { verdict: string; score: number } | null;
};

export type ApplicationInput = {
  opportunityId?: string | null;
  company: string;
  role: string;
  status?: string;
  appliedAt?: string | null;
  source?: string | null;
  resumeVariantId?: string | null;
  nextStep?: string | null;
  nextStepAt?: string | null;
  notes?: string | null;
  links?: string[];
};

export type ApplicationPatch = {
  status?: string;
  force?: boolean;
  appliedAt?: string | null;
  source?: string | null;
  resumeVariantId?: string | null;
  nextStep?: string | null;
  nextStepAt?: string | null;
  notes?: string | null;
  links?: string[];
};

export type ProviderPreset = {
  id: string;
  label: string;
  baseUrl: string;
  isLocal: boolean;
  defaultModel: string;
  note: string;
};

export type ProviderInput = {
  preset: string;
  label: string;
  baseUrl?: string;
  model?: string;
  apiKey?: string;
  isLocal?: boolean;
  enabled?: boolean;
  fallbackModels?: string[];
};

export type ProviderPatch = Partial<{
  label: string;
  baseUrl: string;
  model: string;
  apiKey: string;
  clearKey: boolean;
  isLocal: boolean;
  enabled: boolean;
  fallbackModels: string[];
}>;

export type ProviderTest = {
  ok: boolean;
  latencyMs: number;
  model?: string;
  error?: string;
};

export type SourceKind = {
  id: string;
  label: string;
  blurb: string;
  needsAuth: boolean;
  configFields: { key: string; label: string; placeholder: string; secret: boolean }[];
};

export type PipelineSource = {
  id: string;
  name: string;
  type: string;
  enabled: boolean;
  schedule: string;
  health: string;
  hasData: boolean;
  lastRunAt: string | null;
  lastOkAt: string | null;
  lastError: string | null;
  consecutiveFailures: number;
  collected: number;
  nextRunAt: string | null;
};

export type PipelineSources = {
  sources: PipelineSource[];
  counters: { total: number; enabled: number; failing: number; collected: number };
};

export type SyncAllResult = {
  sources: number;
  queued: number;
  expiredDeleted: number;
  expiredKept: number;
  jobs: string[];
};

export type QuickStartResult = SyncAllResult & {
  created: number;
  reenabled: number;
};

export type RoadmapTemplate = {
  id: string;
  name: string;
  summary: string;
  milestones: {
    title: string;
    description: string;
    tag: string;
    weekStart: number | null;
    weekEnd: number | null;
    definitionOfDone: string;
  }[];
};

export type SearchHit = {
  kind: string;
  id: string;
  title: string;
  snippet: string;
  url: string | null;
};

export type SearchResponse = { query: string; hits: SearchHit[]; total: number };

export type DoctorReport = {
  generatedAt: string;
  databaseOk: boolean;
  migrationsCurrent: boolean;
  verifyOk: boolean;
  verifyProblems: string[];
  counts: Record<string, number>;
  sourceIssues: {
    id: string;
    name: string;
    health: string;
    lastError: string | null;
    consecutiveFailures: number;
  }[];
  jobIssues: {
    id: string;
    kind: string;
    state: string;
    attempts: number;
    lastError: string | null;
  }[];
  log: {
    lines: { at: string; level: string; message: string }[];
    truncated: boolean;
  };
};

export type AuditEntry = {
  id: number;
  at: string;
  actor: string;
  action: string;
  entity: string;
  entityId: string;
  diff: unknown;
};

export type Delivery = {
  id: string;
  channel: string;
  kind: string;
  payloadHash: string;
  status: string;
  error: string | null;
  sentAt: string | null;
};

export type JobRow = {
  id: string;
  kind: string;
  state: string;
  runAt: string;
  attempts: number;
  lastError: string | null;
  createdAt: string;
};

export type Jobs = { jobs: JobRow[]; depth: number };

export type RejectRow = {
  id: string;
  sourceId: string;
  reason: string;
  detail: string | null;
  raw: unknown;
  at: string;
};

export type Digest = {
  kind: string;
  title: string;
  items: { label: string; url: string; detail: string | null }[];
  generatedAt: string;
};

export function describeError(error: ApiError | Error): string {
  const status = error instanceof ApiError ? error.status : 0;
  return `${status ? `HTTP ${status} · ` : ""}${error.message}`;
}


/* --------------------------------------------------- profile + resume docs */

export type ProfileEntry = {
  id: string;
  title: string;
  subtitle: string;
  detail: string;
  start: string;
  end: string;
  ongoing: boolean;
  marks: string;
  marksKind: string;
  uploadId: string | null;
  include: boolean;
};

export type ResumeProfileDoc = {
  schemaVersion: number;
  about: string;
  contact: {
    name: string;
    email: string;
    phone: string;
    phoneInclude: boolean;
    links: string[];
    photoUploadId: string | null;
  };
  sections: Record<string, ProfileEntry[]>;
};

export type ProfileUpload = {
  id: string;
  original_name?: string;
  stored_name?: string;
  mime: string;
  size_bytes?: number;
  created_at?: string;
  originalName?: string;
  storedName?: string;
  sizeBytes?: number;
  createdAt?: string;
};

export type HackathonStatus = "planned" | "participating" | "completed";
export type HackathonMode = "in-person" | "virtual" | "hybrid";

export type Hackathon = {
  id: string;
  name: string;
  status: HackathonStatus;
  mode: HackathonMode;
  location: string | null;
  startDate: string | null;
  endDate: string | null;
  role: string | null;
  projectName: string | null;
  repoUrl: string | null;
  demoUrl: string | null;
  techStack: string | null;
  team: string | null;
  outcome: string | null;
  summary: string | null;
  highlights: string | null;
  resumeEntryId: string | null;
  createdAt: string;
  updatedAt: string;
  statusLabel: string;
  modeLabel: string;
  dateLabel: string;
  resumeAdded: boolean;
};

export type HackathonInput = {
  name: string;
  status: HackathonStatus;
  mode: HackathonMode;
  location?: string | null;
  startDate?: string | null;
  endDate?: string | null;
  role?: string | null;
  projectName?: string | null;
  repoUrl?: string | null;
  demoUrl?: string | null;
  techStack?: string | null;
  team?: string | null;
  outcome?: string | null;
  summary?: string | null;
  highlights?: string | null;
};

export type HackathonList = {
  items: Hackathon[];
  counts: { total: number; planned: number; participating: number; completed: number };
};

export type CollegeField = {
  field: string;
  extractedValue: string | null;
  value: string | null;
  evidence: string | null;
  corrected: boolean;
};

export type CollegeSubject = {
  id: string;
  semester: string | null;
  code: string | null;
  name: string | null;
  attendance: string | null;
  internalMarks: string | null;
  externalMarks: string | null;
  totalMarks: string | null;
  maxMarks: string | null;
  grade: string | null;
  credits: string | null;
  evidence: string | null;
  extracted: Record<string, unknown> | null;
  corrected: boolean;
};

export type CollegeSubjectInput = Omit<CollegeSubject, "evidence" | "extracted" | "corrected">;

export type CollegeSummary = {
  attendancePercent: number | null;
  attendanceSource: string | null;
  sgpa: number | null;
  cgpa: number | null;
  backlogCount: number | null;
  backlogSource: string | null;
  creditsEarned: number | null;
  creditsSource: string | null;
};

export type CollegeRecord = {
  id: string;
  sourceDocId: string | null;
  sourceTitle: string | null;
  extractionMethod: "text-layer" | "ocr" | "none" | string;
  extractionNote: string | null;
  rawTextChars: number;
  resumeEntryId: string | null;
  createdAt: string;
  updatedAt: string;
  resumeAdded: boolean;
  fields: CollegeField[];
  subjects: CollegeSubject[];
  summary: CollegeSummary;
};

export type CollegeList = { items: CollegeRecord[] };

export const GROWTH_KINDS = [
  "brag",
  "resume_variant",
  "star_story",
  "interview_drill",
  "follow_up",
  "contact",
  "referral",
  "company_dossier",
  "skill_evidence",
  "learning_task",
  "case_study",
  "github_audit",
  "public_profile",
  "offer",
  "career_path",
  "weekly_review",
  "commitment",
] as const;

export type GrowthKind = (typeof GROWTH_KINDS)[number];

export type GrowthItem = {
  id: string;
  kind: GrowthKind;
  title: string;
  status: "open" | "active" | "done" | "archived";
  dueDate: string | null;
  company: string | null;
  role: string | null;
  url: string | null;
  tags: string[];
  data: Record<string, unknown>;
  createdAt: string;
  updatedAt: string;
};

export type GrowthInput = {
  kind: GrowthKind;
  title: string;
  status?: GrowthItem["status"];
  dueDate?: string | null;
  company?: string | null;
  role?: string | null;
  url?: string | null;
  tags?: string[];
  data?: Record<string, unknown>;
};

export type GrowthKindMeta = {
  kind: GrowthKind;
  label: string;
  description: string;
};

export type GrowthKindCount = GrowthKindMeta & { count: number };

export type GrowthFunnel = {
  total: number;
  wishlist: number;
  applied: number;
  oa: number;
  interview: number;
  offer: number;
  rejected: number;
  withdrawn: number;
  responseRate: number | null;
  interviewRate: number | null;
  offerRate: number | null;
};

export type GrowthVariantPerformance = {
  variantId: string;
  title: string;
  applications: number;
  responses: number;
  interviews: number;
  offers: number;
};

export type GrowthSourcePerformance = {
  source: string;
  applications: number;
  responses: number;
  interviews: number;
  offers: number;
};

export type GrowthStaleApplication = {
  id: string;
  company: string;
  role: string;
  status: string;
  ageDays: number;
  nextStepAt: string | null;
};

export type GrowthOverview = {
  today: string;
  totalItems: number;
  countsByKind: GrowthKindCount[];
  byStatus: { open: number; active: number; done: number; archived: number };
  overdue: GrowthItem[];
  upcoming: GrowthItem[];
  funnel: GrowthFunnel;
  variantPerformance: GrowthVariantPerformance[];
  unassignedApplications: number;
  sourcePerformance: GrowthSourcePerformance[];
  unattributedApplications: number;
  staleApplications: GrowthStaleApplication[];
  bragThisWeek: number;
  openLearningTasks: number;
  offers: GrowthItem[];
  digest: string[];
};

export type GrowthShare = { text: string; profileId: string; updatedAt: string };

export type ResumeTailorSuggestion = {
  section: string;
  title: string;
  score: number;
  matched: string[];
};

export type ResumeTailorResult = {
  keywords: string[];
  matched: string[];
  missing: string[];
  coveragePercent: number | null;
  suggestions: ResumeTailorSuggestion[];
};

export type ResumeTemplateMeta = {
  id: string;
  name: string;
  atsSafe: boolean;
  description: string;
};

export type AtsFinding = { code: string; message: string; severity: "error" | "warning" | string };

export type AtsCheck = {
  template: ResumeTemplateMeta;
  report: { ok: boolean; findings: AtsFinding[] };
};

/* ------------------------------------------------------------- gap analyzer */

export type GapSkillState = "demonstrated" | "claimed" | "missing";

export type GapSkillRow = {
  skill: string;
  category: string | null;
  state: GapSkillState;
  evidence: string | null;
  mentions: number;
};

export type GapAnalysis = {
  required: GapSkillRow[];
  unrecognized: { term: string; mentions: number }[];
  demonstrated: number;
  claimed: number;
  missing: number;
  coverageNumerator: number;
  coverageDenominator: number;
  coveragePercent: number;
  evidenceNumerator: number;
  evidenceDenominator: number;
  evidencePercent: number;
  coverageFormula: string;
  evidenceFormula: string;
};

export type GapAnalyzeResult = GapAnalysis & {
  nextActions: string[];
  sources: { skillsConsidered: number; skillsDone: number; resourcesConsidered: number };
};

export type GapSummary = {
  required: number;
  demonstrated: number;
  claimed: number;
  missing: number;
  coveragePercent: number;
  evidencePercent: number;
  hasAnalysis: boolean;
};

export type CustomGapSkill = { id: string; canonical: string; aliases: string[] };

/* ---------------------------------------------------------------- resources */

export type Resource = {
  id: string;
  url: string;
  title: string;
  description: string | null;
  type: string;
  skillTags: string[];
  status: string;
  favicon: string | null;
  lastCheckedAt: string | null;
  linkOk: boolean | null;
  createdAt: string;
  updatedAt: string;
};

/* ----------------------------------------------------------------- companies */

export type Company = {
  id: string;
  name: string;
  website: string | null;
  notes: string | null;
  tier: string | null;
  appliedCount: number;
  createdAt: string;
  updatedAt: string;
};

/* ----------------------------------------------------------------- reminders */

export type Reminder = {
  id: string;
  targetType: string;
  targetId: string;
  dueAt: string;
  channel: string;
  status: string;
  attempts: number;
  lastError: string | null;
  dedupeKey: string;
  createdAt: string;
  updatedAt: string;
};

/* ----------------------------------------------------------------- workspace */

export type WorkspaceFolder = {
  id: string;
  name: string;
  builtin: boolean;
  created_at: string;
};

export type WorkspaceDoc = {
  id: string;
  folder_id: string | null;
  title: string;
  organization: string | null;
  storage_path: string;
  doc_kind: string;
  bytes: number;
  extracted_text: string | null;
  extracted_len: number;
  created_at: string;
  updated_at: string;
  ready: boolean;
};

export type JdEvidence = {
  doc_id: string;
  title: string;
  doc_kind: string;
  matched_terms: string[];
  excerpt: string;
};

export type JdRequirement = {
  id: number;
  text: string;
  evidence: JdEvidence[];
  unread_docs: number;
};

/* ---------------------------------------------------------------- apps */

export type AppEntry = {
  id: string;
  name: string;
  category: string;
  webUrl: string;
  appScheme?: string | null;
  icon?: string;
  builtin?: boolean;
};

export type FrequentApp = {
  appId: string;
  kind: string;
  name: string;
  opens: number;
  lastOpened: string | null;
};

export type AppsView = {
  builtin: AppEntry[];
  custom: AppEntry[];
  frequent: FrequentApp[];
  totalOpens: number;
  handoverGraceMs: number;
  categories: string[];
};

/* ------------------------------------------------------------ misc wire */

export type ImportReport = {
  accepted: number;
  rejected: { row: number; reason: string }[];
};

export type OfferAnalysis = {
  verdict: TrustVerdict;
  score: number;
  reasons: TrustReason[];
  explanation: string;
  checkedAt: string;
  domainIncomplete: boolean;
  detectedType: string;
  extraction: string;
  lowConfidence: boolean;
  charactersRead: number;
  text: string;
  stored: boolean;
};

export type ProviderModels = { models: string[]; fetchedAt: string };

/* --------------------------------------------------------------- endpoints */

export const api = {
  health: () => request<Health>("/health"),

  progressSummary: () => request<ProgressSummary>("/progress/summary"),

  goals: async () => asList<Goal>(await request<unknown>("/progress/goals")),

  createGoal: (input: {
    title: string;
    metric: string;
    target: number;
    periodStart: string;
    periodEnd: string;
  }) =>
    request<Goal>("/progress/goals", { method: "POST", body: JSON.stringify(input) }),

  deleteGoal: (id: string) =>
    request<void>(`/progress/goals/${encodeURIComponent(id)}`, { method: "DELETE" }),

  mission: (minutes?: number) =>
    request<Mission>(`/mission${minutes ? `?minutes=${minutes}` : ""}`),

  missionDone: (kind: string, target: unknown) =>
    request<{ recorded: boolean; refId: string }>(
      `/mission/tasks/${encodeURIComponent(kind)}/done`,
      { method: "POST", body: JSON.stringify({ target }) },
    ),

  opportunities: async (limit = 24) =>
    asList<Opportunity>(await request<unknown>(`/opportunities?limit=${limit}`)),

  /**
   * Every listed role, not just the first page.
   *
   * The feed is cursor-paged and the page cap is 200; asking once at 200 still
   * leaves a larger database truncated without saying so. This follows the
   * cursor to the end (bounded, and it refuses to loop on a repeated cursor) so
   * the count on the page is the count that exists.
   */
  allOpportunities: async () => {
    const byId = new Map<string, Opportunity>();
    const seenCursors = new Set<string>();
    let cursor: string | null = null;
    for (let page = 0; page < 12; page += 1) {
      const query = new URLSearchParams({ limit: "200" });
      if (cursor) query.set("cursor", cursor);
      const result = asPage<Opportunity>(
        await request<unknown>(`/opportunities?${query.toString()}`),
      );
      for (const item of result.items) byId.set(item.id, item);
      if (!result.hasMore || !result.nextCursor || seenCursors.has(result.nextCursor)) break;
      seenCursors.add(result.nextCursor);
      cursor = result.nextCursor;
    }
    return [...byId.values()];
  },

  closingSoon: async () =>
    asList<Opportunity>(await request<unknown>("/opportunities/closing-soon")),

  usage: () => request<AgentUsage>("/agent/usage"),

  providers: async () => asList<Provider>(await request<unknown>("/agent/providers")),

  pageAgentPages: async () => {
    const raw = await request<Record<string, unknown>>("/agent/pages");
    return Array.isArray(raw.pages) ? (raw.pages as PageAgentPage[]) : [];
  },

  pageAgentAsk: (input: { page: string; message: string; context: string }) =>
    request<PageAssistReply>("/agent/page", {
      method: "POST",
      body: JSON.stringify(input),
    }),

  settings: async () => {
    const raw = await request<Record<string, unknown>>("/agent/settings");
    return {
      activeProviderId: (raw.activeProviderId ?? raw.active_provider_id ?? null) as string | null,
      externalConsent: Boolean(raw.externalConsent ?? raw.external_consent ?? false),
      sharePersonalDetails: Boolean(
        raw.sharePersonalDetails ?? raw.share_personal_details ?? false,
      ),
      timeoutSecs: Number(raw.timeoutSecs ?? raw.timeout_secs ?? 60),
      dailyCallCap: Number(raw.dailyCallCap ?? raw.daily_call_cap ?? 200),
    } satisfies AgentSettings;
  },

  memories: async () => asList<AgentMemory>(await request<unknown>("/agent/memories")),

  createMemory: (input: { kind: string; content: string }) =>
    request<AgentMemory>("/agent/memories", {
      method: "POST",
      body: JSON.stringify(input),
    }),

  deleteMemory: (id: string) =>
    request<void>(`/agent/memories/${encodeURIComponent(id)}`, { method: "DELETE" }),

  schedules: async () => asList<AgentSchedule>(await request<unknown>("/agent/schedules")),

  createSchedule: (input: {
    name: string;
    prompt: string;
    cron: string;
    exclude: string[];
    enabled: boolean;
  }) =>
    request<AgentSchedule>("/agent/schedules", {
      method: "POST",
      body: JSON.stringify(input),
    }),

  updateSchedule: (
    id: string,
    input: Partial<{
      name: string;
      prompt: string;
      cron: string;
      exclude: string[];
      enabled: boolean;
    }>,
  ) =>
    request<AgentSchedule>(`/agent/schedules/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(input),
    }),

  deleteSchedule: (id: string) =>
    request<void>(`/agent/schedules/${encodeURIComponent(id)}`, { method: "DELETE" }),

  runSchedule: (id: string) =>
    request<AgentSchedule>(`/agent/schedules/${encodeURIComponent(id)}/run`, {
      method: "POST",
    }),

  gmailStatus: () => request<GmailStatus>("/integrations/gmail"),

  gmailConnect: () =>
    request<GmailConnect>("/integrations/gmail/connect", { method: "POST" }),

  gmailDisconnect: () =>
    request<{ connected: boolean }>("/integrations/gmail", { method: "DELETE" }),

  gmailMessages: (limit = 20, q?: string) => {
    const params = new URLSearchParams({ limit: String(limit) });
    if (q && q.trim()) params.set("q", q.trim());
    return request<GmailMessages>(`/integrations/gmail/messages?${params.toString()}`);
  },

  gmailSaveCredentials: (input: {
    clientId: string;
    clientSecret: string;
    redirectUri?: string;
  }) =>
    request<GmailStatus>("/integrations/gmail/credentials", {
      method: "PUT",
      body: JSON.stringify(input),
    }),

  gmailRemoveCredentials: () =>
    request<GmailStatus>("/integrations/gmail/credentials", { method: "DELETE" }),

  authStatus: () => request<AuthStatus>("/auth/status"),

  login: (password: string) =>
    request<AuthStatus>("/auth/login", {
      method: "POST",
      body: JSON.stringify({ password }),
    }),

  logout: () => request<void>("/auth/logout", { method: "POST" }),

  setPassword: (input: { currentPassword?: string; newPassword: string }) =>
    request<AuthStatus>("/auth/password", {
      method: "PUT",
      body: JSON.stringify(input),
    }),

  disableLock: (password: string) =>
    request<AuthStatus>("/auth/disable", {
      method: "POST",
      body: JSON.stringify({ password }),
    }),

  updateStatus: () => request<UpdateStatus>("/updates/status"),

  checkUpdates: () => request<UpdateStatus>("/updates/check", { method: "POST" }),

  applyUpdate: () => request<UpdateApply>("/updates/apply", { method: "POST" }),

  contentChannels: async () =>
    asList<ContentPlatform>(await request<unknown>("/content/channels")),

  updateContentChannel: (
    platform: string,
    input: { enabled?: boolean; handle?: string; notes?: string },
  ) =>
    request<ContentPlatform>(`/content/channels/${encodeURIComponent(platform)}`, {
      method: "PATCH",
      body: JSON.stringify(input),
    }),

  contentBatches: async () =>
    asList<ContentBatch>(await request<unknown>("/content/batches?limit=12")),

  contentBatch: (id: string) =>
    request<ContentBatch>(`/content/batches/${encodeURIComponent(id)}`),

  generateContentBatch: (input: {
    brief: string;
    days: number;
    platforms?: string[];
  }) =>
    request<ContentBatch>("/content/batches/generate", {
      method: "POST",
      body: JSON.stringify(input),
    }),

  approveContentBatch: (id: string) =>
    request<ContentBatch>(`/content/batches/${encodeURIComponent(id)}/approve`, {
      method: "POST",
    }),

  createContentPost: (input: {
    platform: string;
    kind: string;
    title: string;
    body: string;
    mediaNote?: string;
    mediaUrl?: string;
    mediaPath?: string;
    mediaKind?: string;
    mediaName?: string;
    link?: string;
    scheduledFor?: string;
    status?: string;
    publishNow?: boolean;
  }) =>
    request<ContentPost>("/content/posts", {
      method: "POST",
      body: JSON.stringify(input),
    }),

  contentQueue: async () =>
    asList<ContentPost>(await request<unknown>("/content/queue")),

  uploadContentMedia: (file: File) => {
    const body = new FormData();
    body.append("file", file);
    return request<ContentMedia>("/content/media", { method: "POST", body });
  },

  retryContentPost: (id: string) =>
    request<ContentPost>(`/content/posts/${encodeURIComponent(id)}/retry`, {
      method: "POST",
    }),

  updateContentPost: (
    id: string,
    input: Partial<{
      title: string;
      body: string;
      mediaNote: string;
      mediaUrl: string;
      mediaPath: string;
      mediaKind: string;
      mediaName: string;
      clearMedia: boolean;
      link: string;
      scheduledFor: string;
      status: string;
    }>,
  ) =>
    request<ContentPost>(`/content/posts/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(input),
    }),

  publishContentPost: (id: string) =>
    request<ContentPost>(`/content/posts/${encodeURIComponent(id)}/publish`, {
      method: "POST",
    }),

  markContentPostPublished: (id: string, externalUrl?: string) =>
    request<ContentPost>(`/content/posts/${encodeURIComponent(id)}/mark-published`, {
      method: "POST",
      body: JSON.stringify({ externalUrl: externalUrl || undefined }),
    }),

  contentSchedules: async () =>
    asList<ContentSchedule>(await request<unknown>("/content/schedules")),

  createContentSchedule: (input: {
    name: string;
    brief: string;
    cron: string;
    enabled: boolean;
  }) =>
    request<ContentSchedule>("/content/schedules", {
      method: "POST",
      body: JSON.stringify(input),
    }),

  updateContentSchedule: (
    id: string,
    input: Partial<{ name: string; brief: string; cron: string; enabled: boolean }>,
  ) =>
    request<ContentSchedule>(`/content/schedules/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(input),
    }),

  deleteContentSchedule: (id: string) =>
    request<void>(`/content/schedules/${encodeURIComponent(id)}`, { method: "DELETE" }),

  runContentSchedule: (id: string) =>
    request<ContentSchedule>(`/content/schedules/${encodeURIComponent(id)}/run`, {
      method: "POST",
    }),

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

  applications: async () => asList<Application>(await request<unknown>("/applications")),

  roadmap: () => request<Roadmap>("/roadmap"),

  skills: async () => asList<Skill>(await request<unknown>("/skills")),

  skillGap: async () => asList<SkillGap>(await request<unknown>("/skills/gap")),

  perks: async () => asList<Perk>(await request<unknown>("/perks")),

  profile: () => request<Profile>("/profile"),

  preferences: () => request<Preferences>("/preferences"),

  verify: () => request<VerifyReport>("/verify"),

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

  createApplication: (input: ApplicationInput) =>
    request<Application>("/applications", {
      method: "POST",
      body: JSON.stringify(input),
    }),

  patchApplication: (id: string, patch: ApplicationPatch) =>
    request<Application>(`/applications/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(patch),
    }),

  applicationHistory: async (id: string) =>
    asList<ApplicationHistoryEntry>(
      await request<unknown>(`/applications/${encodeURIComponent(id)}/history`),
    ),

  logApplicationTouchpoint: (id: string, note: string) =>
    request<void>(`/applications/${encodeURIComponent(id)}/history`, {
      method: "POST",
      body: JSON.stringify({ note }),
    }),

  deleteApplication: (id: string) =>
    request<void>(`/applications/${encodeURIComponent(id)}`, { method: "DELETE" }),

  providerPresets: async () =>
    asList<ProviderPreset>(await request<unknown>("/agent/providers/presets")),

  createProvider: (input: ProviderInput) =>
    request<Provider>("/agent/providers", {
      method: "POST",
      body: JSON.stringify(input),
    }),

  updateProvider: (id: string, patch: ProviderPatch) =>
    request<Provider>(`/agent/providers/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(patch),
    }),

  deleteProvider: (id: string) =>
    request<void>(`/agent/providers/${encodeURIComponent(id)}`, { method: "DELETE" }),

  testProvider: async (id: string) => {
    const raw = await request<Record<string, unknown>>(
      `/agent/providers/${encodeURIComponent(id)}/test`,
      { method: "POST" },
    );
    return {
      ok: Boolean(raw.ok),
      latencyMs: Number(raw.latencyMs ?? raw.latency_ms ?? 0),
      model: (raw.model as string | undefined) ?? undefined,
      error: (raw.error as string | undefined) ?? undefined,
    } satisfies ProviderTest;
  },

  saveAgentSettings: async (input: {
    activeProviderId: string | null;
    externalConsent: boolean;
    sharePersonalDetails: boolean;
    timeoutSecs: number;
    dailyCallCap: number;
  }) => {
    const raw = await request<Record<string, unknown>>("/agent/settings", {
      method: "PUT",
      body: JSON.stringify(input),
    });
    return {
      activeProviderId: (raw.activeProviderId ?? raw.active_provider_id ?? null) as string | null,
      externalConsent: Boolean(raw.externalConsent ?? raw.external_consent ?? false),
      sharePersonalDetails: Boolean(
        raw.sharePersonalDetails ?? raw.share_personal_details ?? false,
      ),
      timeoutSecs: Number(raw.timeoutSecs ?? raw.timeout_secs ?? 60),
      dailyCallCap: Number(raw.dailyCallCap ?? raw.daily_call_cap ?? 200),
    } satisfies AgentSettings;
  },

  pipelineSources: () => request<PipelineSources>("/pipeline/sources"),

  sourceKinds: async () =>
    asList<SourceKind>(await request<unknown>("/sources/kinds")),

  createSource: (input: {
    kind: string;
    name?: string;
    schedule?: string;
    config: Record<string, string>;
    enabled?: boolean;
  }) =>
    request<{ id: string; kind: string; name: string; schedule: string; enabled: boolean }>(
      "/sources",
      { method: "POST", body: JSON.stringify(input) },
    ),

  patchSource: (
    id: string,
    patch: { enabled?: boolean; schedule?: string; config?: Record<string, string> },
  ) =>
    request<unknown>(`/sources/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(patch),
    }),

  syncSource: (id: string) =>
    request<unknown>(`/sources/${encodeURIComponent(id)}/sync`, { method: "POST" }),

  syncAll: () =>
    request<SyncAllResult>("/sources/sync-all", { method: "POST" }),

  quickStart: () =>
    request<QuickStartResult>("/sources/quick-start", { method: "POST" }),

  roadmapTemplates: async () =>
    asList<RoadmapTemplate>(await request<unknown>("/roadmap/templates")),

  copyRoadmapTemplate: (id: string) =>
    request<unknown>(`/roadmap/templates/${encodeURIComponent(id)}/copy`, {
      method: "POST",
    }),

  hackathons: () => request<HackathonList>("/hackathons"),

  createHackathon: (input: HackathonInput) =>
    request<Hackathon>("/hackathons", { method: "POST", body: JSON.stringify(input) }),

  updateHackathon: (id: string, input: HackathonInput) =>
    request<Hackathon>(`/hackathons/${encodeURIComponent(id)}`, {
      method: "PUT",
      body: JSON.stringify(input),
    }),

  deleteHackathon: (id: string) =>
    request<void>(`/hackathons/${encodeURIComponent(id)}`, { method: "DELETE" }),

  addHackathonToResume: (id: string) =>
    request<{ entry: ProfileEntry; resumeEntryId: string }>(
      `/hackathons/${encodeURIComponent(id)}/resume`,
      { method: "POST" },
    ),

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

  growthKinds: async () =>
    (await request<{ kinds: GrowthKindMeta[] }>("/growth/kinds")).kinds,

  growthOverview: () => request<GrowthOverview>("/growth/overview"),

  growthItems: (kind?: GrowthKind) =>
    request<GrowthItem[]>(kind ? `/growth/items?kind=${encodeURIComponent(kind)}` : "/growth/items"),

  createGrowthItem: (input: GrowthInput) =>
    request<GrowthItem>("/growth/items", {
      method: "POST",
      body: JSON.stringify(input),
    }),

  updateGrowthItem: (id: string, input: GrowthInput) =>
    request<GrowthItem>(`/growth/items/${encodeURIComponent(id)}`, {
      method: "PUT",
      body: JSON.stringify(input),
    }),

  deleteGrowthItem: (id: string) =>
    request<void>(`/growth/items/${encodeURIComponent(id)}`, { method: "DELETE" }),

  growthShare: () => request<GrowthShare>("/growth/share"),

  createMilestone: (input: {
    title: string;
    description: string;
    tag: string;
    weekStart?: number | null;
    weekEnd?: number | null;
    definitionOfDone: string;
    evidenceUrl?: string | null;
    skillId?: string | null;
  }) =>
    request<unknown>("/roadmap", { method: "POST", body: JSON.stringify(input) }),

  patchMilestone: (id: string, patch: Record<string, unknown>) =>
    request<unknown>(`/roadmap/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(patch),
    }),

  deleteMilestone: (id: string) =>
    request<void>(`/roadmap/${encodeURIComponent(id)}`, { method: "DELETE" }),

  createSkill: (input: {
    name: string;
    category?: string;
    status?: string;
    level?: number;
    targetDate?: string | null;
    notes?: string | null;
  }) =>
    request<Skill>("/skills", { method: "POST", body: JSON.stringify(input) }),

  patchSkill: (
    id: string,
    patch: {
      name?: string;
      category?: string;
      status?: string;
      level?: number;
      targetDate?: string | null;
      notes?: string | null;
    },
  ) =>
    request<Skill>(`/skills/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(patch),
    }),

  deleteSkill: (id: string) =>
    request<void>(`/skills/${encodeURIComponent(id)}`, { method: "DELETE" }),

  patchProfile: (patch: {
    name?: string;
    college?: string;
    targetRoles?: string[];
    targetLocations?: string[];
    remoteOk?: boolean;
    timezone?: string;
    graduationYear?: number | null;
  }) =>
    request<Profile>("/profile", { method: "PATCH", body: JSON.stringify(patch) }),

  search: (q: string, limit = 20) =>
    request<SearchResponse>(
      `/search?q=${encodeURIComponent(q)}&limit=${limit}`,
    ),

  doctor: () => request<DoctorReport>("/agent/doctor"),

  doctorAction: (input: {
    action: string;
    confirm?: boolean;
    sourceId?: string;
    limit?: number;
  }) =>
    request<{ ok: boolean; detail: string }>("/agent/doctor/actions", {
      method: "POST",
      body: JSON.stringify(input),
    }),

  audit: async (limit = 50) =>
    asList<AuditEntry>(await request<unknown>(`/audit?limit=${limit}`)),

  deliveries: async (limit = 50) =>
    asList<Delivery>(await request<unknown>(`/deliveries?limit=${limit}`)),

  jobs: (limit = 50) => request<Jobs>(`/jobs?limit=${limit}`),

  rejects: async (limit = 50) =>
    asList<RejectRow>(await request<unknown>(`/rejects?limit=${limit}`)),

  digest: (kind: "daily" | "weekly" = "daily") =>
    request<Digest>(`/digest?kind=${kind}`),

  notifyTest: (channel: string) =>
    request<{ channel: string; delivered: boolean; detail: string }>("/notify/test", {
      method: "POST",
      body: JSON.stringify({ channel }),
    }),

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

  gapAnalyze: (text: string) =>
    request<GapAnalyzeResult>("/gap/analyze", {
      method: "POST",
      body: JSON.stringify({ text }),
    }),

  gapSummary: () => request<GapSummary>("/gap/summary"),

  customGapSkills: async () =>
    asList<CustomGapSkill>(await request<unknown>("/gap/skills")),

  addGapSkill: (canonical: string, aliases: string[]) =>
    request<CustomGapSkill>("/gap/skills", {
      method: "POST",
      body: JSON.stringify({ canonical, aliases }),
    }),

  deleteGapSkill: (id: string) =>
    request<void>(`/gap/skills/${encodeURIComponent(id)}`, { method: "DELETE" }),

  resources: async () => asList<Resource>(await request<unknown>("/resources")),

  createResource: (input: {
    url: string;
    title?: string;
    description?: string | null;
    type?: string;
    skillTags?: string[];
    status?: string;
  }) =>
    request<Resource>("/resources", { method: "POST", body: JSON.stringify(input) }),

  patchResource: (
    id: string,
    patch: {
      title?: string;
      description?: string | null;
      type?: string;
      skillTags?: string[];
      status?: string;
    },
  ) =>
    request<Resource>(`/resources/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(patch),
    }),

  deleteResource: (id: string) =>
    request<void>(`/resources/${encodeURIComponent(id)}`, { method: "DELETE" }),

  nextSkill: () => request<Skill | null>("/skills/next"),

  skillSuggestions: async () =>
    asList<string>(await request<unknown>("/skills/suggestions")),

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

  reminders: async (includeTerminal = false) =>
    asList<Reminder>(
      await request<unknown>(`/reminders?includeTerminal=${includeTerminal ? "true" : "false"}`),
    ),

  createReminder: (input: {
    targetType: string;
    targetId: string;
    dueAt: string;
    channel?: string;
  }) =>
    request<Reminder>("/reminders", { method: "POST", body: JSON.stringify(input) }),

  patchReminder: (id: string, patch: { dueAt?: string; channel?: string; status?: string }) =>
    request<Reminder>(`/reminders/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(patch),
    }),

  deleteReminder: (id: string) =>
    request<void>(`/reminders/${encodeURIComponent(id)}`, { method: "DELETE" }),

  needsDateCount: () => request<{ count: number }>("/needs-date/count"),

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

  importOpportunities: async (body: string, format: "csv" | "json") => {
    const raw = await request<ImportReport>(`/import/opportunities?format=${format}`, {
      method: "POST",
      body,
      headers: { "content-type": format === "csv" ? "text/csv" : "application/json" },
    });
    return raw;
  },

  doctorChat: (messages: { role: "user" | "assistant"; content: string }[]) =>
    request<AgentRun>("/agent/doctor/chat", {
      method: "POST",
      body: JSON.stringify({ messages }),
    }),


  browserSites: () => request<{ sites: BrowserSite[] }>("/browser/sites"),

  browserStatus: () => request<BrowserStatus>("/browser/status"),

  browserStartLogin: (site: string, url: string) =>
    request<{ site: string; url: string; origin: string }>("/browser/login/start", {
      method: "POST",
      body: JSON.stringify({ site, url }),
    }),

  browserCompleteLogin: (site: string) =>
    request<{ site: string; origin: string; savedAt: string }>("/browser/login/complete", {
      method: "POST",
      body: JSON.stringify({ site }),
    }),

  browserDisconnect: (site: string) =>
    request<{ disconnected: boolean }>("/browser/disconnect", {
      method: "POST",
      body: JSON.stringify({ site }),
    }),

  browserDrafts: () => request<BrowserStatus>("/browser/drafts"),

  browserPrepare: (input: {
    applicationId: string;
    site: string;
    url?: string;
    includePhone?: boolean;
  }) =>
    request<{ draft: BrowserDraft }>("/browser/drafts", {
      method: "POST",
      body: JSON.stringify(input),
    }),

  browserQueue: () => request<{ jobs: BrowserQueueJob[] }>("/browser/queue"),

  browserQueuePrepare: (input: {
    applicationId: string;
    site: string;
    url?: string;
    includePhone?: boolean;
  }) =>
    request<{ jobId: string; state: string; applicationId: string }>("/browser/queue", {
      method: "POST",
      body: JSON.stringify(input),
    }),

  browserSubmit: (draftId: string, applicationId: string) =>
    request<BrowserSubmitResult>(
      `/browser/drafts/${encodeURIComponent(draftId)}/submit`,
      {
        method: "POST",
        body: JSON.stringify({ applicationId, confirm: true }),
      },
    ),

  browserDiscard: (draftId: string) =>
    request<{ discarded: boolean }>(`/browser/drafts/${encodeURIComponent(draftId)}`, {
      method: "DELETE",
    }),

  browserScreenshotUrl: (name: string) => `/api/browser/screenshots/${encodeURIComponent(name)}`,

  privateBrowserSites: () =>
    request<{ sites: Omit<PrivateBrowserSite, "connected" | "origin" | "savedAt" | "loginOpen">[] }>(
      "/private-browser/sites",
    ),

  privateBrowserStatus: () =>
    request<PrivateBrowserStatus>("/private-browser/status"),

  privateBrowserAudit: (limit = 20) =>
    request<{ entries: PrivateBrowserAudit[] }>(
      `/private-browser/audit?limit=${encodeURIComponent(String(limit))}`,
    ),

  privateBrowserStartLogin: (site: string, url: string) =>
    request<{ site: string; url: string; origin: string }>("/private-browser/login/start", {
      method: "POST",
      body: JSON.stringify({ site, url }),
    }),

  privateBrowserCompleteLogin: (site: string) =>
    request<{ site: string; origin: string; savedAt: string }>(
      "/private-browser/login/complete",
      { method: "POST", body: JSON.stringify({ site }) },
    ),

  privateBrowserDisconnect: (site: string) =>
    request<{ disconnected: boolean }>("/private-browser/disconnect", {
      method: "POST",
      body: JSON.stringify({ site }),
    }),

  privateBrowserOpenRun: (input: { site: string; url: string; agentAccess: boolean }) =>
    request<{ run: PrivateBrowserRun }>("/private-browser/runs", {
      method: "POST",
      body: JSON.stringify(input),
    }),

  privateBrowserGetRun: (id: string) =>
    request<{ run: PrivateBrowserRun }>(
      `/private-browser/runs/${encodeURIComponent(id)}`,
    ),

  privateBrowserAct: (
    id: string,
    input: {
      action: string;
      selector?: string;
      text?: string;
      value?: string;
      key?: string;
      amount?: number;
      reason?: string;
      url?: string;
    },
  ) =>
    request<{
      ok?: boolean;
      pending?: PrivateBrowserAction;
      snapshot?: PrivateBrowserSnapshot;
      run?: PrivateBrowserRun;
    }>(`/private-browser/runs/${encodeURIComponent(id)}/act`, {
      method: "POST",
      body: JSON.stringify(input),
    }),

  privateBrowserSetAgentAccess: (id: string, enabled: boolean) =>
    request<{ run: PrivateBrowserRun }>(
      `/private-browser/runs/${encodeURIComponent(id)}/agent-access`,
      { method: "POST", body: JSON.stringify({ enabled }) },
    ),

  privateBrowserApprove: (id: string, actionId: string, approve: boolean) =>
    request<{
      approved: boolean;
      run?: PrivateBrowserRun;
      page?: { title: string; url: string; body: string };
    }>(
      `/private-browser/runs/${encodeURIComponent(id)}/actions/${encodeURIComponent(actionId)}/approve`,
      { method: "POST", body: JSON.stringify({ approve }) },
    ),

  privateBrowserClose: (id: string) =>
    request<{ closed: boolean }>(
      `/private-browser/runs/${encodeURIComponent(id)}/close`,
      { method: "POST" },
    ),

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
