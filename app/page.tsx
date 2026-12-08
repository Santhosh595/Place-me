"use client";

import Link from "next/link";
import { useEffect, useState } from "react";
import { ArrowRight, CalendarCheck, Check, Lightning, SlidersHorizontal, WarningCircle } from "@phosphor-icons/react";
import { api, describeError, type MissionTask, type Opportunity } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { CountUp, Reveal, Stagger, StaggerItem } from "@/components/motion/primitives";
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
  SkeletonRows,
} from "@/components/ui/kit";
import { Field, Input } from "@/components/ui/form";
import { cn, titleCase } from "@/lib/utils";
import { SocialLinks } from "@/components/apps/social-links";
import { ActivityHeatmap } from "@/components/ui/activity-heatmap";
import { Clock } from "@/components/ui/clock";

type WidgetId = "mission" | "activity" | "agenda" | "closing" | "copilot" | "followups" | "links" | "note";

const WIDGETS: { id: WidgetId; label: string; detail: string }[] = [
  { id: "mission", label: "Today's mission", detail: "The planner's ordered task list." },
  { id: "activity", label: "Activity", detail: "Completed missions and a GitHub-style heatmap." },
  { id: "agenda", label: "Today's schedule", detail: "Reminders, deadlines and next steps due today." },
  { id: "closing", label: "Closing soon", detail: "Roles whose deadline is nearest." },
  { id: "copilot", label: "Copilot card", detail: "The large shortcut into the agent." },
  { id: "followups", label: "Follow-ups", detail: "Applications with a next step." },
  { id: "links", label: "Quick links", detail: "GitHub, LinkedIn, YouTube and Discord." },
  { id: "note", label: "Scratchpad", detail: "A local note saved in this browser." },
];

const DEFAULT_WIDGETS: WidgetId[] = ["mission", "activity", "agenda", "closing", "copilot", "followups", "links"];

function WidgetPicker({
  enabled,
  onToggle,
  onReset,
  onClose,
}: {
  enabled: WidgetId[];
  onToggle: (id: WidgetId) => void;
  onReset: () => void;
  onClose: () => void;
}) {
  return (
    <Panel>
      <PanelHead
        label="Customise dashboard"
        action={<Button variant="quiet" onClick={onClose}>Done</Button>}
      />
      <div className="grid gap-px bg-line sm:grid-cols-2 xl:grid-cols-3">
        {WIDGETS.map((widget) => {
          const active = enabled.includes(widget.id);
          return (
            <button
              key={widget.id}
              type="button"
              onClick={() => onToggle(widget.id)}
              aria-pressed={active}
              className="flex items-start gap-3 bg-surface px-4 py-3 text-left transition-colors hover:bg-raise/60"
            >
              <span className={cn("static-check mt-0.5", active && "is-checked")} aria-hidden />
              <span className="min-w-0">
                <span className="block text-[12px] text-ink">{widget.label}</span>
                <span className="mt-0.5 block text-[10.5px] leading-relaxed text-ink-3">{widget.detail}</span>
              </span>
            </button>
          );
        })}
      </div>
      <div className="flex items-center justify-between gap-3 border-t border-line px-4 py-3">
        <p className="text-[10.5px] text-ink-3">Saved in this browser. The layout is not written to your database.</p>
        <Button variant="quiet" onClick={onReset}>Reset layout</Button>
      </div>
    </Panel>
  );
}

function streakValue(streak: Record<string, unknown>): number | null {
  for (const key of ["current", "days", "longest"]) {
    const value = streak[key];
    if (typeof value === "number" && Number.isFinite(value)) return value;
  }
  return null;
}

function minutes(value: number): string {
  return `${value}m`;
}

function daysLeft(value: number | null): string {
  if (value === null || value === undefined) return "—";
  if (value < 0) return "closed";
  if (value === 0) return "today";
  return `${value}d`;
}

