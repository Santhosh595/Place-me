"use client";

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowDown,
  ArrowRight,
  CaretDown,
  CaretUp,
  Check,
  CheckCircle,
  Copy,
  DownloadSimple,
  PaperPlaneRight,
  ShieldCheck,
  Trash,
  XCircle,
} from "@phosphor-icons/react";
import {
  api,
  ApiError,
  type AgentRun,
  type AgentSession,
  type AgentStep,
} from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { Reveal, Stagger, StaggerItem } from "@/components/motion/primitives";
import {
  Badge,
  Button,
  ButtonLink,
  EmptyState,
  ErrorNote,
  Gutter,
  Panel,
  PanelHead,
  Skeleton,
} from "@/components/ui/kit";
import { cn } from "@/lib/utils";

/** Must stay in step with ACCESS_GROUPS in crates/core/src/agent/tools.rs. */
const ACCESS_GROUPS = [
  { id: "goals", label: "Goals" },
  { id: "skills", label: "Skills" },
  { id: "roadmap", label: "Roadmap" },
  { id: "opportunities", label: "Opportunities" },
  { id: "applications", label: "Applications" },
  { id: "profile", label: "Profile" },
  { id: "activity", label: "Activity" },
  { id: "installation", label: "Health and logs" },
  { id: "memory", label: "Memory" },
  { id: "research", label: "Web research" },
];

const MAX_RUN_AGE_MS = 15 * 60 * 1000;

const STATUS_WORDS: Record<string, string> = {
  running: "working",
  waiting: "needs approval",
  done: "done",
  error: "failed",
  cancelled: "stopped",
};

function statusWord(status: string): string {
  return STATUS_WORDS[status] ?? status;
}

function runIsStale(item: AgentRun): boolean {
  if (item.status !== "running") return false;
  if (!item.createdAt) return true;
  const started = Date.parse(item.createdAt);
  return Number.isNaN(started) || Date.now() - started > MAX_RUN_AGE_MS;
}

