"use client";

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowDown,
  ArrowRight,
  ArrowUp,
  ChatCenteredDots,
  CaretDown,
  CaretUp,
  CheckCircle,
  DownloadSimple,
  FilePlus,
  Gear,
  List,
  Plus,
  ShieldCheck,
  Sparkle,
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
import { AnimatePresence, motion } from "motion/react";
import { EligibilityPanel } from "@/components/copilot/eligibility-panel";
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
  { id: "installation", label: "Installation health and logs" },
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

function asText(value: unknown): string {
  if (value === null || value === undefined) return "";
  if (typeof value === "string") return value;
  try {
    return JSON.stringify(value, null, 2);
  } catch {
    return String(value);
  }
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
      <p key={`p-${nodes.length}`} className="text-[13.5px] leading-[1.75] text-white/80">
        <Inline text={paragraph.join(" ")} />
      </p>,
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
          className="text-[14.5px] font-semibold leading-snug text-white"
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
        <p key={`n-${nodes.length}`} className="text-[13.5px] leading-[1.75] text-white/80">
          {numbered[1]}. <Inline text={numbered[2]} />
        </p>,
      );
      continue;
    }
    const bullet = /^[-*•·]\s+(.*)$/.exec(line);
    if (bullet) {
      flush();
      nodes.push(
        <p key={`b-${nodes.length}`} className="text-[13.5px] leading-[1.75] text-white/80">
          <Inline text={bullet[1]} />
        </p>,
      );
      continue;
    }
    paragraph.push(line);
  }
  flush();
  return <div className="flex flex-col gap-2">{nodes}</div>;
}

function ToolChip({ step }: { step: AgentStep }) {
  const failed = step.status === "error";
  const pending = step.status === "proposed";
  const args = asText(step.arguments);
  const result = asText(step.result);
  const preview = (result || args || "").slice(0, 200);
  return (
    <div className="rounded-2xl border border-white/10 bg-white/[0.03] px-3.5 py-3">
      <div className="flex items-center gap-2">
        {pending ? (
          <span className="h-1.5 w-1.5 rounded-full bg-amber-400 motion-safe:animate-pulse" aria-hidden />
        ) : failed ? (
          <XCircle size={13} weight="bold" className="text-red-400" aria-hidden />
        ) : (
          <CheckCircle size={13} weight="bold" className="text-accent" aria-hidden />
        )}
        <span className="mono-num text-[12px] text-white/80">{step.name}</span>
        <span className={cn(
          "ml-auto rounded-full px-2 py-0.5 font-mono text-[9px] uppercase tracking-[0.12em]",
          pending ? "bg-amber-400/10 text-amber-300" : failed ? "bg-red-400/10 text-red-300" : "bg-white/5 text-white/40",
        )}>
          {pending ? "waiting" : step.status ?? "ran"}
        </span>
      </div>
      {preview ? (
        <p className="mt-1.5 line-clamp-2 text-[11.5px] leading-relaxed text-white/45">{preview}</p>
      ) : pending ? (
        <p className="mt-1.5 text-[11.5px] text-white/45">Waiting for your approval.</p>
      ) : null}
    </div>
  );
}

function UserBubble({ text }: { text: string }) {
  return (
    <div className="flex justify-end">
      <div className="max-w-[82%] rounded-3xl rounded-br-lg bg-accent px-4 py-3 text-accent-ink shadow-lg sm:max-w-[70%]">
        <p className="whitespace-pre-wrap break-words text-[14px] leading-[1.6]">{text}</p>
      </div>
    </div>
  );
}

function AssistantBubble({ text }: { text: string; model?: string | null }) {
  return (
    <div className="min-w-0">
      <ResultBody text={text} />
    </div>
  );
}

