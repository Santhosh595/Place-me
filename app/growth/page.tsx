"use client";

import {
  ArrowRight,
  Compass,
  Copy,
  PencilSimple,
  Plus,
  ShareNetwork,
  Target,
  Trophy,
  UsersThree,
  X,
} from "@phosphor-icons/react";
import { useMemo, useState } from "react";

import { PageHeader } from "@/components/page-header";
import { Badge, Button, Panel, PanelHead, Stat as KitStat } from "@/components/ui/kit";
import { DeleteButton } from "@/components/ui/delete-button";
import { Field, FormActions, FormError, FormNotice, Input, Select, Textarea } from "@/components/ui/form";
import {
  api,
  ApiError,
  GROWTH_KINDS,
  type GrowthFunnel,
  type GrowthInput,
  type GrowthItem,
  type GrowthKind,
  type GrowthOverview,
} from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { cn } from "@/lib/utils";

type Group = "proof" | "applications" | "interview" | "network" | "plan" | "profile";

type FieldDef = {
  key: string;
  label: string;
  type?: "text" | "textarea" | "number" | "url" | "date";
  placeholder?: string;
  hint?: string;
};

type KindDef = {
  kind: GrowthKind;
  group: Group;
  label: string;
  titleLabel: string;
  titlePlaceholder: string;
  fields: FieldDef[];
};

const GROUPS: { id: Group; label: string; hint: string }[] = [
  { id: "proof", label: "Proof", hint: "Wins, evidence, projects, portfolio" },
  { id: "applications", label: "Applications", hint: "Variants, follow-ups, offers, reviews" },
  { id: "interview", label: "Interview", hint: "Stories, drills, spaced review" },
  { id: "network", label: "Network", hint: "People, referrals, company research" },
  { id: "plan", label: "Plan", hint: "Skills, path, commitments" },
  { id: "profile", label: "Profile", hint: "Public card and share text" },
];