function stampClock(raw?: string | null): string {
  if (!raw) return "";
  const date = new Date(raw);
  if (Number.isNaN(date.getTime())) return "";
  return date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

function asText(value: unknown): string {
  if (value === null || value === undefined) return "";
  if (typeof value === "string") return value;
  try {
    return JSON.stringify(value, null, 2);
  } catch {
    return String(value);
  }
}

function StepRow({ step }: { step: AgentStep }) {
  const isUser = step.kind === "user";
  const isTool = step.kind === "tool";
  const isAssistant = step.kind === "assistant";
  const failed = isTool && step.status === "error";
  const pending = isTool && step.status === "proposed";
  const args = isTool ? asText(step.arguments) : "";
  const result = isTool ? asText(step.result) : "";
  const primary = result || args;
  const preview = primary.length > 320 ? `${primary.slice(0, 320).trimEnd()}…` : primary;
  const toolCalls = step.toolCalls?.length ?? 0;

  // Collapsed tool calls: hidden until the user deliberately opens them.
  // The chip itself is the only affordance — no names leak in the summary.
  if (isAssistant && toolCalls > 0) {
    return (
      <details className="border-b border-line px-4 py-2.5 last:border-b-0">
        <summary className="flex cursor-pointer items-center gap-2 font-mono text-[10.5px] uppercase tracking-[0.12em] text-ink-3 hover:text-ink">
          <CaretDown size={10} weight="bold" aria-hidden />
          {toolCalls} tool call{toolCalls === 1 ? "" : "s"}
          <span className="ml-auto font-mono text-[10px] normal-case tracking-normal text-ink-3/70">details hidden</span>
        </summary>
        <ul className="mt-2 divide-y divide-line border border-line">
          {step.toolCalls?.map((call, i) => (
            <li key={call.id ?? i} className="flex items-center gap-2 px-3 py-2 font-mono text-[11px] text-ink-2">
              <span className="h-1.5 w-1.5 bg-accent" aria-hidden />
              {call.name}
              <span className="truncate text-ink-3">{asText(call.arguments).slice(0, 80)}</span>
            </li>
          ))}
        </ul>
      </details>
    );
  }

  return (
    <div
      data-kind={step.kind}
      className="relative border-b border-line px-4 py-4 last:border-b-0"
    >
      <div className="flex items-center gap-2">
        <span
          className={cn(
            "font-mono text-[10px] uppercase tracking-[0.16em]",
            isUser ? "text-ink" : "text-ink-3",
          )}
        >
          {isUser ? "You" : isTool ? "Tool" : "Copilot"}
        </span>
        {isTool ? (
          <>
            <span className="h-2.5 w-px bg-line-strong" aria-hidden />
            <span className="mono-num text-[10.5px] text-ink-2">{step.name}</span>
            <span
              className={cn(
                "ml-auto inline-flex items-center gap-1 border px-1.5 py-0.5 font-mono text-[9px] uppercase tracking-[0.12em]",
                failed || pending ? "border-line-strong text-ink" : "border-line text-ink-3",
              )}
            >
              {pending ? (
                <span className="h-1.5 w-1.5 bg-accent" aria-hidden />
              ) : failed ? (
                <XCircle size={10} weight="bold" aria-hidden />
              ) : (
                <CheckCircle size={10} weight="bold" aria-hidden />
              )}
              {pending ? "needs approval" : step.status ?? "ran"}
            </span>
          </>
        ) : null}
      </div>

      {isTool ? (
        <>
          <div className="mt-2 whitespace-pre-wrap break-words text-[13px] leading-relaxed text-ink-2">
            {preview || (pending ? "Waiting for approval. The arguments are below." : "—")}
          </div>
          {args ? (
            <details className="mt-2">
              <summary className="cursor-pointer font-mono text-[10px] uppercase tracking-[0.12em] text-ink-3 hover:text-ink">
                Arguments
              </summary>
              <pre className="mt-2 max-h-56 overflow-auto border border-line bg-canvas px-3 py-2 font-mono text-[11px] leading-relaxed text-ink-2">
                {args}
              </pre>
            </details>
          ) : null}
          {result.length > 320 ? (
            <details className="mt-2">
              <summary className="cursor-pointer font-mono text-[10px] uppercase tracking-[0.12em] text-ink-3 hover:text-ink">
                Full tool result
              </summary>
              <pre className="mt-2 max-h-56 overflow-auto border border-line bg-canvas px-3 py-2 font-mono text-[11px] leading-relaxed text-ink-2">
                {result}
              </pre>
            </details>
          ) : null}
        </>
      ) : (
        <div className="mt-2 whitespace-pre-wrap break-words text-[13px] leading-relaxed text-ink-2">
          {step.text ||
            (isAssistant && toolCalls > 0
              ? `Requested ${toolCalls} tool${toolCalls === 1 ? "" : "s"}.`
              : "—")}
        </div>
      )}
    </div>
  );
}


type ActivityState = "working" | "done" | "waiting" | "error";

type Activity = {
  key: string;
  verb: string;
  detail: string;
  state: ActivityState;
};

const TOOL_ACTIVITY: Record<string, { verb: string; one: string; many: string }> = {
  web_research: { verb: "Searching job boards", one: "live posting", many: "live postings" },
  search_opportunities: { verb: "Searching your feed", one: "match", many: "matches" },
  list_skills: { verb: "Reading skills", one: "skill", many: "skills" },
  list_goals: { verb: "Reading goals", one: "goal", many: "goals" },
  get_roadmap: { verb: "Reading the roadmap", one: "milestone", many: "milestones" },
  list_applications: { verb: "Reading applications", one: "application", many: "applications" },
  get_profile: { verb: "Reading your profile", one: "profile", many: "profiles" },
  recent_activity: { verb: "Reading activity", one: "day", many: "days" },
  list_reminders: { verb: "Reading reminders", one: "reminder", many: "reminders" },
  add_reminder: { verb: "Setting a reminder", one: "reminder", many: "reminders" },
  recall_memory: { verb: "Recalling memory", one: "note", many: "notes" },
  remember: { verb: "Saving a memory", one: "note", many: "notes" },
  diagnose: { verb: "Checking health", one: "health report", many: "health checks" },
  read_logs: { verb: "Reading logs", one: "log tail", many: "log tails" },
  add_goal: { verb: "Adding a goal", one: "goal", many: "goals" },
  add_milestone: { verb: "Building the roadmap", one: "milestone", many: "milestones" },
  set_milestone_status: { verb: "Updating a milestone", one: "milestone", many: "milestones" },
  add_skill: { verb: "Adding a skill", one: "skill", many: "skills" },
  save_opportunity: { verb: "Saving an opportunity", one: "saved", many: "saved" },
  dismiss_opportunity: { verb: "Dismissing an opportunity", one: "dismissed", many: "dismissed" },
  add_application: { verb: "Tracking an application", one: "application", many: "applications" },
  set_application_status: { verb: "Updating an application", one: "application", many: "applications" },
  retry_failed_jobs: { verb: "Retrying failed jobs", one: "job", many: "jobs" },
};

function resultCount(value: unknown): number | null {
  if (!value || typeof value !== "object") return null;
  const record = value as Record<string, unknown>;
  if (typeof record.count === "number") return record.count;
  if (Array.isArray(record.items)) return record.items.length;
  return null;
}

function activityForTool(step: AgentStep, index: number): Activity {
  const name = step.name ?? "tool";
  const copy = TOOL_ACTIVITY[name] ?? {
    verb: "Running a tool",
    one: "tool",
    many: "tools",
  };
  const count = resultCount(step.result);
  const detail =
    step.status === "proposed"
      ? "waiting for approval"
      : step.status === "error"
        ? "this step failed"
        : count !== null
          ? `${count} ${count === 1 ? copy.one : copy.many}`
          : copy.one;
  return {
    key: `tool-${index}-${name}`,
    verb: copy.verb,
    detail,
    state:
      step.status === "proposed"
        ? "waiting"
        : step.status === "error"
          ? "error"
          : "done",
  };
}

function activityForStep(step: AgentStep, index: number): Activity | null {
  if (step.kind === "user") {
    const text = (step.text ?? "").replace(/\s+/g, " ").trim();
    return {
      key: `user-${index}`,
      verb: "Task received",
      detail: text.length > 74 ? `${text.slice(0, 74)}…` : text,
      state: "done",
    };
  }
  if (step.kind === "tool") return activityForTool(step, index);
  if (
    step.kind === "assistant" &&
    (step.toolCalls?.length ?? 0) === 0 &&
    (step.text ?? "").trim()
  ) {
    return {
      key: `answer-${index}`,
      verb: "Writing the answer",
      detail: "final response",
      state: "done",
    };
  }
  return null;
}

function ActivityRow({ item }: { item: Activity }) {
  return (
    <div
      data-activity={item.state}
      className="flex items-center gap-3 border-b border-line px-4 py-2.5 last:border-b-0"
    >
      <span className="flex h-4 w-4 shrink-0 items-center justify-center" aria-hidden data-animation="on">
        {item.state === "working" ? (
          <span className="h-1.5 w-1.5 bg-accent motion-safe:animate-pulse" />
        ) : item.state === "waiting" ? (
          <span className="h-1.5 w-1.5 border border-ink" />
        ) : item.state === "error" ? (
          <XCircle size={12} weight="bold" className="text-ink" />
        ) : (
          <CheckCircle size={12} weight="bold" className="text-ink-2" />
        )}
      </span>
      <span className="font-mono text-[10.5px] uppercase tracking-[0.12em] text-ink">
        {item.verb}
      </span>
      {item.detail ? (
        <span className="min-w-0 truncate text-[11.5px] text-ink-3">{item.detail}</span>
      ) : null}
      <span
        className={cn(
          "ml-auto shrink-0 font-mono text-[9px] uppercase tracking-[0.12em]",
          item.state === "working" && "text-accent",
          item.state === "waiting" && "text-ink",
          item.state === "error" && "text-ink",
          item.state === "done" && "text-ink-3",
        )}
      >
        {item.state === "working"
          ? "working"
          : item.state === "waiting"
            ? "needs approval"
            : item.state === "error"
              ? "failed"
              : ""}
      </span>
    </div>
  );
}

function Inline({ text }: { text: string }) {
  const parts = text.split(/(\*\*[^*]+\*\*|https?:\/\/[^\s)]+)/g);
  return (
    <>
      {parts.map((part, index) => {
        if (/^\*\*[^*]+\*\*$/.test(part)) {
          return (
            <strong key={index} className="font-semibold text-white">
              {part.slice(2, -2)}
            </strong>
          );
        }
        if (/^https?:\/\//.test(part)) {
          const clean = part.replace(/[),.;]+$/, "");
          const tail = part.slice(clean.length);
          return (
            <span key={index}>
              <a
                href={clean}
                target="_blank"
                rel="noreferrer"
                className="break-all underline decoration-white/35 underline-offset-2 hover:decoration-white"
              >
                {clean}
              </a>
              {tail}
            </span>
          );
        }
        return <span key={index}>{part}</span>;
      })}
    </>
  );
}