type Msg = { id: string; kind: "user" | "assistant"; text: string; model?: string | null };
type Attachment = { id: string; name: string; size: number; state: "pending" | "done" | "error" };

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
  const [now, setNow] = useState(0);
  const [attachments, setAttachments] = useState<Attachment[]>([]);
  const [dragOver, setDragOver] = useState(false);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [showEligibility, setShowEligibility] = useState(false);
  // Desktop default: history column visible (set after mount to avoid hydration mismatch).
  useEffect(() => {
    if (window.innerWidth >= 1024) setHistoryOpen(true);
  }, []);
  const [accessOpen, setAccessOpen] = useState(true);
  const composer = useRef<HTMLTextAreaElement>(null);
  const transcript = useRef<HTMLDivElement>(null);
  const fileInput = useRef<HTMLInputElement>(null);
  const booted = useRef(false);

  useEffect(() => {
    const element = composer.current;
    if (!element) return;
    element.style.height = "auto";
    element.style.height = `${Math.min(200, Math.max(48, element.scrollHeight))}px`;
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
  const interacted = Boolean(activeSession || run || sessionId || message.trim());

  useEffect(() => {
    if (interacted) setAccessOpen(false);
  }, [interacted]);

  const running = run?.status === "running";
  const stale = run ? runIsStale(run) : false;
  const working = running && !stale;
  const waiting = run?.status === "waiting";
  const live = working || waiting;

  const result =
    run?.status === "done" ? (run.output?.content ?? "").trim() : "";
  const resultModel = run?.output?.model ?? run?.model ?? null;

  const messages: Msg[] = useMemo(() => {
    const out: Msg[] = [];
    let i = 0;
    for (const step of steps) {
      if (step.kind === "assistant" && (step.toolCalls?.length ?? 0) > 0 && !step.text?.trim()) continue;
      if (step.kind === "assistant" && !step.text?.trim()) continue;
      out.push({
        id: `m-${i++}`,
        kind: step.kind === "user" ? "user" : "assistant",
        text: step.text ?? "",
        model: step.model ?? resultModel ?? undefined,
      });
    }
    if (result && run?.status === "done") {
      const last = out[out.length - 1];
      if (!last || last.text.trim() !== result.trim()) {
        out.push({ id: `m-result-${i}`, kind: "assistant", text: result, model: resultModel ?? undefined });
      }
    }
    return out;
  }, [steps, result, resultModel, run?.status]);

  const toolSteps = useMemo(() => steps.filter(s => s.kind === "tool"), [steps]);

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
  }, [pinned, run?.status, steps, messages.length, expanded]);

  const elapsed = working && run?.createdAt
    ? Math.max(0, Math.floor((now - Date.parse(run.createdAt)) / 1000))
    : 0;

  async function send() {
    const text = message.trim();
    if ((!text && attachments.length === 0) || busy || working) return;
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
        setAttachments([]);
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
    setAttachments([]);
    composer.current?.focus();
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

  async function addFiles(files: FileList | File[]) {
    const list = Array.from(files);
    for (const file of list) {
      const id = `${Date.now()}-${file.name}`;
      setAttachments(a => [...a, { id, name: file.name, size: file.size, state: "pending" }]);
      try {
        await api.uploadWorkspaceDoc({ file, title: file.name });
        setAttachments(a => a.map(x => x.id === id ? { ...x, state: "done" as const } : x));
      } catch {
        setAttachments(a => a.map(x => x.id === id ? { ...x, state: "error" as const } : x));
      }
    }
  }

  const errorTitle =
    error?.status === 409
      ? "No model is configured"
      : error?.status === 429
        ? "Daily call cap reached"
        : error?.status === 0
          ? "The backend did not answer"
          : "The copilot refused the request";

  const statusLabel = run ? statusWord(run.status) : "";

  return (
    <div className="flex h-[calc(100dvh-3.5rem)] min-h-[520px] flex-col lg:flex-row">
      {/* Left chat-history panel (ChatGPT-style) */}
      <AnimatePresence>
        {historyOpen ? (
          <>
            <motion.button
              type="button"
              aria-label="Close chat history"
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              onClick={() => setHistoryOpen(false)}
              className="fixed inset-0 z-30 bg-canvas/60 backdrop-blur-[2px] lg:hidden"
            />
            <motion.aside
              aria-label="Chat history"
              initial={{ x: -300 }}
              animate={{ x: 0 }}
              exit={{ x: -300 }}
              transition={{ duration: 0.28, ease: [0.16, 1, 0.3, 1] }}
              className="fixed left-0 top-0 z-40 flex h-[100dvh] w-[300px] max-w-[85vw] flex-col border-r border-line bg-surface shadow-[24px_0_60px_rgba(0,0,0,0.35)] lg:static lg:h-auto lg:w-[280px] lg:max-w-none lg:shrink-0 lg:shadow-none lg:z-auto"
            >
              <div className="flex h-12 items-center justify-between border-b border-line px-4">
                <span className="gutter">Chat history</span>
                <button type="button" onClick={() => setHistoryOpen(false)} aria-label="Close chat history" className="grid h-7 w-7 place-items-center rounded-md text-ink-3 hover:text-ink">
                  <XCircle size={14} />
                </button>
              </div>
              <div className="flex-1 overflow-y-auto p-3">
        <div>
          <div className="flex items-center justify-between">
            <span className="gutter">Sessions</span>
            <button type="button" onClick={startNew} disabled={live || busy} className="inline-flex items-center gap-1 text-[11px] text-ink-2 hover:text-ink disabled:opacity-40">
              <Plus size={11} weight="bold" /> New
            </button>
          </div>
          {sessions.loading ? (
            <div className="mt-3 h-16 w-full animate-pulse rounded-xl border border-line bg-white/[0.02]" />
          ) : sessions.error ? (
            <p className="mt-3 text-[11px] text-ink-3">Sessions unavailable. <button type="button" onClick={sessions.reload} className="underline">Retry</button></p>
          ) : (sessions.data ?? []).length === 0 ? (
            <p className="mt-3 text-[11.5px] leading-relaxed text-ink-3">No saved sessions yet. Send a message and it appears here.</p>
          ) : (
            <div className="mt-2 flex flex-col gap-1">
              {(sessions.data ?? []).map(session => {
                const selected = session.id === sessionId;
                const sessionLive = session.lastStatus === "running" || session.lastStatus === "waiting";
                return (
                  <div key={session.id} className={cn(
                    "group flex items-center rounded-xl border px-3 py-2.5 transition-colors",
                    selected ? "border-accent/40 bg-white/[0.04]" : "border-transparent hover:bg-white/[0.03]",
                  )}>
                    <button type="button" onClick={() => void openSession(session)} disabled={busy} className="min-w-0 flex-1 text-left">
                      <span className="block truncate text-[12.5px] text-ink-2 group-hover:text-ink">{session.title}</span>
                      <span className="mt-0.5 block font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3">
                        {session.runCount} run{session.runCount === 1 ? "" : "s"}{session.lastStatus ? ` · ${statusWord(session.lastStatus)}` : ""}
                      </span>
                    </button>
                    {selected && !sessionLive && (
                      <button type="button" onClick={() => void removeSession(session)} disabled={busy} aria-label={`Delete ${session.title}`} className="ml-2 grid h-6 w-6 place-items-center rounded-md text-ink-3 opacity-0 transition-opacity hover:text-ink group-hover:opacity-100">
                        <Trash size={11} weight="bold" />
                      </button>
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </div>

              </div>
            </motion.aside>
          </>
        ) : null}
      </AnimatePresence>

      {/* Chat main */}
      <div className="flex min-w-0 flex-1 flex-col">
        {/* Chat header */}
        <div className="sticky top-0 z-10 flex h-12 items-center justify-between border-b border-line bg-canvas/90 px-4 backdrop-blur">
          <div className="flex min-w-0 items-center gap-2">
            <ChatCenteredDots size={14} className="shrink-0 text-accent" aria-hidden />
            <h1 className="truncate text-[13px] font-medium text-ink">
              {activeSession ? activeSession.title : "Copilot"}
            </h1>
            <span className={cn(
              "rounded-full px-2 py-0.5 font-mono text-[8.5px] uppercase tracking-[0.12em]",
              ready ? "bg-accent/10 text-accent" : "bg-white/5 text-white/40",
            )}>
              {ready ? "ready" : "no model"}
            </span>
            {run ? (
              <span className="hidden font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3 sm:inline" aria-live="polite">
                {working ? `working · ${elapsed}s` : waiting ? "paused" : statusLabel}
              </span>
            ) : null}
          </div>
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={() => setHistoryOpen((v) => !v)}
              aria-expanded={historyOpen}
              aria-label="Chat history"
              title="Chat history (left panel)"
              className="grid h-7 w-7 place-items-center rounded-md text-ink-3 hover:bg-white/5 hover:text-ink"
            >
              <List size={13} />
            </button>
            <button
              type="button"
              onClick={() => setAccessOpen((v) => !v)}
              aria-expanded={accessOpen}
              aria-label="Access and eligibility"
              title="Access and eligibility"
              className="grid h-7 w-7 place-items-center rounded-md text-ink-3 hover:bg-white/5 hover:text-ink"
            >
              <Gear size={13} />
            </button>
            <button type="button" onClick={downloadLog} disabled={steps.length === 0} aria-label="Download log" title="Download log" className="grid h-7 w-7 place-items-center rounded-md text-ink-3 hover:bg-white/5 hover:text-ink disabled:opacity-40">
              <DownloadSimple size={13} />
            </button>
            <button type="button" onClick={startNew} disabled={live || busy} className="inline-flex items-center gap-1.5 rounded-full border border-white/10 px-2.5 py-1.5 font-mono text-[9.5px] uppercase tracking-[0.12em] text-white/60 hover:border-white/25 hover:text-white disabled:opacity-40" title="New chat">
              <Plus size={11} weight="bold" /> New chat
            </button>
          </div>
        </div>

        {waiting && (
          <div className="flex items-center gap-3 border-b border-amber-400/20 bg-amber-400/5 px-4 py-2.5">
            <span data-animation="on" className="h-2 w-2 animate-pulse rounded-full bg-amber-400" aria-hidden />
            <span className="text-[12px] text-amber-200">Paused — a change needs your approval.</span>
            <div className="ml-auto flex gap-2">
              <button type="button" onClick={() => void decide("cancel")} disabled={busy} className="rounded-full border border-white/15 px-3 py-1.5 text-[11px] text-white/60 hover:text-white">Cancel</button>
              <button type="button" onClick={() => void decide("approve")} disabled={busy} className="inline-flex items-center gap-1.5 rounded-full bg-accent px-3 py-1.5 text-[11px] font-medium text-accent-ink">Approve <ArrowRight size={11} weight="bold" /></button>
            </div>
          </div>
        )}
        {stale && (
          <div className="border-b border-line bg-raise/50 px-4 py-2.5 text-[12px] text-ink-2">
            This run stopped without finishing, usually because the server restarted. Start a new chat; details stay for reference.
          </div>
        )}
        {pollError && (
          <div className="border-b border-line px-4 py-2 text-[11px] text-ink-2">Live updates paused: {pollError}</div>
        )}

        {/* Transcript */}
        <div
          ref={transcript}
          data-transcript="true"
          onScroll={(event) => {
            const el = event.currentTarget;
            setPinned(el.scrollHeight - el.scrollTop - el.clientHeight < 48);
          }}
          className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-4 py-6"
        >
          {messages.length === 0 && !live ? (
            <div className="flex h-full flex-col items-center justify-center px-6 py-16 text-center">
              <div className="grid h-10 w-10 place-items-center rounded-2xl border border-white/10 bg-white/5">
                <Sparkle size={18} className="text-accent" aria-hidden />
              </div>
              <h2 className="mt-4 text-[18px] font-semibold tracking-[-0.02em] text-ink">How can I help?</h2>
              <p className="mt-2 max-w-[42ch] text-[13px] leading-relaxed text-ink-2">
                Ask anything about your job search — goals, skills, opportunities, applications. The agent reads immediately; changes pause for your approval.
              </p>
              <div className="mt-5 flex flex-wrap justify-center gap-2">
                {["What should I focus on this week?", "Find me remote internships", "Check my application status", "Review my resume gaps"].map(q => (
                  <button
                    key={q}
                    type="button"
                    onClick={() => setMessage(q)}
                    className="rounded-full border border-line px-3 py-1.5 text-[11.5px] text-ink-2 transition-colors hover:border-accent hover:text-ink"
                  >
                    {q}
                  </button>
                ))}
              </div>
            </div>
          ) : (
            <div className="mx-auto flex max-w-[760px] flex-col gap-5">
              {messages.map(m => (
                <div key={m.id}>
                  {m.kind === "user" ? <UserBubble text={m.text} /> : <AssistantBubble text={m.text} model={m.model} />}
                </div>
              ))}

              {working && (
                <div data-animation="on">
                  <AssistantBubble text={`Processing… ${elapsed > 0 ? `${elapsed}s` : ""}`} />
                </div>
              )}

              {toolSteps.length > 0 && (
                <div data-diagram="on" className="flex flex-col gap-2">
                  <button
                    type="button"
                    onClick={() => setExpanded(e => !e)}
                    aria-expanded={expanded}
                    className="inline-flex items-center gap-1.5 self-start font-mono text-[9px] uppercase tracking-[0.14em] text-ink-3 hover:text-ink"
                  >
                    {expanded ? <CaretUp size={11} weight="bold" /> : <CaretDown size={11} weight="bold" />}
                    {toolSteps.length} tool call{toolSteps.length === 1 ? "" : "s"}
                  </button>
                  {expanded ? (
                    <div className="grid gap-2">
                      {toolSteps.map((s, i) => <ToolChip key={i} step={s} />)}
                    </div>
                  ) : null}
                </div>
              )}

              {run?.output?.sources && run.output.sources.length > 0 ? (
                <div data-sources="on" className="rounded-2xl border border-line bg-white/[0.02] px-4 py-3">
                  <p className="gutter mb-2">Sources</p>
                  <ul className="flex flex-col gap-1">
                    {run.output.sources.map((url) => (
                      <li key={url}>
                        <a href={url} target="_blank" rel="noreferrer" className="break-all text-[11.5px] text-accent underline decoration-white/35 underline-offset-2 hover:decoration-white">
                          {url}
                        </a>
                      </li>
                    ))}
                  </ul>
                </div>
              ) : null}

              {error && (
                <div className="rounded-2xl border border-red-400/20 bg-red-400/5 px-4 py-3">
                  <p className="text-[12px] font-medium text-red-300">{errorTitle}</p>
                  <p className="mt-1 text-[11.5px] text-red-200/60">{error.status ? `HTTP ${error.status} · ` : ""}{error.message}</p>
                  {error.status === 409 && (
                    <a href="/settings" className="mt-2 inline-flex items-center gap-1 text-[11.5px] text-white/70 underline underline-offset-2 hover:text-white">Open Account settings <ArrowRight size={10} weight="bold" /></a>
                  )}
                </div>
              )}
              {run?.status === "error" && run.error && (
                <div className="rounded-2xl border border-red-400/20 bg-red-400/5 px-4 py-3">
                  <p className="text-[12px] font-medium text-red-300">The run failed</p>
                  <p className="mt-1 text-[11.5px] text-red-200/60">{run.error}</p>
                </div>
              )}
            </div>
          )}
        </div>

        {!pinned && steps.length > 0 && (
          <div className="relative shrink-0 px-4 pb-1 text-center">
            <button type="button" onClick={() => { transcript.current?.scrollTo({ top: transcript.current.scrollHeight, behavior: "smooth" }); setPinned(true); }} className="inline-flex items-center gap-1.5 rounded-full border border-white/10 bg-canvas px-3 py-1.5 text-[10px] uppercase tracking-[0.12em] text-white/60 shadow-lg hover:text-white">
              Latest <ArrowDown size={11} weight="bold" />
            </button>
          </div>
        )}

        {/* Eligibility pre-prompt drawer (opened from the composer shortcut) */}
        {showEligibility ? (
          <div className="mx-auto max-h-[45dvh] w-full max-w-[760px] overflow-y-auto px-4 pb-2">
            <EligibilityPanel />
          </div>
        ) : null}

        {/* Composer */}
        <div className="shrink-0 px-3 pb-3 pt-1 sm:px-4 sm:pb-4">
          <div
            onDragOver={e => { e.preventDefault(); setDragOver(true); }}
            onDragLeave={() => setDragOver(false)}
            onDrop={e => {
              e.preventDefault();
              setDragOver(false);
              if (e.dataTransfer.files.length) void addFiles(e.dataTransfer.files);
            }}
            className={cn(
              "mx-auto max-w-[760px] rounded-3xl border bg-[#111113] shadow-[0_8px_40px_rgba(0,0,0,0.35)] transition-colors",
              dragOver ? "border-accent" : "border-white/12",
            )}
          >
            {attachments.length > 0 && (
              <div className="flex flex-wrap gap-1.5 px-3 pt-3">
                {attachments.map(a => (
                  <span key={a.id} className={cn(
                    "inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-[11px]",
                    a.state === "done" ? "bg-white/10 text-white/75" : a.state === "error" ? "bg-red-400/10 text-red-300" : "bg-white/5 text-white/50",
                  )}>
                    <FilePlus size={11} /> {a.name}
                    <button type="button" aria-label={`Remove ${a.name}`} onClick={() => setAttachments(x => x.filter(y => y.id !== a.id))} className="opacity-60 hover:opacity-100">×</button>
                  </span>
                ))}
              </div>
            )}
            <textarea
              ref={composer}
              value={message}
              onChange={event => setMessage(event.target.value)}
              onKeyDown={event => {
                if (event.key === "Enter" && !event.shiftKey) {
                  event.preventDefault();
                  void send();
                }
              }}
              placeholder={ready ? "Message Copilot…  (Enter to send, Shift+Enter for newline)" : "No model configured — open Settings to add a provider"}
              rows={1}
              aria-label="Message Copilot"
              className="max-h-[200px] w-full resize-none bg-transparent px-4 pt-3.5 text-[14px] leading-relaxed text-ink outline-none placeholder:text-white/30"
            />
            <div className="flex items-center justify-between gap-2 px-2.5 pb-2.5 pt-1">
              <div className="flex items-center gap-1">
                <input ref={fileInput} type="file" multiple className="hidden" onChange={e => { if (e.target.files) void addFiles(e.target.files); e.target.value = ""; }} />
                            <div className="mb-2 flex flex-wrap gap-1.5">
              <button
                type="button"
                onClick={() => setShowEligibility((v) => !v)}
                aria-expanded={showEligibility}
                className={cn(
                  "rounded-full border px-2.5 py-1 font-mono text-[9px] uppercase tracking-[0.12em] transition-colors",
                  showEligibility ? "border-accent bg-accent text-accent-ink" : "border-line text-ink-3 hover:text-ink",
                )}
              >
                Check eligibility
              </button>
            </div>
<button type="button" aria-label="Attach file" title="Attach file (uploads to Workspace)" onClick={() => fileInput.current?.click()} className="grid h-8 w-8 place-items-center rounded-full text-white/50 hover:bg-white/5 hover:text-white">
                  <FilePlus size={16} />
                </button>
                <span className="ml-1 hidden font-mono text-[8.5px] uppercase tracking-[0.12em] text-white/25 sm:inline">
                  {active ? `${active.label} · ${active.model}` : "no provider"} · {usage.data ? `${usage.data.calls}/${usage.data.cap}` : ""}
                </span>
              </div>
              <div className="flex items-center gap-2">
                {waiting ? (
                  <>
                    <button type="button" onClick={() => void decide("cancel")} disabled={busy} className="rounded-full px-3 py-2 text-[11px] text-white/60 hover:text-white">Cancel</button>
                    <button type="button" onClick={() => void decide("approve")} disabled={busy} className="inline-flex items-center gap-1.5 rounded-full bg-accent px-4 py-2 text-[11px] font-medium text-accent-ink">Approve <ArrowRight size={11} weight="bold" /></button>
                  </>
                ) : (
                  <button
                    type="button"
                    aria-label="Send message"
                    onClick={() => void send()}
                    disabled={busy || working || (message.trim().length === 0 && attachments.length === 0)}
                    className={cn(
                      "grid h-9 w-9 place-items-center rounded-full transition-all",
                      (message.trim().length > 0 || attachments.length > 0) && !busy && !working
                        ? "bg-accent text-accent-ink shadow-[0_0_18px_rgba(74,222,128,0.35)]"
                        : "bg-white/8 text-white/30",
                    )}
                  >
                    {busy || working ? <span className="h-3 w-3 animate-pulse rounded-full bg-current" /> : <ArrowUp size={15} weight="bold" />}
                  </button>
                )}
              </div>
            </div>
          </div>
          <p className="mt-1.5 text-center font-mono text-[8.5px] uppercase tracking-[0.14em] text-white/20">
            {dragOver ? "Drop files to attach" : "Agent reads first and asks before changing"}
          </p>
        </div>
      </div>

      {/* Right sidebar */}
      <aside
        aria-hidden={!accessOpen}
        className={cn(
          "hidden shrink-0 overflow-y-auto border-l border-line bg-surface/40 transition-all duration-300 lg:block",
          accessOpen ? "w-[300px] opacity-100" : "w-0 overflow-hidden border-l-0 opacity-0",
        )}
      >
        <div className="flex flex-col gap-5 p-4">
          <div>
            <span className="gutter">Access</span>
            <div className="mt-2 flex flex-col gap-0.5">
              {ACCESS_GROUPS.map(group => {
                const on = !excluded.includes(group.id);
                return (
                  <button
                    key={group.id}
                    type="button"
                    role="switch"
                    aria-checked={on}
                    onClick={() => setExcluded(prev => prev.includes(group.id) ? prev.filter(id => id !== group.id) : [...prev, group.id])}
                    className="flex items-center justify-between rounded-lg px-2.5 py-2 text-left transition-colors hover:bg-white/[0.03]"
                  >
                    <span className={cn("text-[12px]", on ? "text-ink-2" : "text-ink-3 line-through")}>{group.label}</span>
                    <span className={cn(
                      "relative h-4 w-7 rounded-full transition-colors",
                      on ? "bg-accent" : "bg-white/10",
                    )}>
                      <span className={cn(
                        "absolute top-0.5 h-3 w-3 rounded-full bg-white transition-all",
                        on ? "left-3.5" : "left-0.5",
                      )} />
                    </span>
                  </button>
                );
              })}
            </div>
          </div>

          <div>
            <span className="gutter">Boundary</span>
            <div className="mt-2 flex flex-col gap-2">
              {[
                ["26", "audited tools. No shell, no files. Two reviewed network tools."],
                ["0", "writes run without a tick. Only a new goal may be pre-approved."],
                ["6 KB", "cap on any single tool result."],
              ].map(([value, line]) => (
                <div key={line} className="flex gap-3">
                  <span className="mono-num w-9 shrink-0 text-[12px] text-ink">{value}</span>
                  <span className="text-[11.5px] leading-relaxed text-ink-2">{line}</span>
                </div>
              ))}
              <div className="flex items-center gap-2 border-t border-line pt-2.5">
                <ShieldCheck size={12} className="text-ink-3" aria-hidden />
                <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">same operations as the app</span>
              </div>
            </div>
          </div>

          {usage.data && (
            <div>
              <span className="gutter">Usage</span>
              <div className="mt-2">
                <div className="flex items-baseline justify-between">
                  <span className="mono-num text-[24px] leading-none text-ink">{usage.data.calls}</span>
                  <span className="mono-num text-[11px] text-ink-3">of {usage.data.cap} today</span>
                </div>
                <div className="mt-2 h-1 w-full overflow-hidden rounded-full bg-line">
                  <div className="h-full rounded-full bg-accent transition-[width] duration-700" style={{ width: `${Math.min(100, Math.round((usage.data.calls / Math.max(1, usage.data.cap)) * 100))}%` }} />
                </div>
                <p className="mt-2 font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3">{usage.data.day}</p>
              </div>
            </div>
          )}
        </div>
      </aside>
    </div>
  );
}