const KINDS: Record<GrowthKind, KindDef> = {
  brag: {
    kind: "brag", group: "proof", label: "Brag entry",
    titleLabel: "Win", titlePlaceholder: "Cut p95 latency on the search API",
    fields: [
      { key: "impact", label: "Impact", placeholder: "40% faster, 2k fewer errors/week" },
      { key: "evidence", label: "Evidence", type: "textarea", placeholder: "What changed, who used it, how you measured it" },
      { key: "skills", label: "Skills shown", placeholder: "Rust, profiling, API design" },
    ],
  },
  resume_variant: {
    kind: "resume_variant", group: "applications", label: "Resume variant",
    titleLabel: "Variant name", titlePlaceholder: "Backend intern — Rust focus",
    fields: [
      { key: "target", label: "Target role", placeholder: "Backend engineering intern" },
      { key: "changes", label: "What changed", type: "textarea", placeholder: "Bullets, order, keywords" },
      { key: "atsScore", label: "ATS score", type: "number", placeholder: "0–100" },
      { key: "outcome", label: "Outcome so far", placeholder: "Interviews, replies, rejections" },
    ],
  },
  star_story: {
    kind: "star_story", group: "interview", label: "STAR story",
    titleLabel: "Story", titlePlaceholder: "The outage I debugged at 2am",
    fields: [
      { key: "situation", label: "Situation", type: "textarea" },
      { key: "task", label: "Task", type: "textarea" },
      { key: "action", label: "Action", type: "textarea" },
      { key: "result", label: "Result", type: "textarea" },
      { key: "question", label: "Interview question", placeholder: "Tell me about a time you…" },
    ],
  },
  interview_drill: {
    kind: "interview_drill", group: "interview", label: "Interview drill",
    titleLabel: "Question", titlePlaceholder: "Design a rate limiter",
    fields: [
      { key: "answer", label: "Your answer", type: "textarea" },
      { key: "score", label: "Self-score", type: "number", placeholder: "1–5" },
      { key: "notes", label: "Gaps to fix", type: "textarea" },
      { key: "round", label: "Next round", placeholder: "Second pass" },
    ],
  },
  follow_up: {
    kind: "follow_up", group: "applications", label: "Follow-up",
    titleLabel: "What to send", titlePlaceholder: "Nudge the recruiter after the OA",
    fields: [
      { key: "channel", label: "Channel", placeholder: "Email, LinkedIn, portal" },
      { key: "message", label: "Draft", type: "textarea" },
      { key: "contact", label: "To", placeholder: "Name or email" },
      { key: "lastTouch", label: "Last touch", type: "date" },
    ],
  },
  contact: {
    kind: "contact", group: "network", label: "Contact",
    titleLabel: "Person", titlePlaceholder: "Priya — backend engineer at Acme",
    fields: [
      { key: "email", label: "Email", placeholder: "name@example.com" },
      { key: "linkedin", label: "LinkedIn", type: "url" },
      { key: "howMet", label: "How you met", placeholder: "Hackathon, cold email, class" },
      { key: "lastTouch", label: "Last touch", type: "date" },
      { key: "nextAction", label: "Next action", placeholder: "Send a specific question" },
    ],
  },
  referral: {
    kind: "referral", group: "network", label: "Referral",
    titleLabel: "Referral ask", titlePlaceholder: "Acme — ask Priya for a referral",
    fields: [
      { key: "contact", label: "Who", placeholder: "Priya" },
      { key: "role", label: "Role", placeholder: "Backend intern" },
      { key: "message", label: "Draft", type: "textarea" },
      { key: "status", label: "Referral state", placeholder: "Asked, submitted, credited" },
    ],
  },
  company_dossier: {
    kind: "company_dossier", group: "network", label: "Company dossier",
    titleLabel: "Company", titlePlaceholder: "Acme",
    fields: [
      { key: "website", label: "Website", type: "url" },
      { key: "product", label: "What they sell", type: "textarea" },
      { key: "process", label: "Hiring process", type: "textarea" },
      { key: "signals", label: "Recent signals", type: "textarea", placeholder: "Funding, launches, layoffs" },
      { key: "questions", label: "Questions to ask", type: "textarea" },
    ],
  },
  skill_evidence: {
    kind: "skill_evidence", group: "proof", label: "Skill evidence",
    titleLabel: "Skill", titlePlaceholder: "Distributed systems",
    fields: [
      { key: "level", label: "Level", placeholder: "Learning, working, strong" },
      { key: "proof", label: "Proof", type: "textarea", placeholder: "Project, metric, artifact" },
      { key: "evidenceUrl", label: "Evidence link", type: "url" },
    ],
  },
  learning_task: {
    kind: "learning_task", group: "plan", label: "Learning task",
    titleLabel: "Task", titlePlaceholder: "Finish the Raft consensus chapter",
    fields: [
      { key: "resource", label: "Resource", placeholder: "Book, course, docs" },
      { key: "outcome", label: "Done when", type: "textarea", placeholder: "A working toy implementation" },
      { key: "minutes", label: "Minutes", type: "number", placeholder: "60" },
    ],
  },
  case_study: {
    kind: "case_study", group: "proof", label: "Case study",
    titleLabel: "Project", titlePlaceholder: "Search API migration",
    fields: [
      { key: "problem", label: "Problem", type: "textarea" },
      { key: "approach", label: "Approach", type: "textarea" },
      { key: "result", label: "Result", type: "textarea" },
      { key: "metrics", label: "Metrics", placeholder: "p95, cost, adoption" },
      { key: "repo", label: "Repo", type: "url" },
    ],
  },
  github_audit: {
    kind: "github_audit", group: "proof", label: "GitHub audit",
    titleLabel: "Repository", titlePlaceholder: "github.com/you/project",
    fields: [
      { key: "readme", label: "README check", placeholder: "Problem, demo, run steps" },
      { key: "tests", label: "Tests", placeholder: "Count, coverage, CI" },
      { key: "gaps", label: "Gaps", type: "textarea" },
      { key: "nextChange", label: "Next change", placeholder: "Add a demo GIF" },
    ],
  },
  public_profile: {
    kind: "public_profile", group: "profile", label: "Public profile",
    titleLabel: "Name", titlePlaceholder: "Your name",
    fields: [
      { key: "headline", label: "Headline", placeholder: "Backend engineer, Rust + Postgres" },
      { key: "about", label: "About", type: "textarea" },
      { key: "location", label: "Location", placeholder: "City, open to remote" },
      { key: "skills", label: "Skills", placeholder: "Rust, SQL, systems design" },
      { key: "links", label: "Links", placeholder: "github.com/you, your site" },
    ],
  },
  offer: {
    kind: "offer", group: "applications", label: "Offer",
    titleLabel: "Offer", titlePlaceholder: "Acme — backend intern",
    fields: [
      { key: "compensation", label: "Compensation notes", placeholder: "Stipend, benefits, anything not captured below" },
      { key: "currency", label: "Currency", placeholder: "INR" },
      { key: "base", label: "Annual base", type: "number", placeholder: "1200000" },
      { key: "bonus", label: "Annual bonus", type: "number", placeholder: "100000" },
      { key: "equity", label: "Annual equity value", type: "number", placeholder: "0" },
      { key: "counterBase", label: "Counter base", type: "number", placeholder: "1350000" },
      { key: "counterBonus", label: "Counter bonus", type: "number", placeholder: "120000" },
      { key: "counterEquity", label: "Counter equity", type: "number", placeholder: "0" },
      { key: "location", label: "Location", placeholder: "City / remote" },
      { key: "deadline", label: "Decision deadline", type: "date" },
      { key: "growth", label: "Growth", type: "textarea", placeholder: "Team, mentor, learning" },
      { key: "mustHaves", label: "Must-haves", type: "textarea", placeholder: "What cannot be given up" },
      { key: "walkAway", label: "Walk-away point", type: "textarea", placeholder: "When you would decline" },
      { key: "counter", label: "Counter questions", type: "textarea", placeholder: "What to ask before answering" },
      { key: "decision", label: "Decision notes", type: "textarea" },
    ],
  },
  career_path: {
    kind: "career_path", group: "plan", label: "Career path",
    titleLabel: "Path", titlePlaceholder: "Student → backend engineer",
    fields: [
      { key: "current", label: "Where you are", placeholder: "Final-year CS student" },
      { key: "target", label: "Target", placeholder: "Backend engineer at a product company" },
      { key: "steps", label: "Steps", type: "textarea", placeholder: "One per line" },
      { key: "timeline", label: "Timeline", placeholder: "12 months" },
    ],
  },
  weekly_review: {
    kind: "weekly_review", group: "applications", label: "Weekly review",
    titleLabel: "Week", titlePlaceholder: "Week of 20 October",
    fields: [
      { key: "wins", label: "Wins", type: "textarea" },
      { key: "blockers", label: "Blockers", type: "textarea" },
      { key: "next", label: "Next week", type: "textarea" },
    ],
  },
  commitment: {
    kind: "commitment", group: "plan", label: "Commitment",
    titleLabel: "Promise", titlePlaceholder: "Ship the case study by Friday",
    fields: [
      { key: "why", label: "Why it matters", type: "textarea" },
      { key: "accountability", label: "Accountability", placeholder: "Who checks in, and when" },
      { key: "checkIn", label: "First check-in", type: "date" },
    ],
  },
};

const STATUSES: GrowthItem["status"][] = ["open", "active", "done", "archived"];

function todayIso() {
  return new Date().toISOString().slice(0, 10);
}

function pct(value: number | null) {
  return value == null ? "not available" : `${Math.round(value * 100)}%`;
}

function fmt(value: unknown): string {
  if (Array.isArray(value)) return value.join(", ");
  return value == null ? "" : String(value);
}

function annualTotal(data: Record<string, unknown> | undefined, prefix = ""): number | null {
  if (!data) return null;
  let total: number | null = null;
  for (const key of ["base", "bonus", "equity"]) {
    const raw = fmt(data[`${prefix}${key}`]).trim();
    if (!raw) continue;
    const value = Number(raw);
    if (!Number.isFinite(value)) return null;
    total = (total ?? 0) + value;
  }
  return total;
}

function money(value: number | null, currency: unknown) {
  if (value == null) return "not recorded";
  const code = fmt(currency).trim();
  return `${code ? `${code} ` : ""}${value.toLocaleString("en-IN")}`;
}

