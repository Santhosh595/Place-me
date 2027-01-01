/**
 * Wire shapes for the Rust API.
 *
 * Extracted verbatim from the former single-file client. Each type mirrors a
 * `serde(rename_all = "camelCase")` wire struct in `crates/api` / `crates/core`;
 * field renames on the Rust side must be reflected here in the same change.
 */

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
  bucket?: "home" | "remote" | "elsewhere" | string;
  country?: string | null;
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

export type PhoneSteps = {
  password: boolean;
  tailscaleInstalled: boolean;
  tailscaleSignedIn: boolean;
  servePublished: boolean;
  operator: boolean;
  frontendPort: number | null;
  servePort: number | null;
  deviceName: string | null;
  tailnet: string | null;
  originSource: "environment" | "config" | "wizard" | "none";
  loginUrl: string | null;
  unknown: string[];
};

export type RemoteAccess = {
  enabled: boolean;
  publicOrigin: string | null;
  authenticatedRequired: boolean;
  steps: PhoneSteps;
};

export type PhoneProgress = {
  runId: string;
  state: string;
  phase: string;
  message: string;
  error: string;
};

export type PhoneActionAccepted = {
  started: boolean;
  runId: string;
  message: string;
};

export type AgentRun = {
  id: string;
  status: "running" | "waiting" | "done" | "error" | "cancelled" | string;
  kind?: string;
  sessionId?: string | null;
  model?: string | null;
  output?: { content?: string; model?: string; sources?: string[] } | null;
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
  runId: string;
  log: string;
  message: string;
};

export type UpdateProgress = {
  runId: string;
  state: "idle" | "running" | "done" | "failed";
  phase: string;
  pct: number;
  commit: string;
  message: string;
  error: string;
  lines: string[];
  log: string;
  startedAt: string;
  finishedAt: string;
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

export type ApplicationView = Application;

/** Settings → Backup derived state. No credential values, ever. */
export type BackupStatus = {
  hasCredentials: boolean;
  connected: boolean;
  accountEmail: string | null;
  cadence: string;
  lastBackupAt: string | null;
  lastBackupFile: string | null;
  lastError: string | null;
  pendingRestore: {
    file: string;
    createdAt: string;
    appVersion: string;
    stagedAt: string;
  } | null;
};

export type DriveBackupFile = {
  id: string;
  name: string;
  createdAt: string | null;
  size: number | null;
};

/** Settings → MCP derived facts. The token value is never included. */
export type McpStatus = {
  enabled: boolean;
  publicOrigin: string | null;
  endpointUrl: string;
  localEndpointUrl: string;
  toolCount: number;
  tools: string[];
  stdioConfig: unknown;
  httpConfig: unknown;
  authHeaderExample: string;
};

export type Application = {
  id: string;
  opportunityId: string | null;
  company: string;
  companyName: string;
  companyNameKnown: boolean;
  companyId: string | null;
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
  current: Milestone | null;
  next: Milestone | null;
  counts: { done: number; inProgress: number; todo: number };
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
  createdAt: string;
  updatedAt: string;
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
  /** ISO 3166-1 alpha-2 home country; absent until the reader picks one. */
  homeCountry?: string;
  graduationYear: number | null;
  goalsText?: string;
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

export type TrustEvidence = {
  kind: string;
  label: string;
  value: string;
  url?: string;
};

export type TrustReason = {
  code: string;
  weight: number;
  detail: string;
  evidence?: TrustEvidence[];
};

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

export type TrustRulePack = {
  version: string;
  updated: string;
  rules: number;
};

export type TrustAnalysis = {
  verdict: TrustVerdict;
  score: number;
  reasons: TrustReason[];
  explanation: string;
  checkedAt: string;
  domain: DomainReport | null;
  domainIncomplete: boolean;
  rulePack: TrustRulePack;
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
  // Mirrors crates/api/src/view.rs OpportunityView extras beyond the
  // list projection above. Contract-checked against contracts/core-wire.json.
  companyId?: string | null;
  canonicalUrl?: string;
  startsAt?: string | null;
  endsAt?: string | null;
  sourceId?: string;
  externalId?: string | null;
  status?: string;
  relevanceScore?: number | null;
  verified?: string;
  firstSeenAt?: string;
  lastSeenAt?: string;
  postedAt?: string | null;
  country?: string | null;
  postedDaysAgo?: number | null;
  raw?: unknown;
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

export type Facets = {
  skills: { name: string; count: number }[];
  companies: { name: string; count: number }[];
  sources: { name: string; count: number }[];
  total: number;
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
  missingOcrTools: string[];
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


export type EvidenceStrength = "strong" | "medium" | "light" | "learning" | "none";
export type EvidenceState = "demonstrated" | "unsupported" | "learning" | "untracked";

export type EvidenceItem = {
  id: string;
  kind: string;
  title: string;
  detail: string | null;
  url: string | null;
  skills: string[];
  status: string;
  strength: EvidenceStrength;
  occurredAt: string;
};

export type EvidenceSkill = {
  skill: string;
  tracked: boolean;
  done: boolean;
  evidenceCount: number;
  state: EvidenceState;
  strength: EvidenceStrength;
  lastEvidenceAt: string | null;
};

export type EvidenceLedger = {
  items: EvidenceItem[];
  skills: EvidenceSkill[];
  totals: {
    evidence: number;
    skillsTracked: number;
    demonstrated: number;
    unsupported: number;
    learning: number;
    untrackedSkills: number;
    evidencePercent: number;
  };
};

export type OutcomeTotals = {
  tracked: number;
  open: number;
  applied: number;
  responded: number;
  interviewed: number;
  offered: number;
  rejected: number;
  withdrawn: number;
  responseRate: number;
  interviewRate: number;
  offerRate: number;
  staleWishlist: number;
  overdueNextSteps: number;
  withoutNextStep: number;
};

export type OutcomeSegment = {
  key: string;
  label: string;
  tracked: number;
  applied: number;
  responded: number;
  interviewed: number;
  offered: number;
  responseRate: number;
  offerRate: number;
};

export type OutcomeAnalytics = {
  today: string;
  totals: OutcomeTotals;
  bySource: OutcomeSegment[];
  byResume: OutcomeSegment[];
};

export type EligibilityStatus = "eligible" | "not-eligible" | "unknown" | "note";

export type EligibilityCheckRow = {
  code: string;
  label: string;
  status: EligibilityStatus;
  requirement: string;
  profile?: string | null;
  detail: string;
};

export type EligibilityVerdict = "eligible" | "not-eligible" | "needs-review" | "no-requirements";

export type EligibilityReport = {
  verdict: EligibilityVerdict;
  checks: EligibilityCheckRow[];
  eligible: number;
  notEligible: number;
  unknown: number;
  notes: number;
};

export type EligibilityFacts = {
  graduationYear?: number | null;
  degree?: string | null;
  branch?: string | null;
  needsSponsorship?: boolean | null;
  availableMonths?: number | null;
};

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
  file_ext: string;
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
