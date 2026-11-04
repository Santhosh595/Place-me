"use client";

import { useState } from "react";
import {
  ArrowClockwise,
  CheckCircle,
  Copy,
  GitBranch,
  WarningCircle,
} from "@phosphor-icons/react";
import { api, describeError, type UpdateStatus } from "@/lib/api";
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

export default function UpdatesPage() {
  const initial = useResource(() => api.updateStatus());
  const [checked, setChecked] = useState<UpdateStatus | null>(null);
  const [checking, setChecking] = useState(false);
  const [applying, setApplying] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const [applyError, setApplyError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  const status = checked ?? initial.data;
  const busy = checking || applying;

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
    setApplying(true);
    setApplyError(null);
    setMessage(null);
    try {
      const result = await api.applyUpdate();
      setMessage(`${result.message} Log: ${result.log}`);
    } catch (cause) {
      setApplyError(cause instanceof Error ? describeError(cause) : String(cause));
    } finally {
      setApplying(false);
    }
  }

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

  return (
    <div className="flex flex-col gap-8">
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
            <p className="mt-3 max-w-[24ch] text-[11px] leading-relaxed text-ink-3">
              Automatic updates are {status?.autoUpdate ? "enabled" : "off"} by default.
            </p>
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
                {status?.selfUpdate ? (
                  <>
                    <Button onClick={apply} disabled={busy || status.behind === 0}>
                      <CheckCircle size={12} aria-hidden />
                      {applying ? "Starting" : "Update now"}
                    </Button>
                    <p className="mt-2 text-[10.5px] leading-relaxed text-ink-3">
                      Self-update is enabled for this process. The stack restarts when the build finishes.
                    </p>
                  </>
                ) : (
                  <p className="text-[10.5px] leading-relaxed text-ink-3">
                    In-app apply is off. Run the command above, or start with{" "}
                    <code className="font-mono text-ink-2">CAREER_OS_SELF_UPDATE=1</code> to
                    enable the button.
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
        Automatic updates are opt-in: set <code className="font-mono">CAREER_OS_AUTO_UPDATE=1</code>{" "}
        and run <code className="font-mono">scripts/auto-update.sh</code> from a timer. It checks
        first and applies only when the branch is behind. This page never updates without a click.
      </p>
    </div>
  );
}