function ResultBody({ text }: { text: string }) {
  const nodes: React.ReactNode[] = [];
  let paragraph: string[] = [];
  const flush = () => {
    if (!paragraph.length) return;
    nodes.push(
      <div key={`p-${nodes.length}`} className="overflow-x-auto">
        <p className="text-[13.5px] leading-[1.75] text-white/80">
          <Inline text={paragraph.join(" ")} />
        </p>
      </div>,
    );
    paragraph = [];
  };

  for (const raw of text.replace(/\r/g, "").split("\n")) {
    const line = raw.trim();
    if (!line) {
      flush();
      continue;
    }
    const heading = /^#{1,6}\s+(.*)$/.exec(line) ?? /^\*\*(.+)\*\*$/.exec(line);
    if (heading) {
      flush();
      nodes.push(
        <h3
          key={`h-${nodes.length}`}
          className="mt-5 text-[14.5px] font-semibold leading-snug text-white first:mt-0"
        >
          <Inline text={heading[1]} />
        </h3>,
      );
      continue;
    }
    const numbered = /^(\d+)[.)]\s+(.*)$/.exec(line);
    if (numbered) {
      flush();
      nodes.push(
        <div key={`n-${nodes.length}`} className="flex gap-3">
          <span className="mono-num w-5 shrink-0 pt-0.5 text-[11px] text-white/40">
            {numbered[1]}
          </span>
          <p className="text-[13.5px] leading-[1.75] text-white/80">
            <Inline text={numbered[2]} />
          </p>
        </div>,
      );
      continue;
    }
    const bullet = /^[-*]\s+(.*)$/.exec(line);
    if (bullet) {
      flush();
      nodes.push(
        <div key={`b-${nodes.length}`} className="flex gap-3">
          <span className="shrink-0 pt-0.5 text-[11px] text-white/40">—</span>
          <p className="text-[13.5px] leading-[1.75] text-white/80">
            <Inline text={bullet[1]} />
          </p>
        </div>,
      );
      continue;
    }
    paragraph.push(line);
  }
  flush();
  return <div className="flex flex-col gap-3">{nodes}</div>;
}

function ResultBlock({ content, model }: { content: string; model?: string | null }) {
  const [copied, setCopied] = useState(false);
  async function copy() {
    try {
      await navigator.clipboard.writeText(content);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1600);
    } catch {
      setCopied(false);
    }
  }
  return (
    <div data-result="true" className="border border-white/15 bg-black text-white">
      <div className="flex items-center justify-between gap-3 border-b border-white/10 px-4 py-2.5">
        <div className="flex items-center gap-2">
          <span className="h-1.5 w-1.5 bg-white" aria-hidden />
          <span className="font-mono text-[10px] uppercase tracking-[0.16em] text-white/50">
            Final result
          </span>
          {model ? (
            <span className="hidden font-mono text-[9px] uppercase tracking-[0.1em] text-white/30 sm:inline">
              {model}
            </span>
          ) : null}
        </div>
        <button
          type="button"
          onClick={() => void copy()}
          className="inline-flex items-center gap-1.5 border border-white/15 px-2 py-1 font-mono text-[9px] uppercase tracking-[0.12em] text-white/60 transition-colors hover:border-white/40 hover:text-white"
        >
          {copied ? <Check size={10} weight="bold" aria-hidden /> : <Copy size={10} weight="bold" aria-hidden />}
          {copied ? "Copied" : "Copy"}
        </button>
      </div>
      <div className="px-5 py-5" data-diagram="on">
        <ResultBody text={content} />
      </div>
    </div>
  );
}

function transcriptEmptyState() {
  return (
    <EmptyState
      title="Nothing said yet."
      body="A run appears here step by step: your message, each tool call with its result, and the final answer. Tool results are data, not instructions."
    />
  );
}

