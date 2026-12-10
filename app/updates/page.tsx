"use client";

import { useEffect, useState } from "react";
import { motion } from "motion/react";
import {
  ArrowClockwise,
  CheckCircle,
  Copy,
  GitBranch,
  WarningCircle,
} from "@phosphor-icons/react";
import { api, describeError, type UpdateProgress, type UpdateStatus } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { Reveal } from "@/components/motion/primitives";
import {
  Badge,
  Button,
  ErrorNote,
  Gutter,
  Panel,
  PanelHead,
  Skeleton,
} from "@/components/ui/kit";
import { cn } from "@/lib/utils";
import { Checkbox } from "@/components/ui/form";
import { UpdatingOverlay, type UpdatePhase } from "@/components/updates/updating-overlay";
import { useRouter } from "next/navigation";

const PHASES = [
  ["check", "Check"],
  ["backup", "Backup"],
  ["stop", "Stop"],
  ["pull", "Pull"],
  ["install", "Install"],
  ["build-backend", "Build backend"],
  ["build-frontend", "Build frontend"],
  ["restart", "Restart"],
  ["done", "Done"],
] as const;

function when(value: string): string {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  return date.toLocaleString("en-GB", {
    day: "2-digit",
    month: "short",
    hour: "2-digit",
    minute: "2-digit",
  });
}

function Row({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex flex-wrap items-baseline justify-between gap-2 border-b border-line px-4 py-3 last:border-b-0">
      <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
        {label}
      </span>
      <span className="max-w-[60ch] break-all text-right font-mono text-[10.5px] text-ink-2">
        {value}
      </span>
    </div>
  );
}


function overlayPhases(current: string | undefined, failed: boolean): UpdatePhase[] {
  const currentIndex = PHASES.findIndex(([key]) => key === current);
  return PHASES.map(([key, label], index) => ({
    id: key,
    label,
    state: failed
      ? index < currentIndex ? "done" : index === currentIndex ? "active" : "pending"
      : currentIndex < 0
        ? "pending"
        : index < currentIndex
          ? "done"
          : index === currentIndex
            ? "active"
            : "pending",
  })) as UpdatePhase[];
}

