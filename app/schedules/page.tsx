"use client";

import { useState } from "react";
import Link from "next/link";
import { ArrowRight, Clock, Play, Plus, Trash } from "@phosphor-icons/react";
import { api, ApiError, describeError, type AgentSchedule } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { Reveal } from "@/components/motion/primitives";
import {
  Badge,
  Button,
  EmptyState,
  ErrorNote,
  Gutter,
  Panel,
  PanelHead,
  SkeletonRows,
} from "@/components/ui/kit";
import { Field, FormError, Input, Textarea } from "@/components/ui/form";

const PRESETS: { label: string; cron: string; detail: string }[] = [
  { label: "Weekdays at 09:00", cron: "0 9 * * 1-5", detail: "Five mornings a week" },
  { label: "Daily at 08:30", cron: "30 8 * * *", detail: "Every day" },
  { label: "Friday at 18:00", cron: "0 18 * * 5", detail: "One weekly review" },
];

function when(value: string | null): string {
  if (!value) return "none";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  return `${date.toLocaleString("en-GB", {
    timeZone: "UTC",
    day: "2-digit",
    month: "short",
    hour: "2-digit",
    minute: "2-digit",
  })} UTC`;
}

function statusTone(status: string | null): "solid" | "line" | "quiet" {
  if (status === "done") return "solid";
  if (status === "error") return "line";
  return "quiet";
}

function ScheduleRow({
  schedule,
  busy,
  onRun,
  onToggle,
  onDelete,
}: {
  schedule: AgentSchedule;
  busy: boolean;
  onRun: () => void;
  onToggle: () => void;
  onDelete: () => void;
}) {
  return (
    <li className="border-b border-line px-4 py-4 last:border-b-0">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <p className="text-[13.5px] text-ink">{schedule.name}</p>
            <Badge tone={schedule.enabled ? "solid" : "line"}>
              {schedule.enabled ? "armed" : "paused"}
            </Badge>
            {schedule.lastRunStatus ? (
              <Badge tone={statusTone(schedule.lastRunStatus)}>
                {schedule.lastRunStatus}
              </Badge>
            ) : null}
          </div>
          <p className="mt-1.5 max-w-[78ch] text-[11.5px] leading-relaxed text-ink-2">
            {schedule.prompt}
          </p>
          <div className="mt-2 flex flex-wrap gap-x-4 gap-y-1 font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">
            <span>cron {schedule.cron}</span>
            <span>next {schedule.enabled ? when(schedule.nextRunAt) : "paused"}</span>
            {schedule.lastRunAt ? <span>last {when(schedule.lastRunAt)}</span> : null}
          </div>
          {schedule.lastError ? (
            <p className="mt-2 max-w-[78ch] text-[11px] leading-relaxed text-ink-2">
              Last error: {schedule.lastError}
            </p>
          ) : null}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Button onClick={onRun} disabled={busy}>
            <Play size={11} weight="fill" aria-hidden />
            Run now
          </Button>
          <Button variant="quiet" onClick={onToggle} disabled={busy}>
            {schedule.enabled ? "Pause" : "Resume"}
          </Button>
          <Button
            variant="quiet"
            onClick={onDelete}
            disabled={busy}
            aria-label={`Delete ${schedule.name}`}
          >
            <Trash size={12} aria-hidden />
          </Button>
        </div>
      </div>
      {schedule.lastRunId ? (
        <Link
          href={`/copilot?run=${encodeURIComponent(schedule.lastRunId)}`}
          className="mt-2 inline-flex items-center gap-1 font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3 hover:text-accent"
        >
          Open the last run
          <ArrowRight size={10} weight="bold" aria-hidden />
        </Link>
      ) : null}
    </li>
  );
}