function TaskRow({
  task,
  index,
  onDone,
  busy,
}: {
  task: MissionTask;
  index: number;
  onDone: (task: MissionTask) => void;
  busy: boolean;
}) {
  return (
    <div className="group flex min-w-0 items-center gap-4 px-4 py-3.5 transition-colors hover:bg-raise/60">
      <span className="mono-num w-6 shrink-0 text-[11px] text-ink-3">
        {String(index + 1).padStart(2, "0")}
      </span>
      <div className="min-w-0 flex-1">
        <p className="truncate text-[13.5px] text-ink">{task.title}</p>
        <p className="mt-0.5 font-mono text-[10px] uppercase tracking-[0.12em] text-ink-3">
          {task.isEvent ? "Event · " : ""}
          {titleCase(task.kind)}
          {task.daysUntilDue !== null ? ` · due in ${task.daysUntilDue}d` : ""}
        </p>
        {task.why ? (
          <p className="mt-1 max-w-[62ch] text-[11px] leading-relaxed text-ink-3">
            {task.why}{" "}
            {task.href ? (
              <Link href={task.href} className="text-ink-2 underline decoration-line-strong underline-offset-2 hover:text-accent">
                {task.action ?? "Open the record"}
              </Link>
            ) : (
              task.action
            )}
          </p>
        ) : null}
      </div>
      <span className="mono-num shrink-0 text-[12px] text-ink-2">
        {minutes(task.estimateMinutes)}
      </span>
      <button
        type="button"
        onClick={() => onDone(task)}
        disabled={busy || task.done}
        aria-label={`Mark “${task.title}” done`}
        aria-pressed={task.done}
        title={task.done ? "Completed today" : "Mark done"}
        className={cn(
          "ml-1 grid h-6 w-6 shrink-0 place-items-center border transition-colors disabled:cursor-progress",
          task.done
            ? "border-accent bg-accent text-accent-ink"
            : "border-line text-ink-3 hover:border-accent hover:text-ink disabled:opacity-40",
        )}
      >
        <Check size={12} weight="bold" aria-hidden />
      </button>
    </div>
  );
}

function OpportunityRow({ item, index }: { item: Opportunity; index: number }) {
  const org = item.companyNameKnown ? item.companyName : item.organizer;
  const place = item.remote ? "remote" : item.location;
  // Some organisers already name their city; printing it twice reads as a bug.
  const showPlace = Boolean(place && !org.toLowerCase().includes(place!.toLowerCase()));
  return (
    <Link
      href="/opportunities"
      className="group flex items-center gap-4 border-b border-line px-4 py-3.5 transition-colors last:border-b-0 hover:bg-raise/60"
    >
      <span className="mono-num w-6 shrink-0 text-[11px] text-ink-3">
        {String(index + 1).padStart(2, "0")}
      </span>
      <div className="min-w-0 flex-1">
        <p className="truncate text-[13.5px] text-ink transition-transform duration-300 group-hover:translate-x-0.5">
          {item.title}
        </p>
        <p className="mt-0.5 truncate font-mono text-[10px] uppercase tracking-[0.12em] text-ink-3">
          {titleCase(item.type ?? "opportunity")} · {org}
          {showPlace ? ` · ${place}` : ""}
        </p>
      </div>
      <span
        className={cn(
          "mono-num shrink-0 text-[12px]",
          item.daysLeft !== null && item.daysLeft <= 3 ? "text-ink" : "text-ink-2",
        )}
      >
        {daysLeft(item.daysLeft)}
      </span>
    </Link>
  );
}