function escapeHtml(value: string) {
  return value
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

function profileHtml(item: GrowthItem) {
  const name = escapeHtml(item.title);
  const headline = escapeHtml(fmt(item.data?.headline));
  const about = escapeHtml(fmt(item.data?.about));
  const location = escapeHtml(fmt(item.data?.location));
  const skills = fmt(item.data?.skills).split(",").map((skill) => skill.trim()).filter(Boolean);
  const links = fmt(item.data?.links).split(/[\n,]/).map((link) => link.trim()).filter((link) => /^https?:\/\//.test(link));
  return `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>${name}</title>
<style>body{margin:0;background:#f4f1ea;color:#181713;font:16px/1.6 system-ui,sans-serif}main{max-width:640px;margin:8vh auto;padding:40px;background:#fff;border:1px solid #d8d1c2}h1{margin:0;font-size:38px;letter-spacing:-.04em}p{margin:10px 0}.meta{color:#6b675d;font-size:14px}.tag{display:inline-block;border:1px solid #d8d1c2;padding:2px 8px;margin:2px 4px 2px 0;font-size:13px}a{color:#181713}</style>
</head><body><main>
<h1>${name}</h1>
${headline ? `<p>${headline}</p>` : ""}
${location ? `<p class="meta">${location}</p>` : ""}
${about ? `<p>${about}</p>` : ""}
${skills.length ? `<p>${skills.map((skill) => `<span class="tag">${escapeHtml(skill)}</span>`).join("")}</p>` : ""}
${links.length ? `<p>${links.map((link) => `<a href="${escapeHtml(link)}" rel="noreferrer">${escapeHtml(link)}</a>`).join("<br>")}</p>` : ""}
</main></body></html>`;
}

function daysUntil(raw: unknown, today: string): number | null {
  const text = fmt(raw).slice(0, 10);
  if (!/^\d{4}-\d{2}-\d{2}$/.test(text)) return null;
  const target = Date.parse(`${text}T00:00:00Z`);
  const now = Date.parse(`${today}T00:00:00Z`);
  if (Number.isNaN(target) || Number.isNaN(now)) return null;
  return Math.round((target - now) / 86_400_000);
}

function emptyInput(kind: GrowthKind): GrowthInput {
  return { kind, title: "", status: "open", dueDate: null, company: null, role: null, url: null, tags: [], data: {} };
}

function itemInput(item: GrowthItem): GrowthInput {
  return {
    kind: item.kind, title: item.title, status: item.status, dueDate: item.dueDate,
    company: item.company, role: item.role, url: item.url, tags: item.tags, data: { ...item.data },
  };
}

function cleanInput(input: GrowthInput): GrowthInput {
  const data: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(input.data ?? {})) {
    const text = fmt(value).trim();
    if (text) data[key] = text;
  }
  return {
    ...input,
    title: input.title.trim(),
    company: input.company?.trim() || null,
    role: input.role?.trim() || null,
    url: input.url?.trim() || null,
    dueDate: input.dueDate?.trim() || null,
    tags: (input.tags ?? []).map((tag) => tag.trim()).filter(Boolean),
    data,
  };
}

function Stat({ label, value, hint }: { label: string; value: string | number; hint?: string }) {
  return <KitStat label={label} value={value} hint={hint} />;
}

function FunnelBars({ funnel }: { funnel: GrowthFunnel }) {
  const rows: [string, number][] = [
    ["Applied", funnel.applied], ["OA", funnel.oa], ["Interview", funnel.interview], ["Offer", funnel.offer],
  ];
  const max = Math.max(1, ...rows.map(([, count]) => count));
  return (
    <div className="space-y-2">
      {rows.map(([label, count]) => (
        <div key={label} className="grid grid-cols-[74px_minmax(0,1fr)_34px] items-center gap-2">
          <span className="font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">{label}</span>
          <div className="h-1.5 bg-line">
            <div className="h-full bg-ink" style={{ width: `${Math.round((count / max) * 100)}%` }} />
          </div>
          <span className="text-right text-[11.5px] tabular-nums text-ink">{count}</span>
        </div>
      ))}
    </div>
  );
}

export default function GrowthPage() {
  const overview = useResource<GrowthOverview>(() => api.growthOverview());
  const items = useResource<GrowthItem[]>(() => api.growthItems());
  const [group, setGroup] = useState<Group>("proof");
  const [formOpen, setFormOpen] = useState(false);
  const [editing, setEditing] = useState<GrowthItem | null>(null);
  const [base, setBase] = useState<GrowthInput>(() => emptyInput("brag"));
  const [tagsText, setTagsText] = useState("");
  const [formError, setFormError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [share, setShare] = useState<string | null>(null);
  const [shareError, setShareError] = useState<string | null>(null);
  const [reviewBusy, setReviewBusy] = useState<string | null>(null);
  const [mockOpen, setMockOpen] = useState(false);
  const [mockIndex, setMockIndex] = useState(0);
  const [mockRevealed, setMockRevealed] = useState(false);

  const records = useMemo(() => items.data ?? [], [items.data]);
  const groupKinds = useMemo(() => GROWTH_KINDS.filter((kind) => KINDS[kind].group === group), [group]);
  const visible = useMemo(() => records.filter((item) => KINDS[item.kind].group === group), [records, group]);
  const def = KINDS[base.kind];
  const today = overview.data?.today ?? todayIso();
  const mockQueue = useMemo(
    () => records.filter((item) => item.kind === "interview_drill" || item.kind === "star_story"),
    [records],
  );
  const mockItem = mockQueue[mockIndex] ?? null;
  const profile =
    records.find((item) => item.kind === "public_profile" && item.status === "active") ??
    records.find((item) => item.kind === "public_profile") ??
    null;

  function reload() {
    overview.reload();
    items.reload();
    setShare(null);
    setShareError(null);
  }

  function startAdd(kind: GrowthKind) {
    setEditing(null);
    setBase(emptyInput(kind));
    setTagsText("");
    setFormError(null);
    setFormOpen(true);
  }

  function startEdit(item: GrowthItem) {
    setEditing(item);
    setBase(itemInput(item));
    setTagsText(item.tags.join(", "));
    setFormError(null);
    setFormOpen(true);
  }

  function setData(key: string, value: string) {
    setBase((current) => ({ ...current, data: { ...(current.data ?? {}), [key]: value } }));
  }

  async function save() {
    const input = cleanInput({ ...base, tags: tagsText.split(",") });
    if (!input.title) {
      setFormError("A title is required.");
      return;
    }
    setBusy(true);
    setFormError(null);
    try {
      if (editing) await api.updateGrowthItem(editing.id, input);
      else await api.createGrowthItem(input);
      setFormOpen(false);
      setNotice(editing ? "Record updated." : "Record added.");
      reload();
    } catch (cause) {
      setFormError(cause instanceof ApiError ? cause.message : String(cause));
    } finally {
      setBusy(false);
    }
  }

  async function remove(item: GrowthItem) {
    if (!window.confirm(`Delete “${item.title}”? This cannot be undone.`)) return;
    setBusy(true);
    try {
      await api.deleteGrowthItem(item.id);
      setNotice("Record deleted.");
      reload();
    } catch (cause) {
      setNotice(cause instanceof ApiError ? cause.message : String(cause));
    } finally {
      setBusy(false);
    }
  }

  async function reschedule(item: GrowthItem, days: number) {
    setReviewBusy(item.id);
    try {
      const due = new Date(`${today}T00:00:00Z`);
      due.setUTCDate(due.getUTCDate() + days);
      await api.updateGrowthItem(item.id, {
        ...itemInput(item),
        dueDate: due.toISOString().slice(0, 10),
      });
      setNotice(`Next review for “${item.title}” in ${days} days.`);
      reload();
    } catch (cause) {
      setNotice(cause instanceof ApiError ? cause.message : String(cause));
    } finally {
      setReviewBusy(null);
    }
  }

  async function checkIn(item: GrowthItem) {
    setReviewBusy(item.id);
    try {
      const due = new Date(`${today}T00:00:00Z`);
      due.setUTCDate(due.getUTCDate() + 7);
      await api.updateGrowthItem(item.id, {
        ...itemInput(item),
        dueDate: due.toISOString().slice(0, 10),
        data: { ...item.data, lastCheckIn: today },
      });
      setNotice(`Checked in on “${item.title}”. Next check-in in 7 days.`);
      reload();
    } catch (cause) {
      setNotice(cause instanceof ApiError ? cause.message : String(cause));
    } finally {
      setReviewBusy(null);
    }
  }

  function downloadProfile() {
    if (!profile) {
      setShareError("Add a public profile record first.");
      return;
    }
    const blob = new Blob([profileHtml(profile)], { type: "text/html;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const link = document.createElement("a");
    link.href = url;
    link.download = "career-profile.html";
    link.click();
    URL.revokeObjectURL(url);
    setNotice("Profile card downloaded. It is a static file, not a hosted page.");
  }

  async function loadShare() {
    setShareError(null);
    try {
      setShare((await api.growthShare()).text);
    } catch (cause) {
      setShare(null);
      setShareError(
        cause instanceof ApiError && cause.status === 404
          ? "Add a public profile record first."
          : cause instanceof ApiError ? cause.message : String(cause),
      );
    }
  }

  async function copyShare() {
    if (!share) return;
    try {
      await navigator.clipboard.writeText(share);
      setNotice("Share text copied.");
    } catch {
      setNotice("Copy failed. Select the text and copy it manually.");
    }
  }

  return (
    <div className="space-y-8">
      <PageHeader
        eyebrow="Career growth"
        title={<>Build the evidence, then the career.</>}
        lede="A working surface for the work that does not fit in an application row: wins, stories, drills, contacts, offers, and the plan that connects them. Every number below is computed from records you add."
        aside={<Button variant="primary" onClick={() => startAdd(KINDS[groupKinds[0]].kind)}><Plus size={13} weight="bold" aria-hidden /> Add record</Button>}
      />

      {notice ? <FormNotice>{notice}</FormNotice> : null}
      {overview.error ? <FormError>{overview.error.message}</FormError> : null}
      {items.error ? <FormError>{items.error.message}</FormError> : null}

      <section className="grid gap-6 lg:grid-cols-[minmax(0,1.35fr)_minmax(0,1fr)]">
        <Panel>
          <PanelHead label="This week" />
          <div className="space-y-5 p-4">
            <div className="grid grid-cols-2 gap-4 sm:grid-cols-4">
              <Stat label="Records" value={overview.data?.totalItems ?? "—"} />
              <Stat label="Open" value={overview.data?.byStatus.open ?? "—"} />
              <Stat label="Overdue" value={overview.data?.overdue.length ?? "—"} />
              <Stat label="Wins this week" value={overview.data?.bragThisWeek ?? "—"} />
            </div>
            {overview.loading ? <p className="text-[12px] text-ink-3">Loading measured state…</p> : null}
            {overview.data ? (
              <ul className="space-y-2">
                {overview.data.digest.map((line) => (
                  <li key={line} className="flex gap-2 text-[12.5px] leading-relaxed text-ink-2">
                    <ArrowRight size={12} className="mt-1 shrink-0 text-ink-3" aria-hidden />
                    <span>{line}</span>
                  </li>
                ))}
              </ul>
            ) : null}
          </div>
        </Panel>

        <Panel>
          <PanelHead label="Application pipeline" />
          <div className="space-y-4 p-4">
            {overview.data ? (
              <>
                <FunnelBars funnel={overview.data.funnel} />
                <div className="grid grid-cols-2 gap-3 border-t border-line pt-4">
                  <Stat label="Response" value={pct(overview.data.funnel.responseRate)} />
                  <Stat label="Interview" value={pct(overview.data.funnel.interviewRate)} />
                  <Stat label="Offer" value={pct(overview.data.funnel.offerRate)} />
                  <Stat label="Stale" value={overview.data.staleApplications.length} />
                </div>
                {overview.data.staleApplications.length ? (
                  <div className="space-y-1.5 border-t border-line pt-3">
                    <p className="font-mono text-[9px] uppercase tracking-[0.14em] text-ink-3">Silent for 14+ days</p>
                    {overview.data.staleApplications.slice(0, 4).map((application) => (
                      <p key={application.id} className="text-[11.5px] text-ink-2">
                        {application.company} · {application.role} <span className="text-ink-3">({application.ageDays}d)</span>
                      </p>
                    ))}
                  </div>
                ) : <p className="border-t border-line pt-3 text-[11.5px] text-ink-3">No stale applications.</p>}
              </>
            ) : <p className="text-[12px] text-ink-3">{overview.error ? "Pipeline unavailable." : "Loading…"}</p>}
          </div>
        </Panel>
      </section>

      <div className="flex flex-wrap gap-1.5 border-y border-line py-2">
        {GROUPS.map((entry) => {
          const count = records.filter((item) => KINDS[item.kind].group === entry.id).length;
          return (
            <button
              key={entry.id}
              type="button"
              onClick={() => { setGroup(entry.id); setFormOpen(false); }}
              className={cn(
                "px-3 py-1.5 font-mono text-[9.5px] uppercase tracking-[0.12em] transition-colors",
                group === entry.id ? "bg-ink text-canvas" : "text-ink-3 hover:text-ink",
              )}
              title={entry.hint}
            >
              {entry.label}<span className={cn("ml-1.5 tabular-nums", group === entry.id ? "text-canvas/60" : "text-ink-3/70")}>{count}</span>
            </button>
          );
        })}
      </div>

      {formOpen ? (
        <Panel>
          <PanelHead
            label={editing ? "Edit record" : `Add ${def.label.toLowerCase()}`}
            action={<button type="button" onClick={() => setFormOpen(false)} className="text-ink-3 hover:text-ink" aria-label="Close form"><X size={14} aria-hidden /></button>}
          />
          <div className="space-y-4 p-4">
            {formError ? <FormError>{formError}</FormError> : null}
            <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
              <Field label="Type">
                <Select
                  value={base.kind}
                  onChange={(event) => {
                    const kind = event.target.value as GrowthKind;
                    setBase((current) => ({ ...emptyInput(kind), title: current.title, tags: current.tags }));
                  }}
                >
                  {GROWTH_KINDS.map((kind) => <option key={kind} value={kind}>{KINDS[kind].label}</option>)}
                </Select>
              </Field>
              <Field label={def.titleLabel} className="sm:col-span-2">
                <Input value={base.title} onChange={(event) => setBase((current) => ({ ...current, title: event.target.value }))} placeholder={def.titlePlaceholder} maxLength={200} />
              </Field>
              <Field label="Status">
                <Select value={base.status} onChange={(event) => setBase((current) => ({ ...current, status: event.target.value as GrowthItem["status"] }))}>
                  {STATUSES.map((status) => <option key={status} value={status}>{status}</option>)}
                </Select>
              </Field>
              <Field label="Due date">
                <Input type="date" value={base.dueDate ?? ""} onChange={(event) => setBase((current) => ({ ...current, dueDate: event.target.value }))} />
              </Field>
              <Field label="Company">
                <Input value={base.company ?? ""} onChange={(event) => setBase((current) => ({ ...current, company: event.target.value }))} placeholder="Acme" />
              </Field>
              <Field label="Role">
                <Input value={base.role ?? ""} onChange={(event) => setBase((current) => ({ ...current, role: event.target.value }))} placeholder="Backend intern" />
              </Field>
              <Field label="Link">
                <Input type="url" value={base.url ?? ""} onChange={(event) => setBase((current) => ({ ...current, url: event.target.value }))} placeholder="https://…" />
              </Field>
              <Field label="Tags" hint="Comma separated. Stored without duplicates.">
                <Input value={tagsText} onChange={(event) => setTagsText(event.target.value)} placeholder="systems, rust" />
              </Field>
              {def.fields.map((field) => (
                <Field key={field.key} label={field.label} hint={field.hint} className={field.type === "textarea" ? "sm:col-span-2 lg:col-span-3" : ""}>
                  {field.type === "textarea" ? (
                    <Textarea value={fmt(base.data?.[field.key])} onChange={(event) => setData(field.key, event.target.value)} placeholder={field.placeholder} rows={3} />
                  ) : (
                    <Input type={field.type ?? "text"} value={fmt(base.data?.[field.key])} onChange={(event) => setData(field.key, event.target.value)} placeholder={field.placeholder} />
                  )}
                </Field>
              ))}
            </div>
            <FormActions>
              <Button variant="primary" onClick={save} disabled={busy}>{busy ? "Saving…" : editing ? "Save changes" : "Add record"}</Button>
              <Button variant="quiet" onClick={() => setFormOpen(false)} disabled={busy}>Cancel</Button>
            </FormActions>
          </div>
        </Panel>
      ) : null}

      <section className="grid gap-5 lg:grid-cols-2">
        {visible.length ? visible.map((item) => {
          const kind = KINDS[item.kind];
          const data = kind.fields
            .map((field) => ({ label: field.label, value: fmt(item.data?.[field.key]) }))
            .filter((entry) => entry.value)
            .slice(0, 3);
          return (
            <article key={item.id} className="border border-line bg-canvas px-5 py-4">
              <div className="flex items-start justify-between gap-3">
                <div className="min-w-0">
                  <p className="font-mono text-[9px] uppercase tracking-[0.14em] text-ink-3">{kind.label}</p>
                  <h2 className="mt-1.5 text-[15.5px] font-semibold leading-snug tracking-[-0.02em] text-ink">{item.title}</h2>
                  <p className="mt-1 text-[11.5px] text-ink-3">{[item.company, item.role].filter(Boolean).join(" · ") || "No company or role attached"}</p>
                </div>
                <div className="flex shrink-0 items-center gap-1.5">
                  <Badge tone={item.status === "archived" ? "quiet" : "line"}>{item.status}</Badge>
                  <button type="button" onClick={() => startEdit(item)} className="p-1 text-ink-3 hover:text-ink" aria-label={`Edit ${item.title}`}><PencilSimple size={12} aria-hidden /></button>
                  <DeleteButton label={`Delete ${item.title}`} onClick={() => remove(item)} disabled={busy} />
                </div>
              </div>
              {data.length ? (
                <dl className="mt-4 space-y-1.5 border-t border-line pt-3">
                  {data.map((entry) => (
                    <div key={entry.label} className="grid grid-cols-[92px_minmax(0,1fr)] gap-2">
                      <dt className="font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">{entry.label}</dt>
                      <dd className="line-clamp-2 text-[11.5px] leading-relaxed text-ink-2">{entry.value}</dd>
                    </div>
                  ))}
                </dl>
              ) : <p className="mt-4 border-t border-line pt-3 text-[11.5px] text-ink-3">No details yet. Edit to add the evidence.</p>}
              <div className="mt-3 flex flex-wrap items-center gap-2 text-[10.5px] text-ink-3">
                {item.dueDate ? <span>Due {item.dueDate}</span> : null}
                {item.url ? <a href={item.url} target="_blank" rel="noreferrer" className="underline decoration-line-strong underline-offset-2 hover:text-ink">Open link</a> : null}
                {item.tags.map((tag) => <span key={tag} className="border border-line px-1.5 py-0.5">{tag}</span>)}
              </div>
            </article>
          );
        }) : (
          <div className="border border-dashed border-line px-6 py-12 lg:col-span-2">
            <p className="text-[13px] text-ink-2">Nothing in {GROUPS.find((entry) => entry.id === group)?.label.toLowerCase()} yet.</p>
            <p className="mt-1 text-[11.5px] text-ink-3">Add a record to make this section real.</p>
            <div className="mt-4 flex flex-wrap gap-2">
              {groupKinds.map((kind) => <Button key={kind} variant="quiet" onClick={() => startAdd(kind)}><Plus size={11} aria-hidden /> {KINDS[kind].label}</Button>)}
            </div>
          </div>
        )}
      </section>

      {group === "applications" ? (
        <Panel>
          <PanelHead label="Application experiments" />
          <div className="grid gap-4 p-4 sm:grid-cols-3">
            <Stat label="Variants" value={records.filter((item) => item.kind === "resume_variant").length} />
            <Stat label="Follow-ups open" value={records.filter((item) => item.kind === "follow_up" && item.status !== "done" && item.status !== "archived").length} />
            <Stat label="Offers logged" value={overview.data?.offers.length ?? "—"} />
            <div className="sm:col-span-3">
              {overview.data?.variantPerformance.length ? (
                <div className="space-y-2 border-t border-line pt-3">
                  <p className="font-mono text-[9px] uppercase tracking-[0.14em] text-ink-3">By resume variant</p>
                  {overview.data.variantPerformance.map((variant) => (
                    <div key={variant.variantId} className="grid grid-cols-[minmax(0,1fr)_repeat(3,42px)] items-center gap-2 text-[11.5px] text-ink-2">
                      <span className="truncate">{variant.title}</span>
                      <span className="text-right tabular-nums" title="Applications">{variant.applications}</span>
                      <span className="text-right tabular-nums" title="Responses">{variant.responses}</span>
                      <span className="text-right tabular-nums" title="Interviews">{variant.interviews}</span>
                    </div>
                  ))}
                  <p className="font-mono text-[8.5px] uppercase tracking-[0.1em] text-ink-3">Applications · responses · interviews</p>
                  {overview.data.unassignedApplications ? <p className="text-[11px] text-ink-3">{overview.data.unassignedApplications} application(s) have no variant linked.</p> : null}
                </div>
              ) : (
                <p className="border-t border-line pt-3 text-[12px] leading-relaxed text-ink-2">No application has a resume variant linked yet. Add the link on Applications, or create a variant here.</p>
              )}
              {overview.data?.sourcePerformance.length ? (
                <div className="space-y-2 border-t border-line pt-3">
                  <p className="font-mono text-[9px] uppercase tracking-[0.14em] text-ink-3">By source</p>
                  {overview.data.sourcePerformance.map((source) => (
                    <div key={source.source} className="grid grid-cols-[minmax(0,1fr)_repeat(3,42px)] items-center gap-2 text-[11.5px] text-ink-2">
                      <span className="truncate">{source.source}</span>
                      <span className="text-right tabular-nums" title="Applications">{source.applications}</span>
                      <span className="text-right tabular-nums" title="Responses">{source.responses}</span>
                      <span className="text-right tabular-nums" title="Interviews">{source.interviews}</span>
                    </div>
                  ))}
                  <p className="font-mono text-[8.5px] uppercase tracking-[0.1em] text-ink-3">Applications · responses · interviews</p>
                  {overview.data.unattributedApplications ? <p className="text-[11px] text-ink-3">{overview.data.unattributedApplications} application(s) have no source recorded.</p> : null}
                </div>
              ) : null}
            </div>
          </div>
        </Panel>
      ) : null}

      {group === "applications" && records.some((item) => item.kind === "offer") ? (
        <Panel>
          <PanelHead label="Offer comparison" />
          <div className="grid gap-3 p-4 md:grid-cols-2 xl:grid-cols-3">
            {records
              .filter((item) => item.kind === "offer")
              .sort((a, b) => (a.dueDate ?? "9999").localeCompare(b.dueDate ?? "9999"))
              .map((offer) => {
                const days = daysUntil(offer.data?.deadline ?? offer.dueDate, today);
                return (
                  <article key={offer.id} className="border border-line bg-canvas p-3">
                    <div className="flex items-start justify-between gap-2">
                      <div>
                        <p className="text-[13px] font-semibold text-ink">{offer.title}</p>
                        <p className="mt-1 text-[10.5px] text-ink-3">{fmt(offer.data?.location) || "Location not recorded"}</p>
                      </div>
                      {days != null ? (
                        <Badge tone={days <= 7 ? "solid" : "line"}>
                          {days < 0 ? "past deadline" : days === 0 ? "today" : `${days}d`}
                        </Badge>
                      ) : <Badge tone="quiet">no deadline</Badge>}
                    </div>
                    <dl className="mt-3 space-y-1.5 border-t border-line pt-2">
                      {[
                        ["Compensation", fmt(offer.data?.compensation)],
                        ["Annual total", annualTotal(offer.data) == null ? "not recorded" : money(annualTotal(offer.data), offer.data?.currency)],
                        ["Growth", fmt(offer.data?.growth)],
                        ["Decision", fmt(offer.data?.decision)],
                      ].map(([label, value]) => (
                        <div key={label} className="grid grid-cols-[88px_minmax(0,1fr)] gap-2">
                          <dt className="font-mono text-[8.5px] uppercase tracking-[0.1em] text-ink-3">{label}</dt>
                          <dd className="text-[11px] leading-relaxed text-ink-2">{value || "not recorded"}</dd>
                        </div>
                      ))}
                    </dl>
                  </article>
                );
              })}
          </div>
          <p className="border-t border-line px-4 py-3 text-[11px] leading-relaxed text-ink-3">
            The annual total is arithmetic on the base, bonus and equity fields you recorded. It is not a market estimate and does not value benefits that were not entered.
          </p>
        </Panel>
      ) : null}

      {group === "applications" && records.some((item) => item.kind === "offer") ? (
        <Panel>
          <PanelHead label="Negotiation prep" />
          <div className="divide-y divide-line">
            {records.filter((item) => item.kind === "offer").map((offer) => (
              <div key={offer.id} className="grid gap-3 px-4 py-3 md:grid-cols-[minmax(0,0.8fr)_minmax(0,1.4fr)]">
                <div>
                  <p className="text-[12.5px] font-semibold text-ink">{offer.title}</p>
                  <p className="mt-1 font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">{fmt(offer.data?.deadline) || offer.dueDate || "no deadline recorded"}</p>
                </div>
                <dl className="grid gap-2 sm:grid-cols-2">
                  {[
                    ["Must-haves", fmt(offer.data?.mustHaves)],
                    ["Walk-away", fmt(offer.data?.walkAway)],
                    ["Counter questions", fmt(offer.data?.counter)],
                    ["Recorded total", annualTotal(offer.data) == null ? "not recorded" : money(annualTotal(offer.data), offer.data?.currency)],
                    ["Counter total", annualTotal(offer.data, "counter") == null ? "not recorded" : money(annualTotal(offer.data, "counter"), offer.data?.currency)],
                    ["Difference", (() => {
                      const current = annualTotal(offer.data);
                      const counter = annualTotal(offer.data, "counter");
                      return current == null || counter == null ? "not available" : money(counter - current, offer.data?.currency);
                    })()],
                  ].map(([label, value]) => (
                    <div key={label}>
                      <dt className="font-mono text-[8.5px] uppercase tracking-[0.1em] text-ink-3">{label}</dt>
                      <dd className="mt-0.5 whitespace-pre-line text-[11px] leading-relaxed text-ink-2">{value || "not recorded"}</dd>
                    </div>
                  ))}
                </dl>
              </div>
            ))}
          </div>
          <p className="border-t border-line px-4 py-3 text-[11px] leading-relaxed text-ink-3">
            Prep only. The difference is the counter total minus the recorded total; no salary target or recruiter response is generated.
          </p>
        </Panel>
      ) : null}

      {group === "plan" && records.some((item) => item.kind === "career_path") ? (
        <Panel>
          <PanelHead label="Written paths" />
          <div className="grid gap-3 p-4 md:grid-cols-2">
            {records.filter((item) => item.kind === "career_path").map((path) => (
              <article key={path.id} className="border border-line bg-canvas p-4">
                <p className="font-mono text-[9px] uppercase tracking-[0.14em] text-ink-3">{fmt(path.data?.timeline) || "timeline not set"}</p>
                <h3 className="mt-1.5 text-[14px] font-semibold text-ink">{path.title}</h3>
                <div className="mt-3 space-y-2 text-[11.5px] leading-relaxed text-ink-2">
                  <p><span className="font-mono text-[8.5px] uppercase tracking-[0.1em] text-ink-3">Now</span><br />{fmt(path.data?.current) || "not recorded"}</p>
                  <p><span className="font-mono text-[8.5px] uppercase tracking-[0.1em] text-ink-3">Target</span><br />{fmt(path.data?.target) || "not recorded"}</p>
                  <p className="whitespace-pre-line"><span className="font-mono text-[8.5px] uppercase tracking-[0.1em] text-ink-3">Steps</span><br />{fmt(path.data?.steps) || "No steps written yet."}</p>
                </div>
              </article>
            ))}
          </div>
          <p className="border-t border-line px-4 py-3 text-[11px] leading-relaxed text-ink-3">
            This is a written path, not a simulator. No salary, demand or probability figure is inferred.
          </p>
        </Panel>
      ) : null}

      {group === "interview" ? (
        <Panel>
          <PanelHead label="Review queue" />
          <div className="space-y-2 p-4">
            {records.filter((item) => item.kind === "interview_drill" && item.status !== "done" && item.status !== "archived").length === 0 ? (
              <p className="text-[12px] text-ink-3">No drills yet. Add one and set its due date to schedule a second pass.</p>
            ) : records
              .filter((item) => item.kind === "interview_drill" && item.status !== "done" && item.status !== "archived")
              .sort((a, b) => (a.dueDate ?? "9999").localeCompare(b.dueDate ?? "9999"))
              .map((item) => (
                <div key={item.id} className="flex flex-wrap items-center justify-between gap-3 border-b border-line pb-2 last:border-0 last:pb-0">
                  <div className="min-w-0">
                    <p className="text-[12px] text-ink-2">{item.title}</p>
                    <span className={cn("font-mono text-[9px] uppercase tracking-[0.1em]", item.dueDate && item.dueDate <= today ? "text-ink" : "text-ink-3")}>
                      {item.dueDate ? (item.dueDate <= today ? "review now" : `review ${item.dueDate}`) : "unscheduled"}
                    </span>
                  </div>
                  <div className="flex items-center gap-1">
                    {([
                      ["Again", 2],
                      ["Good", 7],
                      ["Strong", 14],
                    ] as [string, number][]).map(([label, days]) => (
                      <Button
                        key={label}
                        variant="quiet"
                        disabled={reviewBusy !== null}
                        onClick={() => void reschedule(item, days)}
                        title={`Review ${label.toLowerCase()}: next in ${days} days`}
                      >
                        {reviewBusy === item.id ? "…" : label}
                      </Button>
                    ))}
                  </div>
                </div>
              ))}
          </div>
        </Panel>
      ) : null}

      {group === "interview" ? (
        <Panel>
          <PanelHead
            label="Local mock"
            action={
              mockQueue.length ? (
                <Button variant="quiet" onClick={() => { setMockOpen((open) => !open); setMockIndex(0); setMockRevealed(false); }}>
                  {mockOpen ? "Close" : "Start"}
                </Button>
              ) : undefined
            }
          />
          <div className="space-y-3 p-4">
            {!mockOpen ? (
              <p className="text-[12px] leading-relaxed text-ink-3">
                Runs through your own drills and STAR stories one at a time. No model is called and no question is invented.
              </p>
            ) : mockItem ? (
              <>
                <p className="font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3">
                  {mockIndex + 1} / {mockQueue.length} · {KINDS[mockItem.kind].label}
                </p>
                <p className="text-[15px] font-semibold leading-snug text-ink">
                  {fmt(mockItem.data?.question) || mockItem.title}
                </p>
                {mockRevealed ? (
                  <div className="space-y-2 border-t border-line pt-3 text-[12px] leading-relaxed text-ink-2">
                    {mockItem.kind === "star_story" ? (
                      ["situation", "task", "action", "result"].map((key) => (
                        <p key={key}><span className="font-mono text-[8.5px] uppercase tracking-[0.1em] text-ink-3">{key}</span><br />{fmt(mockItem.data?.[key]) || "not recorded"}</p>
                      ))
                    ) : (
                      <p>{fmt(mockItem.data?.answer) || "No answer saved yet."}</p>
                    )}
                  </div>
                ) : null}
                <FormActions>
                  {!mockRevealed ? (
                    <Button variant="primary" onClick={() => setMockRevealed(true)}>Reveal</Button>
                  ) : (
                    <Button variant="quiet" onClick={() => { setMockRevealed(false); setMockIndex((index) => (index + 1) % mockQueue.length); }}>
                      Next question
                    </Button>
                  )}
                  {mockItem.kind === "interview_drill" ? (
                    <Button variant="quiet" disabled={reviewBusy !== null} onClick={() => void reschedule(mockItem, 2)}>
                      Again · 2d
                    </Button>
                  ) : null}
                </FormActions>
              </>
            ) : (
              <p className="text-[12px] text-ink-3">Nothing to run yet. Add a drill or a STAR story first.</p>
            )}
          </div>
        </Panel>
      ) : null}

      {group === "proof" ? (
        <Panel>
          <PanelHead label="Evidence index" />
          <div className="space-y-3 p-4">
            {(() => {
              const skills = new Map<string, number>();
              for (const item of records) {
                const named = item.kind === "skill_evidence"
                  ? [item.title]
                  : fmt(item.data?.skills).split(",");
                for (const raw of named) {
                  const skill = raw.trim();
                  if (skill) skills.set(skill, (skills.get(skill) ?? 0) + 1);
                }
              }
              if (!skills.size) return <p className="text-[12px] text-ink-3">No skill is named by a proof record yet. Add skill evidence or a brag entry with skills.</p>;
              return (
                <>
                  <div className="flex flex-wrap gap-2">
                    {[...skills.entries()].sort((a, b) => b[1] - a[1]).map(([skill, count]) => (
                      <span key={skill} className="border border-line px-2 py-1 text-[11px] text-ink-2">
                        {skill} <span className="ml-1 font-mono text-[9px] text-ink-3">{count}</span>
                      </span>
                    ))}
                  </div>
                  <p className="text-[11px] leading-relaxed text-ink-3">Counts the proof records that name a skill. It is not a proficiency score and does not infer a level.</p>
                </>
              );
            })()}
          </div>
        </Panel>
      ) : null}

      {group === "plan" && records.some((item) => item.kind === "commitment" && item.status !== "done" && item.status !== "archived") ? (
        <Panel>
          <PanelHead label="Accountability" />
          <div className="divide-y divide-line">
            {records
              .filter((item) => item.kind === "commitment" && item.status !== "done" && item.status !== "archived")
              .map((item) => (
                <div key={item.id} className="flex flex-wrap items-center justify-between gap-2 px-4 py-3">
                  <div className="min-w-0">
                    <p className="text-[12px] text-ink-2">{item.title}</p>
                    <p className="mt-0.5 font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
                      {fmt(item.data?.lastCheckIn) ? `last check-in ${fmt(item.data?.lastCheckIn)}` : "no check-in yet"}
                      {item.dueDate ? ` · due ${item.dueDate}` : ""}
                    </p>
                  </div>
                  <Button variant="quiet" disabled={reviewBusy !== null} onClick={() => void checkIn(item)}>
                    {reviewBusy === item.id ? "Saving…" : "Check in · +7d"}
                  </Button>
                </div>
              ))}
          </div>
        </Panel>
      ) : null}

      {group === "profile" ? (
        <Panel>
          <PanelHead
            label="Share card"
            action={
              <div className="flex items-center gap-1">
                <Button variant="quiet" onClick={loadShare}><ShareNetwork size={12} aria-hidden /> Preview</Button>
                <Button variant="quiet" onClick={downloadProfile}><Copy size={12} aria-hidden /> Download HTML</Button>
              </div>
            }
          />
          <div className="space-y-3 p-4">
            {shareError ? <FormNotice>{shareError}</FormNotice> : null}
            {share ? (
              <>
                <pre className="whitespace-pre-wrap border border-line bg-canvas p-4 text-[12px] leading-relaxed text-ink-2">{share}</pre>
                <FormActions><Button variant="quiet" onClick={copyShare}><Copy size={12} aria-hidden /> Copy</Button></FormActions>
              </>
            ) : <p className="text-[12px] leading-relaxed text-ink-3">Preview generates plain text from the active profile record. Download writes one static HTML file; nothing is uploaded or hosted.</p>}
          </div>
        </Panel>
      ) : null}

      <section className="grid gap-4 border-t border-line pt-6 sm:grid-cols-2 lg:grid-cols-4">
        {[
          { icon: Trophy, label: "Proof", text: "Capture wins while the numbers are fresh." },
          { icon: Target, label: "Practice", text: "Turn gaps into drills with a real due date." },
          { icon: UsersThree, label: "Network", text: "Keep the ask and the person in one place." },
          { icon: Compass, label: "Direction", text: "Compare offers against a written path." },
        ].map((entry) => (
          <div key={entry.label} className="flex gap-3">
            <entry.icon size={16} className="mt-0.5 shrink-0 text-ink-3" aria-hidden />
            <div>
              <p className="font-mono text-[9px] uppercase tracking-[0.14em] text-ink-3">{entry.label}</p>
              <p className="mt-1 text-[11.5px] leading-relaxed text-ink-2">{entry.text}</p>
            </div>
          </div>
        ))}
      </section>
    </div>
  );
}