export default function SchedulesPage() {
  const schedules = useResource(() => api.schedules());
  const [name, setName] = useState("");
  const [prompt, setPrompt] = useState("");
  const [cron, setCron] = useState(PRESETS[0].cron);
  const [enabled, setEnabled] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);

  async function create() {
    setBusy("create");
    setError(null);
    setNotice(null);
    try {
      const created = await api.createSchedule({
        name: name.trim(),
        prompt: prompt.trim(),
        cron: cron.trim(),
        exclude: [],
        enabled,
      });
      setName("");
      setPrompt("");
      setNotice(`“${created.name}” saved. ${created.enabled ? `Next run ${when(created.nextRunAt)}.` : "It is paused."}`);
      schedules.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new ApiError(0, String(cause))));
    } finally {
      setBusy(null);
    }
  }

  async function act(id: string, action: () => Promise<unknown>, done: string) {
    setBusy(id);
    setError(null);
    setNotice(null);
    try {
      await action();
      setNotice(done);
      schedules.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new ApiError(0, String(cause))));
    } finally {
      setBusy(null);
    }
  }

  const rows = schedules.data ?? [];
  const armed = rows.filter((row) => row.enabled).length;

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Today · schedules"
        title={
          <>
            Runs on a clock.
            <br />
            Still asks first.
          </>
        }
        lede="A schedule starts the same Copilot run you would start by hand. It reads, researches and prepares; every write becomes a proposal. Nothing is submitted from here."
        aside={
          <div className="flex items-end gap-8 border-l border-line pl-6">
            <div>
              <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
                {schedules.loading ? "—" : armed}
              </div>
              <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
                armed
              </p>
            </div>
            <div className="hidden sm:block">
              <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
                {schedules.loading ? "—" : rows.length}
              </div>
              <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
                total
              </p>
            </div>
          </div>
        }
      />

      <div className="grid gap-4 lg:grid-cols-12">
        <Reveal className="min-w-0 lg:col-span-7">
          <Panel>
            <PanelHead
              label="Your schedules"
              action={
                <Badge tone="quiet">
                  <Clock size={10} aria-hidden />
                  server local time
                </Badge>
              }
            />
            {schedules.loading ? (
              <SkeletonRows rows={3} />
            ) : schedules.error ? (
              <ErrorNote
                title="Schedules did not load"
                detail={describeError(schedules.error)}
                action={<Button onClick={schedules.reload}>Try again</Button>}
              />
            ) : rows.length === 0 ? (
              <EmptyState
                title="No scheduled runs yet."
                body="Create one on the right. Until then, nothing runs in the background."
              />
            ) : (
              <ul>
                {rows.map((schedule) => (
                  <ScheduleRow
                    key={schedule.id}
                    schedule={schedule}
                    busy={busy === schedule.id}
                    onRun={() =>
                      void act(
                        schedule.id,
                        () => api.runSchedule(schedule.id),
                        `Started “${schedule.name}”. The run pauses on its first write.`,
                      )
                    }
                    onToggle={() =>
                      void act(
                        schedule.id,
                        () =>
                          api.updateSchedule(schedule.id, {
                            enabled: !schedule.enabled,
                          }),
                        schedule.enabled
                          ? `Paused “${schedule.name}”.`
                          : `Resumed “${schedule.name}”.`,
                      )
                    }
                    onDelete={() => {
                      if (!window.confirm(`Delete “${schedule.name}”? This cannot be undone.`)) return;
                      void act(
                        schedule.id,
                        () => api.deleteSchedule(schedule.id),
                        `Deleted “${schedule.name}”.`,
                      );
                    }}
                  />
                ))}
              </ul>
            )}
          </Panel>
        </Reveal>

        <Reveal delay={0.05} className="min-w-0 lg:col-span-5">
          <Panel>
            <PanelHead label="New schedule" action={<Plus size={12} className="text-ink-3" aria-hidden />} />
            <div className="flex flex-col gap-4 p-4">
              <Field label="Name">
                <Input
                  value={name}
                  onChange={(event) => setName(event.target.value)}
                  placeholder="Monday application prep"
                  maxLength={80}
                />
              </Field>
              <Field
                label="What to do"
                hint="Prepare-only is added by the server. A scheduled run cannot submit an application."
              >
                <Textarea
                  value={prompt}
                  onChange={(event) => setPrompt(event.target.value)}
                  rows={4}
                  placeholder="Review new roles and prepare the best two applications."
                />
              </Field>
              <Field
                label="Cron"
                hint="Five fields: minute hour day-of-month month day-of-week. Interpreted in the server's timezone."
              >
                <Input
                  value={cron}
                  onChange={(event) => setCron(event.target.value)}
                  placeholder="0 9 * * 1-5"
                  spellCheck={false}
                  className="font-mono"
                />
              </Field>
              <div className="flex flex-wrap gap-1.5">
                {PRESETS.map((preset) => (
                  <button
                    key={preset.cron}
                    type="button"
                    onClick={() => setCron(preset.cron)}
                    title={preset.detail}
                    className="border border-line px-2 py-1 font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3 transition-colors hover:border-line-strong hover:text-ink"
                  >
                    {preset.label}
                  </button>
                ))}
              </div>
              <label className="flex items-start gap-2.5 text-[11.5px] leading-relaxed text-ink-2">
                <input
                  type="checkbox"
                  checked={enabled}
                  onChange={(event) => setEnabled(event.target.checked)}
                  className="mt-0.5 accent-[var(--accent)]"
                />
                Arm it as soon as it is saved.
              </label>
              {error ? <FormError>{error}</FormError> : null}
              {notice ? (
                <p role="status" className="border border-line px-3 py-2 text-[11.5px] leading-relaxed text-ink-2">
                  {notice}
                </p>
              ) : null}
              <div className="flex items-center justify-between gap-3 border-t border-line pt-4">
                <Gutter>Next time is computed by the backend.</Gutter>
                <Button
                  variant="primary"
                  onClick={() => void create()}
                  disabled={
                    busy === "create" ||
                    name.trim().length === 0 ||
                    prompt.trim().length === 0 ||
                    cron.trim().length === 0
                  }
                >
                  <Plus size={11} weight="bold" aria-hidden />
                  {busy === "create" ? "Saving…" : "Save schedule"}
                </Button>
              </div>
            </div>
          </Panel>
        </Reveal>
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <Clock size={13} className="text-ink-3" aria-hidden />
        <Gutter>
          Times are shown in UTC; cron fields are evaluated in the server&apos;s timezone. A run needs a configured model provider, and will record the refusal here if there is none.
        </Gutter>
      </div>
    </div>
  );
}