export default function OverviewPage() {
  const summary = useResource(() => api.progressSummary());
  const mission = useResource(() => api.mission());
  const closing = useResource(() => api.closingSoon());
  const heatmap = useResource(() => api.heatmap("90d"));
  const profile = useResource(() => api.profile());
  const providers = useResource(() => api.providers());
  const applications = useResource(() => api.applications());
  const reminders = useResource(() => api.reminders(true));
  const [widgets, setWidgets] = useState<WidgetId[]>(DEFAULT_WIDGETS);
  const [customising, setCustomising] = useState(false);
  const [note, setNote] = useState("");
  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [doneError, setDoneError] = useState<string | null>(null);
  const [agendaError, setAgendaError] = useState<string | null>(null);
  const [agendaBusy, setAgendaBusy] = useState<string | null>(null);
  const [startDismissed, setStartDismissed] = useState(() =>
    typeof window === "undefined"
      ? false
      : window.localStorage.getItem("place-me-getting-started") === "done",
  );

  function dismissStart() {
    try {
      window.localStorage.setItem("place-me-getting-started", "done");
    } catch {
      /* storage blocked: the guide still hides for this session */
    }
    setStartDismissed(true);
  }

  useEffect(() => {
    try {
      const raw = localStorage.getItem("career-dashboard-widgets");
      if (raw) {
        const parsed = JSON.parse(raw) as string[];
        if (Array.isArray(parsed)) {
          const migrated = parsed.map((id) => (id === "signal" ? "activity" : id)) as WidgetId[];
          setWidgets(migrated.filter((id) => WIDGETS.some((widget) => widget.id === id)));
        }
      }
      setNote(localStorage.getItem("career-scratchpad") ?? "");
    } catch {
      /* local storage can be blocked; defaults still render */
    }
  }, []);

  function persistWidgets(next: WidgetId[]) {
    setWidgets(next);
    try {
      localStorage.setItem("career-dashboard-widgets", JSON.stringify(next));
    } catch {
      /* the session keeps the chosen layout either way */
    }
  }

  function toggleWidget(id: WidgetId) {
    persistWidgets(widgets.includes(id) ? widgets.filter((item) => item !== id) : [...widgets, id]);
  }

  function saveNote(value: string) {
    setNote(value);
    try {
      localStorage.setItem("career-scratchpad", value);
    } catch {
      /* no-op */
    }
  }

  async function finishReminder(id: string) {
    setAgendaBusy(id);
    setAgendaError(null);
    try {
      await api.patchReminder(id, { status: "sent" });
      reminders.reload();
    } catch (cause) {
      setAgendaError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setAgendaBusy(null);
    }
  }

  async function complete(task: MissionTask) {
    if (busyKey) return;
    setBusyKey(task.key);
    setDoneError(null);
    try {
      await api.missionDone(task.kind, task.target);
      mission.reload();
      summary.reload();
      heatmap.reload();
    } catch (cause) {
      setDoneError(cause instanceof Error ? cause.message : "The task could not be recorded.");
    } finally {
      setBusyKey(null);
    }
  }

  const streak = summary.data ? streakValue(summary.data.streak) : null;
  const totals = summary.data?.totals ?? [];
  const tasks = mission.data?.tasks ?? [];
  const doneToday = tasks.filter((task) => task.done).length;
  const todayActivity =
    (heatmap.data?.days ?? []).find((day) => day.date === heatmap.data?.to)?.total ?? 0;
  const setupSteps = [
    {
      label: "Complete your profile",
      done: Boolean(profile.data?.name?.trim() && profile.data?.targetRoles.length),
      href: "/profile",
      detail: "Basics, contact, education, achievements, skills — one page, in order.",
    },
    {
      label: "Set role targets",
      done: (profile.data?.targetRoles.length ?? 0) > 0,
      href: "/profile",
      detail: "Relevance needs to know what you are aiming at.",
    },
    {
      label: "Configure a provider",
      done: (providers.data ?? []).length > 0,
      href: "/settings",
      detail: "The copilot refuses to run until one exists.",
    },
    {
      label: "Track one application",
      done: (applications.data ?? []).length > 0,
      href: "/applications",
      detail: "The pipeline starts with a single stored row.",
    },
  ];
  const setupOpen = setupSteps.some((step) => !step.done);
  const today = summary.data?.today ?? null;
  const todayReminders = (reminders.data ?? []).filter(
    (reminder) => reminder.status === "queued" && (!today || reminder.dueAt.slice(0, 10) === today),
  );
  const todayApplications = (applications.data ?? []).filter(
    (application) => application.nextStepAt && (!today || application.nextStepAt.slice(0, 10) === today),
  );
  const todayDeadlines = (closing.data ?? []).filter(
    (item) => item.deadlineAt && (!today || item.deadlineAt.slice(0, 10) === today),
  );
  const agendaCount = todayReminders.length + todayApplications.length + todayDeadlines.length;
  const openFollowups = (applications.data ?? [])
    .filter((application) => application.nextStep || application.nextStepAt)
    .slice(0, 6);

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow={summary.data ? `Overview · ${summary.data.today}` : "Overview"}
        title={
          <>
            Today,
            <br />
            in order.
          </>
        }
        lede="One list, one number, one next action. Every figure here is read from your local database; nothing is sampled or estimated."
        aside={
          <div className="flex items-end gap-8 border-l border-line pl-6">
            <div>
              <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
                {summary.loading ? <Skeleton className="h-10 w-12" /> : streak !== null ? <CountUp value={streak} /> : "—"}
              </div>
              <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
                day streak
              </p>
            </div>
            <div className="hidden sm:block">
              <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
                {mission.loading ? <Skeleton className="h-10 w-12" /> : minutes(mission.data?.plannedMinutes ?? 0)}
              </div>
              <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
                planned
              </p>
            </div>
          </div>
        }
      />

      <div className="flex flex-wrap items-center justify-between gap-3 border-y border-line py-2">
        <div className="flex flex-wrap items-center gap-3">
          <span className="font-mono text-[9.5px] uppercase tracking-[0.14em] text-ink-3">
            Dashboard
          </span>
          <span className="font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
            {widgets.length}/{WIDGETS.length} widgets
          </span>
          <span className="h-4 w-px bg-line" aria-hidden />
          <Clock />
        </div>
        <Button variant="quiet" onClick={() => setCustomising((value) => !value)} aria-expanded={customising}>
          <SlidersHorizontal size={11} weight="bold" aria-hidden />
          {customising ? "Close customiser" : "Customise"}
        </Button>
      </div>

      {customising ? (
        <WidgetPicker
          enabled={widgets}
          onToggle={toggleWidget}
          onReset={() => persistWidgets(DEFAULT_WIDGETS)}
          onClose={() => setCustomising(false)}
        />
      ) : null}

      {!startDismissed && (closing.data?.length ?? 0) === 0 && (applications.data?.length ?? 0) === 0 ? (
        <Panel>
          <PanelHead label="Start here" />
          <div className="space-y-3 p-4">
            <p className="text-[12.5px] leading-relaxed text-ink-2">
              Place Me is empty on a fresh install. Step 1 is your profile — everything about you in one
              place — then these steps get you to a useful first day.
            </p>
            <ol className="grid gap-2 sm:grid-cols-2">
              {[
                ["1", "Complete your profile", "Name, targets, contact, education, achievements, skills.", "/profile"],
                ["2", "Add public job sources", "Quick-start fills the feed with real postings.", "/sources"],
                ["3", "Review one opportunity", "Open a role and check the facts before applying.", "/opportunities"],
                ["4", "Track the roles you like", "Move a role into your pipeline and add a next step.", "/applications"],
                ["5", "Set one reminder", "Give tomorrow a single clear action.", "/calendar"],
              ].map(([number, title, detail, href]) => (
                <li key={number} className="border border-line p-3">
                  <div className="flex items-start gap-3">
                    <span className="grid h-5 w-5 shrink-0 place-items-center border border-line font-mono text-[9px] text-ink-3">
                      {number}
                    </span>
                    <div className="min-w-0">
                      <p className="text-[12px] text-ink">{title}</p>
                      <p className="mt-1 text-[11px] leading-relaxed text-ink-3">{detail}</p>
                      <Link href={href} className="mt-2 inline-flex items-center gap-1 font-mono text-[9px] uppercase tracking-[0.1em] text-accent hover:underline pointer-coarse:min-h-10 pointer-coarse:px-1">
                        Open page <ArrowRight size={10} aria-hidden />
                      </Link>
                    </div>
                  </div>
                </li>
              ))}
            </ol>
            <Button variant="quiet" onClick={dismissStart}>Hide this guide</Button>
          </div>
        </Panel>
      ) : null}

      {setupOpen ? (
        <Reveal>
          <Panel>
            <PanelHead
              label="First run"
              action={
                <span className="mono-num text-[10px] text-ink-3">
                  {setupSteps.filter((step) => step.done).length}/{setupSteps.length}
                </span>
              }
            />
            <ul className="divide-y divide-line">
              {setupSteps.map((step) => (
                <li key={step.label}>
                  <Link
                    href={step.href}
                    className="flex items-start gap-3 px-4 py-3 transition-colors hover:bg-raise/50"
                  >
                    <span className={cn("static-check mt-0.5", step.done && "is-checked")} aria-hidden />
                    <span className="min-w-0 flex-1">
                      <span className={cn("block text-[12.5px]", step.done ? "text-ink-3" : "text-ink")}>
                        {step.label}
                      </span>
                      <span className="mt-0.5 block text-[11px] leading-relaxed text-ink-3">
                        {step.detail}
                      </span>
                    </span>
                    <span className="shrink-0 font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
                      {step.done ? "done" : "open"}
                    </span>
                  </Link>
                </li>
              ))}
            </ul>
          </Panel>
        </Reveal>
      ) : null}

      {widgets.includes("agenda") ? (
        <Reveal>
          <Panel>
            <PanelHead
              label="Today's schedule"
              action={
                <div className="flex items-center gap-2">
                  <Badge tone="quiet">{agendaCount}</Badge>
                  <Link href="/calendar" className="font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3 hover:text-ink">
                    calendar
                  </Link>
                </div>
              }
            />
            {reminders.error ? (
              <div className="border-b border-line px-4 py-2.5 text-[11px] text-ink-2">
                Reminders did not load. {describeError(reminders.error)}
              </div>
            ) : null}
            {agendaError ? <div className="border-b border-line px-4 py-2.5 text-[11px] text-ink-2">{agendaError}</div> : null}
            {agendaCount === 0 ? (
              <div className="flex flex-col items-start gap-2 px-4 py-5">
                <CalendarCheck size={18} className="text-ink-3" aria-hidden />
                <p className="text-[13px] text-ink">Nothing scheduled for today.</p>
                <p className="max-w-[58ch] text-[11.5px] leading-relaxed text-ink-2">
                  Reminders due today, application next steps and deadlines closing today appear here. Add one from the calendar and it will surface on the day.
                </p>
              </div>
            ) : (
              <ul className="divide-y divide-line">
                {todayReminders.map((reminder) => (
                  <li key={reminder.id} className="flex flex-wrap items-center gap-3 px-4 py-2.5">
                    <span className="font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3">reminder</span>
                    <span className="min-w-0 flex-1 truncate text-[12px] text-ink">
                      {reminder.targetType.replace("_", " ")} · {reminder.dueAt.slice(11, 16)}
                    </span>
                    <Button
                      variant="quiet"
                      disabled={agendaBusy === reminder.id}
                      onClick={() => void finishReminder(reminder.id)}
                    >
                      <Check size={10} weight="bold" aria-hidden />
                      Done
                    </Button>
                  </li>
                ))}
                {todayDeadlines.map((item) => (
                  <li key={item.id} className="flex flex-wrap items-center gap-3 px-4 py-2.5">
                    <span className="font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3">deadline</span>
                    <Link href={`/opportunities/${item.id}`} className="min-w-0 flex-1 truncate text-[12px] text-ink hover:text-accent">
                      {item.title}
                    </Link>
                    <span className="font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">closes today</span>
                  </li>
                ))}
                {todayApplications.map((application) => (
                  <li key={application.id} className="flex flex-wrap items-center gap-3 px-4 py-2.5">
                    <span className="font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3">follow-up</span>
                    <Link href="/applications" className="min-w-0 flex-1 truncate text-[12px] text-ink hover:text-accent">
                      {application.companyName || application.company} — {application.nextStep || application.role}
                    </Link>
                    <ArrowRight size={11} className="text-ink-3" aria-hidden />
                  </li>
                ))}
              </ul>
            )}
          </Panel>
        </Reveal>
      ) : null}

      <div className="grid gap-4 lg:grid-cols-12">
        {widgets.includes("mission") ? (
        <Reveal className="min-w-0 lg:col-span-7">
          <Panel className="h-full">
            <PanelHead
              label="Today's mission"
              action={
                <span className="mono-num text-[11px] text-ink-3">
                  {mission.data ? `${mission.data.availableMinutes} min available` : "—"}
                </span>
              }
            />
            {mission.loading ? (
              <SkeletonRows rows={4} />
            ) : mission.error ? (
              <ErrorNote
                title="The mission planner is not answering"
                detail={`${mission.error.status ? `HTTP ${mission.error.status} · ` : ""}${mission.error.message}`}
                action={<Button onClick={mission.reload}>Try again</Button>}
              />
            ) : tasks.length === 0 ? (
              <EmptyState
                title="Nothing due today."
                body={
                  mission.data?.nothingToDo
                    ? "The planner looked and found no task worth your time today. Add a goal or a deadline and it will have something to work with."
                    : "There are no tasks on today's plan."
                }
                action={<ButtonLink href="/roadmap">Open roadmap</ButtonLink>}
              />
            ) : (
              <>
                {doneError ? (
                  <p role="alert" className="border-b border-line px-4 py-2.5 text-[11.5px] text-ink-2">
                    {doneError} The task is still on today’s plan.
                  </p>
                ) : null}
                <Stagger className="divide-y divide-line">
                  {tasks.map((task, index) => (
                    <StaggerItem key={task.key}>
                      <TaskRow
                        task={task}
                        index={index}
                        onDone={(next) => void complete(next)}
                        busy={busyKey === task.key}
                      />
                    </StaggerItem>
                  ))}
                </Stagger>
              </>
            )}
          </Panel>
        </Reveal>
        ) : null}

        {widgets.includes("activity") ? (
        <Reveal delay={0.08} className="min-w-0 lg:col-span-5">
          <Panel className="flex h-full flex-col">
            <PanelHead
              label="Activity"
              action={
                <Badge tone={heatmap.error ? "line" : "solid"}>
                  {heatmap.error ? "unavailable" : heatmap.loading ? "reading" : `${todayActivity} today`}
                </Badge>
              }
            />
            <div className="flex flex-1 flex-col gap-4 p-4">
              {heatmap.loading ? (
                <Skeleton className="h-32 w-full" />
              ) : heatmap.error ? (
                <ErrorNote
                  title="Activity is unavailable"
                  detail={`${heatmap.error.status ? `HTTP ${heatmap.error.status} · ` : ""}${heatmap.error.message}`}
                  action={<Button onClick={heatmap.reload}>Try again</Button>}
                />
              ) : (heatmap.data?.days ?? []).length === 0 ? (
                <p className="text-[13px] leading-relaxed text-ink-2">
                  No activity recorded yet. Tick a mission and today&apos;s square fills in.
                </p>
              ) : (
                <>
                  <div className="flex items-baseline justify-between gap-3">
                    <p className="text-[12px] leading-relaxed text-ink-2">
                      Each completed mission adds one unit to today.
                    </p>
                    <span className="mono-num shrink-0 text-[11px] text-ink-3">
                      {doneToday}/{tasks.length} ticked
                    </span>
                  </div>
                  <ActivityHeatmap
                    days={heatmap.data?.days ?? []}
                    cellSize={9}
                    gap={2}
                    showWeekdays={false}
                    showMonths={false}
                  />
                  <div className="flex flex-wrap gap-x-3 gap-y-1">
                    {totals.length === 0 ? (
                      <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
                        no tracked sources yet
                      </span>
                    ) : (
                      totals.slice(0, 4).map(([label, value]) => (
                        <span
                          key={label}
                          className="font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3"
                        >
                          {titleCase(label)} <span className="mono-num text-ink-2">{value}</span>
                        </span>
                      ))
                    )}
                  </div>
                </>
              )}
              <div className="mt-auto border-t border-line pt-4">
                {summary.data?.streak ? (
                  <div className="grid grid-cols-3 gap-2">
                    {[
                      ["current", summary.data.streak.current ?? 0],
                      ["longest", summary.data.streak.longest ?? 0],
                      ["today", summary.data.streak.activeToday ? 1 : 0],
                    ].map(([label, value]) => (
                      <div key={String(label)}>
                        <p className="mono-num text-[16px] text-ink">
                          {label === "today" ? (value ? "yes" : "no") : value}
                        </p>
                        <p className="mt-1 font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3">
                          {label === "today" ? "active today" : `${label} streak`}
                        </p>
                      </div>
                    ))}
                  </div>
                ) : (
                  <p className="font-mono text-[10px] uppercase tracking-[0.14em] text-ink-3">
                    Streak · not available
                  </p>
                )}
              </div>
            </div>
          </Panel>
        </Reveal>
        ) : null}
      </div>

      <div className="grid gap-4 lg:grid-cols-12">
        {widgets.includes("closing") ? (
        <Reveal delay={0.05} className="min-w-0 lg:col-span-8">
          <Panel>
            <PanelHead
              label="Closing soon"
              action={
                <Link
                  href="/opportunities"
                  className="inline-flex items-center gap-1 font-mono text-[10px] uppercase tracking-[0.14em] text-ink-3 transition-colors hover:text-ink"
                >
                  All roles
                  <ArrowRight size={11} weight="bold" aria-hidden />
                </Link>
              }
            />
            {closing.loading ? (
              <SkeletonRows rows={4} />
            ) : closing.error ? (
              <ErrorNote
                title="Opportunities are unavailable"
                detail={`${closing.error.status ? `HTTP ${closing.error.status} · ` : ""}${closing.error.message}`}
                action={<Button onClick={closing.reload}>Try again</Button>}
              />
            ) : (closing.data ?? []).length === 0 ? (
              <EmptyState
                title="No deadlines in the next window."
                body="Nothing is closing soon. New roles appear here as soon as a source reports them."
              />
            ) : (
              (closing.data ?? []).slice(0, 5).map((item, index) => (
                <OpportunityRow key={item.id} item={item} index={index} />
              ))
            )}
          </Panel>
        </Reveal>
        ) : null}

        {widgets.includes("copilot") ? (
        <Reveal delay={0.12} className="min-w-0 lg:col-span-4">
          <div className="flex h-full flex-col justify-between gap-8 border border-accent bg-accent p-5 text-accent-ink">
            <div className="flex items-center justify-between">
              <span className="font-mono text-[10px] uppercase tracking-[0.18em] opacity-60">
                Copilot
              </span>
              <Lightning size={16} weight="fill" aria-hidden />
            </div>
            <div>
              <p className="text-[22px] font-semibold leading-[1.05] tracking-[-0.03em]">
                Reads first.
                <br />
                Asks before changing.
              </p>
              <p className="mt-3 max-w-[30ch] text-[12.5px] leading-relaxed opacity-70">
                A local agent with twenty-six audited tools. Changes pause for
                a tick; only a short memory note saves itself.
              </p>
            </div>
            <div className="flex items-center justify-between gap-3 border-t border-accent-ink/20 pt-4">
              <span className="font-mono text-[10px] uppercase tracking-[0.12em] opacity-60">
                local agent · memory notes auto-save
              </span>
              <Link
                href="/copilot"
                className="inline-flex h-8 items-center gap-1.5 border border-accent-ink bg-accent-ink px-3 font-mono text-[10px] uppercase tracking-[0.14em] text-accent transition-opacity hover:opacity-85"
              >
                Open
                <ArrowRight size={11} weight="bold" aria-hidden />
              </Link>
            </div>
          </div>
        </Reveal>
        ) : null}
      </div>

      <div className="grid gap-4 lg:grid-cols-12">
        {widgets.includes("followups") ? (
        <Reveal delay={0.04} className="min-w-0 lg:col-span-7">
          <Panel>
            <PanelHead label="Follow-ups" action={<Badge tone="quiet">{openFollowups.length}</Badge>} />
            {applications.error ? (
              <ErrorNote title="Applications did not load" detail={describeError(applications.error)} />
            ) : openFollowups.length === 0 ? (
              <EmptyState title="No next steps recorded." body="Add a next step or a next-step date to an application and it appears here." action={<ButtonLink href="/applications">Open applications</ButtonLink>} />
            ) : (
              <ul className="divide-y divide-line">
                {openFollowups.map((application) => (
                  <li key={application.id} className="flex flex-wrap items-center gap-3 px-4 py-2.5">
                    <div className="min-w-0 flex-1">
                      <Link href="/applications" className="block truncate text-[12px] text-ink hover:text-accent">
                        {application.companyName || application.company} — {application.role}
                      </Link>
                      <p className="mt-0.5 truncate font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
                        {application.status} · {application.nextStep || "next step not written"}
                      </p>
                    </div>
                    <span className="font-mono text-[9px] text-ink-3">
                      {application.nextStepAt ? application.nextStepAt.slice(0, 10) : "no date"}
                    </span>
                  </li>
                ))}
              </ul>
            )}
          </Panel>
        </Reveal>
        ) : null}

        {widgets.includes("links") ? (
        <Reveal delay={0.06} className="min-w-0 lg:col-span-5">
          <Panel>
            <PanelHead label="Quick links" action={<span className="font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">external</span>} />
            <div className="p-4">
              <SocialLinks />
            </div>
          </Panel>
        </Reveal>
        ) : null}

        {widgets.includes("note") ? (
        <Reveal delay={0.08} className="min-w-0 lg:col-span-5">
          <Panel>
            <PanelHead label="Scratchpad" action={<span className="font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">local only</span>} />
            <div className="p-4">
              <Field label="Today's note" hint="Saved in this browser. It never reaches the API or another device.">
                <Input value={note} onChange={(event) => saveNote(event.target.value)} placeholder="What should future-you remember?" />
              </Field>
            </div>
          </Panel>
        </Reveal>
        ) : null}
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <WarningCircle size={13} className="text-ink-3" aria-hidden />
        <Gutter>
          All values are local. If a panel says unavailable, the backend did not answer — it is not an empty result.
        </Gutter>
      </div>
    </div>
  );
}