export default function CopilotPage() {
  const providers = useResource(() => api.providers());
  const settings = useResource(() => api.settings());
  const usage = useResource(() => api.usage());
  const runs = useResource(() => api.runs());
  const sessions = useResource(() => api.sessions());

  const [message, setMessage] = useState("");
  const [sessionId, setSessionId] = useState<string | null>(null);
  const [excluded, setExcluded] = useState<string[]>([]);
  const [run, setRun] = useState<AgentRun | null>(null);
  const [steps, setSteps] = useState<AgentStep[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<ApiError | null>(null);
  const [pollError, setPollError] = useState<string | null>(null);
  const [pinned, setPinned] = useState(true);
  const [expanded, setExpanded] = useState(false);
  const [showActivity, setShowActivity] = useState(false);
  const [now, setNow] = useState(0);
  const composer = useRef<HTMLTextAreaElement>(null);
  const transcript = useRef<HTMLDivElement>(null);
  const booted = useRef(false);

  useEffect(() => {
    const element = composer.current;
    if (!element) return;
    element.style.height = "auto";
    element.style.height = `${Math.min(200, Math.max(78, element.scrollHeight))}px`;
  }, [message]);

  const active = useMemo(() => {
    const list = providers.data ?? [];
    return (
      list.find((provider) => provider.id === settings.data?.activeProviderId) ??
      list[0] ??
      null
    );
  }, [providers.data, settings.data]);

  const ready = Boolean(active) && (Boolean(active?.isLocal) || Boolean(settings.data?.externalConsent));
  const recentRuns = useMemo(
    () => (runs.data ?? []).filter((item) => item.kind === "agent"),
    [runs.data],
  );
  const activeSession = useMemo(
    () => (sessions.data ?? []).find((item) => item.id === sessionId) ?? null,
    [sessionId, sessions.data],
  );
  const running = run?.status === "running";
  const stale = run ? runIsStale(run) : false;
  const working = running && !stale;
  const waiting = run?.status === "waiting";
  const live = working || waiting;

  const result =
    run?.status === "done" ? (run.output?.content ?? "").trim() : "";
  const resultModel = run?.output?.model ?? run?.model ?? null;
  const toolCallCount = steps.reduce(
    (n, s) => n + (s.kind === "tool" ? 1 : (s.toolCalls?.length ?? 0)),
    0,
  );
  // Sources: server-collected cited URLs, with client-side fallback for old runs.
  const citedUrls = useMemo(() => {
    const serverSources = run?.output?.sources ?? [];
    if (serverSources.length > 0) return serverSources.slice(0, 12);
    const found = new Set<string>();
    for (const step of steps) {
      const text = step.kind === "tool" ? asText(step.result) : step.text ?? "";
      for (const match of text.matchAll(/https?:\/\/[^\s),.;"]+/g)) found.add(match[0]);
    }
    return [...found].slice(0, 12);
  }, [steps, run?.output?.sources]);

  const activity = useMemo(() => {
    const rows: Activity[] = [];
    steps.forEach((step, index) => {
      const row = activityForStep(step, index);
      if (row) rows.push(row);
    });
    const last = steps[steps.length - 1];
    const answerAlreadyStreamed =
      last?.kind === "assistant" &&
      (last.toolCalls?.length ?? 0) === 0 &&
      Boolean(last.text?.trim());
    if (working && !answerAlreadyStreamed) {
      rows.push({
        key: "thinking",
        verb: "Thinking",
        detail: "planning the next step",
        state: "working",
      });
    }
    return rows;
  }, [steps, working]);

  const currentVerb = useMemo(() => {
    const last = activity[activity.length - 1];
    if (waiting) return "Waiting for approval";
    if (last?.state === "working") return last.verb;
    if (working) return "Working";
    return "";
  }, [activity, waiting, working]);

  const loadSteps = useCallback(async (id: string) => {
    const next = await api.runSteps(id);
    setSteps(next);
  }, []);

  const openRun = useCallback(async (item: AgentRun) => {
    setBusy(true);
    setError(null);
    setPollError(null);
    try {
      const [nextRun, nextSteps] = await Promise.all([api.run(item.id), api.runSteps(item.id)]);
      setRun(nextRun);
      setSteps(nextSteps);
      setSessionId(nextRun.sessionId ?? item.sessionId ?? null);
      setPinned(true);
      setExpanded(false);
    } catch (cause) {
      setError(cause instanceof ApiError ? cause : new ApiError(0, String(cause)));
    } finally {
      setBusy(false);
    }
  }, []);

  const openSession = useCallback(async (session: AgentSession) => {
    setBusy(true);
    setError(null);
    setPollError(null);
    try {
      const detail = await api.session(session.id);
      const latest = detail.runs[detail.runs.length - 1];
      setSessionId(session.id);
      if (!latest) {
        setRun(null);
        setSteps([]);
        setPinned(true);
        setExpanded(false);
        return;
      }
      const nextSteps = await api.runSteps(latest.id);
      setRun(latest);
      setSteps(nextSteps);
      setPinned(true);
      setExpanded(false);
    } catch (cause) {
      setError(cause instanceof ApiError ? cause : new ApiError(0, String(cause)));
    } finally {
      setBusy(false);
    }
  }, []);

  useEffect(() => {
    if (booted.current || run) return;
    const requested = new URLSearchParams(window.location.search).get("run");
    if (requested) {
      booted.current = true;
      void openRun({ id: requested, status: "running" });
      return;
    }
    if (!recentRuns.length) return;
    booted.current = true;
    const latest = recentRuns[0];
    if (latest.status === "running" || latest.status === "waiting") return;
    void openRun(latest);
  }, [openRun, recentRuns, run]);

  const runId = run?.id;
  const reloadRuns = runs.reload;
  const reloadUsage = usage.reload;
  const reloadSessions = sessions.reload;

  useEffect(() => {
    if (!runId || !live) return;
    let stopped = false;
    let failures = 0;
    const tick = async () => {
      try {
        const [nextRun, nextSteps] = await Promise.all([
          api.run(runId),
          api.runSteps(runId),
        ]);
        if (stopped) return;
        failures = 0;
        setPollError(null);
        setRun(nextRun);
        setSteps(nextSteps);
        if (nextRun.status !== "running" && nextRun.status !== "waiting") {
          reloadRuns();
          reloadUsage();
          reloadSessions();
        }
      } catch (cause) {
        if (stopped) return;
        failures += 1;
        if (failures === 1) {
          setPollError(cause instanceof ApiError ? cause.message : String(cause));
        }
      }
    };
    void tick();
    const timer = window.setInterval(tick, working ? 700 : 2000);
    return () => {
      stopped = true;
      window.clearInterval(timer);
    };
  }, [live, reloadRuns, reloadSessions, reloadUsage, runId, working]);

  useEffect(() => {
    if (!working) return;
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [working]);

  useEffect(() => {
    const element = transcript.current;
    if (!element || !pinned) return;
    element.scrollTop = element.scrollHeight;
  }, [pinned, run?.status, steps, expanded, activity.length]);

  const elapsed = working && run?.createdAt
    ? Math.max(0, Math.floor((now - Date.parse(run.createdAt)) / 1000))
    : 0;

  const statusLabel = run ? (stale ? "interrupted" : statusWord(run.status)) : "";

  async function send() {
    const text = message.trim();
    if (!text || busy || working) return;
    setBusy(true);
    setError(null);
    setPollError(null);
    try {
      const continuing = Boolean(run) && !live && !stale;
      const created = continuing && run
        ? await api.followUp(run.id, text, excluded, false, true)
        : await api.runCopilot(text, excluded, false, true, sessionId);
      setRun(created);
      setSessionId(created.sessionId ?? sessionId);
      setMessage("");
      setPinned(true);
      setExpanded(false);
      await loadSteps(created.id);
      runs.reload();
      sessions.reload();
    } catch (cause) {
      setError(cause instanceof ApiError ? cause : new ApiError(0, String(cause)));
    } finally {
      setBusy(false);
    }
  }

  async function decide(choice: "approve" | "cancel") {
    if (!run) return;
    setBusy(true);
    setError(null);
    try {
      const decisions = steps
        .map((step, index) =>
          step.kind === "tool" && step.status === "proposed"
            ? { index, allow: true }
            : null,
        )
        .filter((decision): decision is { index: number; allow: boolean } =>
          Boolean(decision),
        );
      const next =
        choice === "approve"
          ? await api.approve(run.id, decisions, true)
          : await api.cancel(run.id);
      setRun(next);
      await loadSteps(next.id);
      usage.reload();
      if (choice === "cancel") runs.reload();
    } catch (cause) {
      setError(cause instanceof ApiError ? cause : new ApiError(0, String(cause)));
    } finally {
      setBusy(false);
    }
  }

  function startNew() {
    if (live) return;
    setRun(null);
    setSessionId(null);
    setSteps([]);
    setError(null);
    setPollError(null);
    setPinned(true);
    setExpanded(false);
    setMessage("");
    composer.current?.focus();
  }

  function toggleExpanded() {
    setExpanded((value) => !value);
    setPinned(true);
  }

  function toggleActivity() {
    setShowActivity((value) => !value);
  }

  function jumpToLatest() {
    const element = transcript.current;
    if (!element) return;
    element.scrollTop = element.scrollHeight;
    setPinned(true);
  }

  async function removeSession(session: AgentSession) {
    if (live && session.id === sessionId) return;
    if (!window.confirm(`Delete “${session.title}” and its runs? This cannot be undone.`)) {
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await api.deleteSession(session.id);
      if (session.id === sessionId) {
        startNew();
      }
      sessions.reload();
      runs.reload();
    } catch (cause) {
      setError(cause instanceof ApiError ? cause : new ApiError(0, String(cause)));
    } finally {
      setBusy(false);
    }
  }

  function downloadLog() {
    if (!run) return;
    const blob = new Blob([JSON.stringify({ run, steps }, null, 2)], {
      type: "application/json",
    });
    const url = URL.createObjectURL(blob);
    const anchor = document.createElement("a");
    anchor.href = url;
    anchor.download = `copilot-${run.id}.json`;
    anchor.click();
    URL.revokeObjectURL(url);
  }

  const errorTitle =
    error?.status === 409
      ? "No model is configured"
      : error?.status === 429
        ? "Daily call cap reached"
        : error?.status === 0
          ? "The backend did not answer"
          : "The copilot refused the request";

  function ProviderBadge() {
    return (
      <div className="flex flex-col items-start gap-3 border-l border-line pl-6">
        <Badge tone={ready ? "solid" : "line"}>
          {ready ? "authorised" : "not configured"}
        </Badge>
        <div>
          <p className="mono-num text-[13px] text-ink">
            {active ? active.model : "—"}
          </p>
          <p className="mt-1 font-mono text-[10px] uppercase tracking-[0.14em] text-ink-3">
            {active ? active.label : "no provider"}
          </p>
        </div>
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Make · copilot"
        title={
          <>
            It reads first.
            <br />
            It asks before changing.
          </>
        }
        lede="An agent with twenty-three audited tools. Reads run immediately; changes pause as proposals and run once, after you approve them. One exception: a short memory note can save itself, and you can delete it in Settings."
        aside={<ProviderBadge />}
      />

      <div className="grid gap-4 lg:grid-cols-12">
        <div className="flex min-w-0 flex-col gap-4 lg:col-span-8">
          <Reveal>
            <Panel>
              <PanelHead
                label="Ask for something"
                action={
                  <span className="max-w-[24ch] truncate font-mono text-[10px] uppercase tracking-[0.12em] text-ink-3">
                    {activeSession ? activeSession.title : "new session"}
                  </span>
                }
              />
              <div className="p-4">
                <label htmlFor="copilot-message" className="gutter">
                  Message
                </label>
                <textarea
                  ref={composer}
                  id="copilot-message"
                  value={message}
                  onChange={(event) => setMessage(event.target.value)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) {
                      event.preventDefault();
                      void send();
                    }
                  }}
                  rows={3}
                  placeholder="What should I focus on this week?"
                  className="mt-2 max-h-[200px] w-full resize-none overflow-y-auto border border-line bg-canvas px-3 py-2.5 text-[13.5px] leading-relaxed text-ink placeholder:text-ink-3 focus:border-accent focus:outline-none"
                />
                <div className="mt-3 flex flex-wrap items-center justify-between gap-3">
                  <p className="max-w-[46ch] text-[11px] leading-relaxed text-ink-3">
                    {ready
                      ? "Sends only the context groups that are switched on. The exact tools available are filtered server-side."
                      : "There is no provider configured on this installation, so a run will be refused with 409 — it will not pretend to answer."}
                  </p>
                  <div className="flex items-center gap-2">
                    {run && run.status === "waiting" ? (
                      <>
                        <Button variant="quiet" onClick={() => void decide("cancel")} disabled={busy}>
                          Cancel
                        </Button>
                        <Button variant="primary" onClick={() => void decide("approve")} disabled={busy}>
                          Approve
                          <ArrowRight size={12} weight="bold" aria-hidden />
                        </Button>
                      </>
                    ) : (
                      <>
                        <span
                          aria-hidden
                          className="hidden items-center gap-1 font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3 sm:flex"
                        >
                          <kbd className="border border-line px-1 py-0.5">⌘</kbd>
                          <kbd className="border border-line px-1 py-0.5">↵</kbd>
                        </span>
                        <Button
                          variant="primary"
                          onClick={() => void send()}
                          disabled={busy || working || message.trim().length === 0}
                        >
                          {busy ? "Starting…" : working ? "Working…" : "Send"}
                          <PaperPlaneRight size={12} weight="bold" aria-hidden />
                        </Button>
                      </>
                    )}
                  </div>
                </div>
              </div>
            </Panel>
          </Reveal>

          {error ? (
            <Panel>
              <ErrorNote
                title={errorTitle}
                detail={`${error.status ? `HTTP ${error.status} · ` : ""}${error.message}`}
                action={
                  error.status === 409 ? (
                    <ButtonLink href="/settings">
                      Open settings
                      <ArrowRight size={11} weight="bold" aria-hidden />
                    </ButtonLink>
                  ) : null
                }
              />
            </Panel>
          ) : null}

          {run?.status === "error" && run.error ? (
            <Panel>
              <ErrorNote
                title="The run failed"
                detail={run.error}
                action={
                  <Button variant="quiet" onClick={downloadLog}>
                    <DownloadSimple size={11} weight="bold" aria-hidden />
                    Download log
                  </Button>
                }
              />
            </Panel>
          ) : null}

          {result ? (
            <Reveal>
              <ResultBlock content={result} model={resultModel} />
            </Reveal>
          ) : null}

          {citedUrls.length > 0 ? (
            <Panel data-sources="on">
              <PanelHead label={`Sources · ${citedUrls.length}`} />
              <ul className="divide-y divide-line">
                {citedUrls.map((url) => (
                  <li key={url}>
                    <a
                      href={url}
                      target="_blank"
                      rel="noreferrer"
                      className="flex items-center justify-between gap-3 px-4 py-2.5 text-[12px] text-ink-2 hover:bg-raise/60 hover:text-ink"
                    >
                      <span className="truncate">{url}</span>
                      <ArrowRight size={11} weight="bold" aria-hidden className="shrink-0" />
                    </a>
                  </li>
                ))}
              </ul>
            </Panel>
          ) : null}

          <Panel>
            <PanelHead
              label="Activity"
              action={
                <div className="flex flex-wrap items-center justify-end gap-2">
                  {run ? (
                    <span
                      aria-live="polite"
                      className="font-mono text-[10px] uppercase tracking-[0.12em] text-ink-3"
                    >
                      {working
                        ? `${elapsed}s`
                        : waiting
                          ? `paused`
                          : `${statusLabel}`}
                    </span>
                  ) : null}
                  <Button
                    variant="quiet"
                    onClick={downloadLog}
                    disabled={steps.length === 0}
                  >
                    <DownloadSimple size={11} weight="bold" aria-hidden />
                    Log
                  </Button>
                  <Button
                    variant="quiet"
                    onClick={toggleExpanded}
                    disabled={steps.length === 0}
                    aria-expanded={expanded}
                  >
                    {expanded ? "Collapse" : "Expand"}
                    {expanded ? (
                      <CaretUp size={11} weight="bold" aria-hidden />
                    ) : (
                      <CaretDown size={11} weight="bold" aria-hidden />
                    )}
                  </Button>
                  <Button
                    variant="quiet"
                    onClick={toggleActivity}
                    aria-expanded={showActivity}
                  >
                    {showActivity ? "Hide details" : "Show details"}
                  </Button>
                  <Button
                    variant="quiet"
                    onClick={startNew}
                    disabled={!run || live || busy}
                  >
                    New task
                  </Button>
                </div>
              }
            />
            {live ? (
              <div
                className={cn(
                  "flex items-center gap-2 border-b border-line px-4 py-2.5",
                  waiting ? "bg-canvas" : "bg-raise/50",
                )}
              >
                <span className="relative flex h-2 w-2" aria-hidden data-animation="on">
                  {working ? (
                    <span className="absolute inline-flex h-full w-full bg-accent opacity-60 motion-safe:animate-ping" />
                  ) : null}
                  <span
                    className={cn(
                      "relative inline-flex h-2 w-2",
                      waiting ? "bg-ink" : "bg-accent",
                    )}
                  />
                </span>
                <span className="font-mono text-[10px] uppercase tracking-[0.14em] text-ink-2" data-animation="on">
                  {waiting ? "Waiting for approval" : currentVerb || "Working"}
                </span>
                <span className="ml-auto font-mono text-[10px] text-ink-3">
                  {working ? `${elapsed}s` : "waiting"}
                </span>
              </div>
            ) : null}
            {stale ? (
              <div className="border-b border-line px-4 py-2.5 text-[11px] leading-relaxed text-ink-2">
                This run stopped without finishing, usually because the server restarted.
                Start a new task; the run details stay here for reference.
              </div>
            ) : null}
            {pollError ? (
              <div className="border-b border-line px-4 py-2 text-[11px] text-ink-2">
                Live updates paused: {pollError}
              </div>
            ) : null}
            <div className="relative">
              {steps.length === 0 && !working ? (
                transcriptEmptyState()
              ) : expanded ? (
                <div
                  ref={transcript}
                  data-transcript="true"
                  onScroll={(event) => {
                    const element = event.currentTarget;
                    setPinned(
                      element.scrollHeight - element.scrollTop - element.clientHeight < 48,
                    );
                  }}
                  className="max-h-[min(58vh,680px)] min-h-[280px] overflow-y-auto overscroll-contain"
                >
                  {steps.length === 0 ? (
                    <div className="flex items-center gap-2 px-4 py-5 font-mono text-[10px] uppercase tracking-[0.14em] text-ink-3">
                      <span className="h-1.5 w-1.5 bg-accent motion-safe:animate-pulse" aria-hidden data-animation="on" />
                      Starting the task
                    </div>
                  ) : (
                    <Stagger step={0.04}>
                      {steps.map((step, index) => (
                        <StaggerItem key={index} y={6}>
                          <StepRow step={step} />
                        </StaggerItem>
                      ))}
                    </Stagger>
                  )}
                  {working ? (
                    <div className="flex items-center gap-2 px-4 py-4 font-mono text-[10px] uppercase tracking-[0.14em] text-ink-3" data-animation="on">
                      <span className="h-1.5 w-1.5 bg-accent motion-safe:animate-pulse" aria-hidden />
                      {currentVerb || "Working"}…
                    </div>
                  ) : null}
                </div>
              ) : showActivity ? (
                <div
                  ref={transcript}
                  data-activity-feed="true"
                  aria-live="polite"
                  onScroll={(event) => {
                    const element = event.currentTarget;
                    setPinned(
                      element.scrollHeight - element.scrollTop - element.clientHeight < 48,
                    );
                  }}
                  className="max-h-[min(58vh,680px)] min-h-[160px] overflow-y-auto overscroll-contain"
                >
                  {activity.length === 0 ? (
                    <div className="flex items-center gap-2 px-4 py-5 font-mono text-[10px] uppercase tracking-[0.14em] text-ink-3">
                      <span className="h-1.5 w-1.5 bg-accent motion-safe:animate-pulse" aria-hidden data-animation="on" />
                      Starting the task
                    </div>
                  ) : (
                    activity.map((item) => <ActivityRow key={item.key} item={item} />)
                  )}
                </div>
              ) : (
                <div className="px-4 py-6">
                  <div className="flex items-center gap-3" data-animation="on" aria-live="polite">
                    <span className="relative flex h-2.5 w-2.5 shrink-0" aria-hidden>
                      {working ? (
                        <span className="absolute inline-flex h-full w-full bg-accent opacity-60 motion-safe:animate-ping" />
                      ) : null}
                      <span className={cn("relative inline-flex h-2.5 w-2.5", working ? "bg-accent" : result ? "bg-accent" : "bg-ink-3")} />
                    </span>
                    <div className="min-w-0">
                      <p className="font-mono text-[11px] uppercase tracking-[0.16em] text-ink">
                        {working ? currentVerb || "Working" : result ? "Done — see output above" : showActivity ? "Run details shown" : "Output above; details hidden"}
                      </p>
                      <p className="mt-1 max-w-[52ch] text-[12px] leading-relaxed text-ink-3">
                        {working
                          ? "Processing… the answer will appear above when it’s ready. Press “Show details” only if you want the step-by-step log."
                          : result
                            ? "This is the content. Tool calls, provider and model stayed at the top — no repeats here."
                            : "Send a task. While it runs you’ll see only Searching / Thinking — no tool-call list."}
                      </p>
                    </div>
                    {working ? (
                      <span className="ml-auto shrink-0 font-mono text-[10px] text-ink-3">{elapsed}s</span>
                    ) : null}
                  </div>
                  {!result && !working ? (
                    <p className="mt-5 border-t border-line pt-4 text-[12px] leading-relaxed text-ink-3">
                      Output appears above the Activity panel. Below here you only get a verb + animation — 
                      the full log is behind <button type="button" onClick={toggleActivity} className="underline decoration-line-strong underline-offset-2 hover:text-ink">Show details</button> or <button type="button" onClick={toggleExpanded} className="underline decoration-line-strong underline-offset-2 hover:text-ink">Expand</button>.
                    </p>
                  ) : null}
                </div>
              )}
              {!pinned && steps.length > 0 ? (
                <button
                  type="button"
                  onClick={jumpToLatest}
                  className="absolute right-3 bottom-3 inline-flex items-center gap-1.5 border border-line bg-canvas px-2.5 py-1.5 font-mono text-[10px] uppercase tracking-[0.12em] text-ink-2 shadow-sm hover:border-line-strong"
                >
                  Latest
                  <ArrowDown size={11} weight="bold" aria-hidden />
                </button>
              ) : null}
            </div>
          </Panel>
        </div>

        <div className="flex min-w-0 flex-col gap-4 lg:col-span-4">
          <Reveal delay={0.05}>
            <Panel>
              <PanelHead label="Access for the next task" />
              <div className="flex flex-col p-2">
                {ACCESS_GROUPS.map((group) => {
                  const on = !excluded.includes(group.id);
                  return (
                    <button
                      key={group.id}
                      type="button"
                      role="switch"
                      aria-checked={on}
                      onClick={() =>
                        setExcluded((prev) =>
                          prev.includes(group.id)
                            ? prev.filter((id) => id !== group.id)
                            : [...prev, group.id],
                        )
                      }
                      className="flex items-center justify-between gap-3 px-2 py-2 text-left transition-colors hover:bg-raise/60"
                    >
                      <span
                        className={cn(
                          "text-[12.5px]",
                          on ? "text-ink-2" : "text-ink-3 line-through",
                        )}
                      >
                        {group.label}
                      </span>
                      <span
                        className={cn(
                          "font-mono text-[9.5px] uppercase tracking-[0.14em]",
                          on ? "text-ink" : "text-ink-3",
                        )}
                      >
                        {on ? "on" : "off"}
                      </span>
                    </button>
                  );
                })}
                <p className="mt-2 px-2 text-[11px] leading-relaxed text-ink-3">
                  Removing a group removes its tools from the model&apos;s list, and
                  the executor refuses them again if the model asks anyway.
                </p>
                <p className="mt-2 border-t border-line px-2 pt-2 text-[11px] leading-relaxed text-ink-3">
                  Web research sends only the role or skill query to Remotive and
                  Arbeitnow, two public job boards. It cannot fetch an arbitrary
                  page, and it is limited to two calls per task. It is off until
                  external consent is granted.
                </p>
              </div>
            </Panel>
          </Reveal>

          <Reveal delay={0.1}>
            <Panel>
              <PanelHead label="Boundary" />
              <div className="flex flex-col divide-y divide-line">
                {[
                  ["23", "audited tools. No shell, no files. One reviewed network tool: public job boards."],
                  ["0", "writes run without a tick. Only a new goal may be pre-approved."],
                  ["6 KB", "cap on any single tool result."],
                ].map(([value, line]) => (
                  <div key={line} className="flex gap-4 px-4 py-3">
                    <span className="mono-num w-10 shrink-0 text-[12px] text-ink">{value}</span>
                    <span className="text-[12px] leading-relaxed text-ink-2">{line}</span>
                  </div>
                ))}
              </div>
              <div className="flex items-center gap-2 border-t border-line px-4 py-3">
                <ShieldCheck size={13} className="text-ink-3" aria-hidden />
                <span className="font-mono text-[10px] uppercase tracking-[0.12em] text-ink-3">
                  same operations as the app
                </span>
              </div>
            </Panel>
          </Reveal>

          <Reveal delay={0.15}>
            <Panel>
              <PanelHead label="Usage" />
              <div className="p-4">
                {usage.loading ? (
                  <Skeleton className="h-10 w-full" />
                ) : usage.error ? (
                  <p className="text-[12px] text-ink-3">Usage unavailable.</p>
                ) : usage.data ? (
                  <>
                    <div className="flex items-baseline justify-between">
                      <span className="mono-num text-[26px] leading-none text-ink">
                        {usage.data.calls}
                      </span>
                      <span className="mono-num text-[11px] text-ink-3">
                        of {usage.data.cap} today
                      </span>
                    </div>
                    <div className="mt-3 h-1 w-full bg-line">
                      <div
                        className="h-full bg-accent transition-[width] duration-700"
                        style={{
                          width: `${Math.min(100, Math.round((usage.data.calls / Math.max(1, usage.data.cap)) * 100))}%`,
                        }}
                      />
                    </div>
                    <p className="mt-3 font-mono text-[10px] uppercase tracking-[0.12em] text-ink-3">
                      {usage.data.day}
                    </p>
                  </>
                ) : null}
              </div>
            </Panel>
          </Reveal>

          <Reveal delay={0.2}>
            <Panel>
              <PanelHead
                label="Saved sessions"
                action={
                  <div className="flex items-center gap-2">
                    <span className="font-mono text-[10px] uppercase tracking-[0.12em] text-ink-3">
                      {sessions.data?.length ?? 0}
                    </span>
                    <Button variant="quiet" onClick={startNew} disabled={live || busy}>
                      New session
                    </Button>
                  </div>
                }
              />
              {sessions.loading ? (
                <div className="p-4">
                  <Skeleton className="h-8 w-full" />
                </div>
              ) : sessions.error ? (
                <ErrorNote
                  title="Sessions did not load"
                  detail={`${sessions.error.status ? `HTTP ${sessions.error.status} · ` : ""}${sessions.error.message}`}
                  action={<Button onClick={sessions.reload}>Try again</Button>}
                />
              ) : (sessions.data ?? []).length === 0 ? (
                <p className="px-4 py-5 text-[12px] leading-relaxed text-ink-3">
                  No saved sessions yet. Send a task and it appears here.
                </p>
              ) : (
                <div className="max-h-80 divide-y divide-line overflow-y-auto">
                  {(sessions.data ?? []).map((session) => {
                    const selected = session.id === sessionId;
                    const sessionLive =
                      session.lastStatus === "running" || session.lastStatus === "waiting";
                    return (
                      <div
                        key={session.id}
                        className={cn(
                          "flex items-stretch transition-colors hover:bg-raise/60",
                          selected && "bg-raise/70",
                        )}
                      >
                        <button
                          type="button"
                          onClick={() => void openSession(session)}
                          disabled={busy}
                          aria-current={selected ? "true" : undefined}
                          className="flex min-w-0 flex-1 items-center gap-3 px-4 py-2.5 text-left disabled:cursor-wait"
                        >
                          <span
                            className={cn(
                              "h-1.5 w-1.5 shrink-0",
                              session.lastStatus === "done"
                                ? "bg-accent"
                                : session.lastStatus === "error"
                                  ? "bg-ink"
                                  : "bg-ink-3",
                            )}
                            aria-hidden
                          />
                          <span className="min-w-0 flex-1">
                            <span className="block truncate text-[12px] text-ink-2">
                              {session.title}
                            </span>
                            <span className="mt-0.5 block font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
                              {session.runCount} run{session.runCount === 1 ? "" : "s"}
                              {session.lastStatus ? ` · ${statusWord(session.lastStatus)}` : ""}
                              {session.updatedAt ? ` · ${stampClock(session.updatedAt)}` : ""}
                            </span>
                          </span>
                          {selected ? (
                            <span className="font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3">
                              open
                            </span>
                          ) : null}
                        </button>
                        {selected && !sessionLive ? (
                          <button
                            type="button"
                            onClick={() => void removeSession(session)}
                            disabled={busy}
                            aria-label={`Delete session ${session.title}`}
                            title="Delete session"
                            className="grid w-9 shrink-0 place-items-center border-l border-line text-ink-3 transition-colors hover:bg-canvas hover:text-ink disabled:cursor-wait"
                          >
                            <Trash size={12} weight="bold" aria-hidden />
                          </button>
                        ) : null}
                      </div>
                    );
                  })}
                </div>
              )}
            </Panel>
          </Reveal>
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <Gutter>
          A proposal names the change in a sentence. Ids are replaced with “saved item”.
        </Gutter>
      </div>
    </div>
  );
}