export default function UpdatesPage() {
  const initial = useResource(() => api.updateStatus());
  const [checked, setChecked] = useState<UpdateStatus | null>(null);
  const [checking, setChecking] = useState(false);
  const [applying, setApplying] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const [applyError, setApplyError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [runId, setRunId] = useState<string | null>(null);
  const [progress, setProgress] = useState<UpdateProgress | null>(null);
  const [reconnecting, setReconnecting] = useState(false);

  const status = checked ?? initial.data;
  useEffect(() => {
    try {
      const stored = window.sessionStorage.getItem("place-me:update-run");
      if (stored && runId === null) setRunId(stored);
    } catch { /* storage unavailable: overlay simply will not resume */ }
    // mount-only restore
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const router = useRouter();
  const [overlayDismissed, setOverlayDismissed] = useState(false);
  const [autoBusy, setAutoBusy] = useState(false);

  async function toggleSelfUpdate(enabled: boolean) {
    setAutoBusy(true);
    setApplyError(null);
    try {
      await api.setSelfUpdate(enabled);
      setChecked(await api.updateStatus());
    } catch (cause) {
      setApplyError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setAutoBusy(false);
    }
  }

  async function toggleAutoUpdate(enabled: boolean) {
    setAutoBusy(true);
    setApplyError(null);
    try {
      await api.setAutoUpdate(enabled);
      initial.reload();
      if (checked) {
        try { setChecked(await api.updateStatus()); } catch { /* reload covers it */ }
      }
    } catch (cause) {
      setApplyError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setAutoBusy(false);
    }
  }
  const updateRunning =
    runId !== null && progress?.state !== "done" && progress?.state !== "failed";
  const busy = checking || applying || updateRunning;

  async function check() {
    setChecking(true);
    setMessage(null);
    setApplyError(null);
    try {
      setChecked(await api.checkUpdates());
    } catch (cause) {
      setApplyError(cause instanceof Error ? describeError(cause) : String(cause));
    } finally {
      setChecking(false);
    }
  }

  async function apply() {
    setOverlayDismissed(false);
    setApplying(true);
    setApplyError(null);
    setMessage(null);
    setReconnecting(false);
    try {
      const result = await api.applyUpdate();
      try { window.sessionStorage.setItem("place-me:update-run", result.runId); } catch { /* private mode */ }
      setRunId(result.runId);
      setProgress(null);
    } catch (cause) {
      setApplyError(cause instanceof Error ? describeError(cause) : String(cause));
    } finally {
      setApplying(false);
    }
  }

  useEffect(() => {
    if (!runId || progress?.state === "done" || progress?.state === "failed") return;
    let stopped = false;
    async function tick() {
      try {
        const next = await api.updateProgress(runId!);
        if (stopped) return;
        setProgress(next);
        setReconnecting(false);
        if (next.state === "done") {
          try { window.sessionStorage.removeItem("place-me:update-run"); } catch { /* ignore */ }
          setMessage(`Updated to ${next.commit || "the latest commit"}.`);
          window.setTimeout(() => router.push("/"), 1200);
          setChecked(await api.updateStatus());
        } else if (next.state === "failed") {
          try { window.sessionStorage.removeItem("place-me:update-run"); } catch { /* ignore */ }
          setApplyError(next.error || next.message || "The update failed.");
        }
      } catch {
        // The old server is down mid-restart; the progress file is durable,
        // so polling simply resumes against the new server when it answers.
        if (!stopped) setReconnecting(true);
      }
    }
    void tick();
    const timer = window.setInterval(() => void tick(), 800);
    return () => {
      stopped = true;
      window.clearInterval(timer);
    };
  }, [runId, progress?.state, router]);

  async function copy() {
    if (!status) return;
    try {
      await navigator.clipboard.writeText(status.updateCommand);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1600);
    } catch {
      setApplyError("The clipboard was blocked; copy the command from the text below.");
    }
  }

  const showOverlay =
    !overlayDismissed &&
    (applying || runId !== null) &&
    (updateRunning || progress?.state === "failed" || progress?.state === "done");

  return (
    <div className="flex flex-col gap-8">
      {showOverlay ? (
        <UpdatingOverlay
          title={
            progress?.state === "done"
              ? "Update complete"
              : progress?.state === "failed"
                ? "Update failed"
                : "Updating Place Me"
          }
          phases={overlayPhases(progress?.phase ?? "check", progress?.state === "failed")}
          pct={progress?.state === "done" ? 100 : Math.round((progress?.pct ?? 0) * 100)}
          detail={
            progress?.state === "failed"
              ? progress.error || progress.message || "The update did not finish. Nothing was half-applied silently — check the log below."
              : reconnecting
                ? "Restarting… waiting for the new version to answer."
                : (progress?.message || "Backing up, pulling, rebuilding and restarting. This page unlocks when the new version is back.")
          }
          failed={progress?.state === "failed"}
          onDismiss={() => {
            try { window.sessionStorage.removeItem("place-me:update-run"); } catch { /* ignore */ }
            setOverlayDismissed(true);
            setRunId(null);
            setProgress(null);
          }}
        />
      ) : null}
      <PageHeader
        eyebrow="System · updates"
        title={
          <>
            Keep the checkout
            <br />
            current.
          </>
        }
        lede="Updates pull the current branch, back up the database, rebuild both halves, and restart the stack. Your data directory is never replaced."
        aside={
          <div className="border-l border-line pl-6">
            <Badge
              tone={
                !status
                  ? "quiet"
                  : !status.available
                    ? "line"
                    : status.behind > 0
                      ? "solid"
                      : "line"
              }
            >
              {!status
                ? "reading"
                : !status.available
                  ? "not a checkout"
                  : status.behind > 0
                    ? `${status.behind} behind`
                    : "up to date"}
            </Badge>
            <div className="mt-3">
              <Checkbox
                label="Auto-update when the timer runs"
                checked={Boolean(status?.autoUpdate)}
                disabled={autoBusy || !status}
                onChange={(event) => void toggleAutoUpdate(event.target.checked)}
              />
              <p className="mt-1 text-[10px] leading-relaxed text-ink-3">
                Off by default. When on, the update timer applies new versions automatically.
              </p>
            </div>
          </div>
        }
      />

      {applyError ? (
        <ErrorNote title="The update action did not start" detail={applyError} />
      ) : null}
      {message ? (
        <div className="border border-line bg-surface px-4 py-3 text-[11.5px] leading-relaxed text-ink-2">
          {message}
        </div>
      ) : null}

      {runId ? (
        <Panel>
          <PanelHead label="Update progress" />
          <div className="space-y-4 p-4">
            <div>
              <div className="flex items-center justify-between gap-3">
                <span className="text-[12px] text-ink">
                  {progress?.message ?? "Starting the updater…"}
                </span>
                <span className="font-mono text-[10px] text-ink-3">
                  {Math.round((progress?.pct ?? 0) * 100)}%
                </span>
              </div>
              <div
                className="mt-2 h-2 w-full overflow-hidden border border-line bg-canvas"
                role="progressbar"
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={Math.round((progress?.pct ?? 0) * 100)}
              >
                <motion.div
                  className="h-full bg-accent"
                  initial={false}
                  animate={{ width: `${Math.max(2, Math.round((progress?.pct ?? 0) * 100))}%` }}
                  transition={{ duration: 0.4, ease: "easeOut" }}
                />
              </div>
              <p className="mt-2 font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
                {progress?.phase ?? "starting"} · {runId}
              </p>
            </div>

            {reconnecting ? (
              <p className="border border-accent/40 bg-accent/5 px-3 py-2 text-[11px] text-ink-2">
                The app is restarting. Waiting to reconnect…
              </p>
            ) : null}

            <ol className="grid gap-1.5 sm:grid-cols-3">
              {PHASES.map(([key, label]) => {
                const currentIndex = PHASES.findIndex(([phase]) => phase === progress?.phase);
                const index = PHASES.findIndex(([phase]) => phase === key);
                const done = progress?.state === "done" || (currentIndex >= 0 && index < currentIndex);
                const active = key === progress?.phase && progress?.state === "running";
                return (
                  <li
                    key={key}
                    className={cn(
                      "flex items-center gap-2 border px-2 py-1.5 text-[10px]",
                      done
                        ? "border-line bg-raise/60 text-ink"
                        : active
                          ? "border-accent text-ink"
                          : "border-line text-ink-3",
                    )}
                  >
                    {done ? <CheckCircle size={11} aria-hidden /> : <span className="font-mono">·</span>}
                    {label}
                  </li>
                );
              })}
            </ol>

            {progress?.lines.length ? (
              <pre
                aria-live="polite"
                className="max-h-48 overflow-auto whitespace-pre-wrap break-words border border-line bg-canvas p-3 font-mono text-[9.5px] leading-relaxed text-ink-2"
              >
                {progress.lines.join("\n")}
              </pre>
            ) : null}
          </div>
        </Panel>
      ) : null}

      <div className="grid gap-4 lg:grid-cols-12">
        <Reveal className="min-w-0 lg:col-span-7">
          <Panel>
            <PanelHead
              label="This checkout"
              action={
                <Button variant="quiet" onClick={check} disabled={busy}>
                  <ArrowClockwise size={11} aria-hidden />
                  {checking ? "Checking" : "Check for updates"}
                </Button>
              }
            />
            {initial.loading && !status ? (
              <div className="p-4">
                <Skeleton className="h-40 w-full" />
              </div>
            ) : initial.error && !status ? (
              <ErrorNote
                title="Update status did not load"
                detail={describeError(initial.error)}
                action={<Button onClick={initial.reload}>Try again</Button>}
              />
            ) : status ? (
              <>
                <div className="border-b border-line px-4 py-4">
                  <div className="flex flex-wrap items-center gap-2">
                    <GitBranch size={14} className="text-ink-3" aria-hidden />
                    <p className="text-[13px] text-ink">
                      {status.branch ?? "detached"} · {status.commit ?? "unknown"}
                    </p>
                    {status.dirty ? (
                      <Badge tone="line">
                        <WarningCircle size={10} aria-hidden /> tracked changes
                      </Badge>
                    ) : null}
                  </div>
                  <p className="mt-2 max-w-[70ch] text-[11.5px] leading-relaxed text-ink-2">
                    {status.behind > 0
                      ? `${status.behind} commit${status.behind === 1 ? "" : "s"} available from ${status.upstream ?? "upstream"}.`
                      : status.upstream
                        ? `Current with ${status.upstream}.`
                        : "This branch has no upstream configured."}
                  </p>
                  {status.error ? (
                    <p className="mt-2 max-w-[70ch] text-[11px] leading-relaxed text-ink-3">
                      {status.error}
                    </p>
                  ) : null}
                </div>
                <Row label="version" value={status.version} />
                <Row label="latest" value={status.latest ?? "unknown"} />
                <Row label="repository" value={status.repo} />
                <Row label="checked" value={when(status.checkedAt)} />
              </>
            ) : null}
          </Panel>
        </Reveal>

        <Reveal className="min-w-0 lg:col-span-5">
          <Panel>
            <PanelHead label="How an update runs" />
            <div className="p-4">
              <ol className="flex flex-col gap-3 text-[11.5px] leading-relaxed text-ink-2">
                <li className="flex gap-2">
                  <span className="mono-num text-ink-3">01</span>
                  Back up the SQLite database to the data directory.
                </li>
                <li className="flex gap-2">
                  <span className="mono-num text-ink-3">02</span>
                  Refuse to pull if tracked files have local changes.
                </li>
                <li className="flex gap-2">
                  <span className="mono-num text-ink-3">03</span>
                  Fast-forward, rebuild the backend and frontend, restart.
                </li>
              </ol>
              <div className="mt-4 border-t border-line pt-4">
                <Gutter>Manual command</Gutter>
                <div className="mt-2 flex flex-wrap items-center gap-2">
                  <code className="border border-line px-2 py-1 font-mono text-[10px] text-ink-2">
                    {status?.updateCommand ?? "./update.sh --yes"}
                  </code>
                  <Button variant="quiet" onClick={copy} disabled={!status}>
                    <Copy size={11} aria-hidden />
                    {copied ? "Copied" : "Copy"}
                  </Button>
                </div>
              </div>
              <div className="mt-4 border-t border-line pt-4">
                <Checkbox
                  label="Allow the Update button in this page"
                  checked={Boolean(status?.selfUpdate)}
                  disabled={autoBusy || !status}
                  onChange={(event) => void toggleSelfUpdate(event.target.checked)}
                />
                <p className="mt-1 text-[10px] leading-relaxed text-ink-3">
                  Off by default. When on, you can update from this page and watch it restart:
                  the full-screen updater takes over until the new version is back.
                </p>
                {status?.selfUpdate ? (
                  <>
                    <div className="mt-3">
                      <Button onClick={apply} disabled={busy || status.dirty}>
                        <CheckCircle size={12} aria-hidden />
                        {applying
                          ? "Starting"
                          : updateRunning
                            ? "Updating…"
                            : status.behind > 0
                              ? "Update now"
                              : "Refresh install"}
                      </Button>
                    </div>
                    <p className="mt-2 text-[10.5px] leading-relaxed text-ink-3">
                      Self-update is enabled. Progress appears above, and the page reconnects after
                      the restart.
                    </p>
                  </>
                ) : (
                  <p className="mt-2 text-[10.5px] leading-relaxed text-ink-3">
                    Turn the switch above on to enable the button here — or run the manual
                    command above in a terminal.
                  </p>
                )}
              </div>
            </div>
          </Panel>
        </Reveal>
      </div>

      {status && status.commits.length > 0 ? (
        <Reveal>
          <Panel>
            <PanelHead label="Available commits" />
            <ul className="divide-y divide-line">
              {status.commits.map((commit) => (
                <li
                  key={commit}
                  className="px-4 py-2.5 font-mono text-[10.5px] leading-relaxed text-ink-2"
                >
                  {commit}
                </li>
              ))}
            </ul>
          </Panel>
        </Reveal>
      ) : null}

      <p className="max-w-[80ch] text-[11px] leading-relaxed text-ink-3">
        Automatic updates are <strong>off by default</strong> on a fresh install. Opt in with the
        toggle above, or set <code className="font-mono">PLACE_ME_AUTO_UPDATE=1</code> and run{" "}
        <code className="font-mono">scripts/auto-update.sh</code> from a timer. It checks first and
        applies only when the branch is behind. This page never updates without a click.
      </p>
    </div>
  );
}
