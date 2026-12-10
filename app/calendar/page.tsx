"use client";

import { useEffect, useMemo, useState } from "react";
import { CaretLeft, CaretRight } from "@phosphor-icons/react";
import { api, describeError, type Opportunity } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { DeleteButton } from "@/components/ui/delete-button";
import { Reveal, Stagger, StaggerItem } from "@/components/motion/primitives";
import {
  Badge,
  Button,
  EmptyState,
  ErrorNote,
  Gutter,
  Panel,
  PanelHead,
  Skeleton,
} from "@/components/ui/kit";
import { Field, FormError, FormNotice, Select } from "@/components/ui/form";
import { DateTimePicker } from "@/components/schedule/date-time-picker";
import { AgentSchedulesPanel } from "@/components/schedule/agent-schedules-panel";
import { cn } from "@/lib/utils";

const WEEKDAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/** Pure UTC date math: no local timezone can shift a deadline into another day. */
function monthLabel(month: string): string {
  const [year, m] = month.split("-").map(Number);
  return new Intl.DateTimeFormat("en-US", {
    month: "long",
    year: "numeric",
    timeZone: "UTC",
  }).format(new Date(Date.UTC(year, m - 1, 1)));
}

function grid(month: string): { day: number; date: string }[] {
  const [year, m] = month.split("-").map(Number);
  const firstWeekday = new Date(Date.UTC(year, m - 1, 1)).getUTCDay();
  const offset = (firstWeekday + 6) % 7;
  const total = new Date(Date.UTC(year, m, 0)).getUTCDate();
  const cells: { day: number; date: string }[] = [];
  for (let day = 1; day <= total; day++) {
    cells.push({
      day,
      date: `${month}-${String(day).padStart(2, "0")}`,
    });
  }
  // Monday-first: `offset` blanks, then the real days. Pad the tail too, so a
  // short final week cannot expose the grid's divider colour as a phantom cell.
  const padded = [...Array(offset).fill({ day: 0, date: "" }), ...cells];
  while (padded.length % 7 !== 0) padded.push({ day: 0, date: "" });
  return padded as { day: number; date: string }[];
}

function shiftMonth(month: string, delta: number): string {
  const [year, m] = month.split("-").map(Number);
  const next = new Date(Date.UTC(year, m - 1 + delta, 1));
  return `${next.getUTCFullYear()}-${String(next.getUTCMonth() + 1).padStart(2, "0")}`;
}

function readable(date: string): string {
  const [year, month, day] = date.split("-").map(Number);
  return new Intl.DateTimeFormat("en-US", {
    weekday: "long",
    day: "numeric",
    month: "long",
    timeZone: "UTC",
  }).format(new Date(Date.UTC(year, month - 1, day)));
}

export default function CalendarPage() {
  const opportunities = useResource(() => api.opportunities(200));
  const preferences = useResource(() => api.preferences());
  const needsDate = useResource(() => api.needsDate());
  const applications = useResource(() => api.applications());
  const goals = useResource(() => api.goals());
  const reminders = useResource(() => api.reminders(true));

  const [month, setMonth] = useState<string | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [scope, setScope] = useState<"today" | "all">("all");
  const [targetType, setTargetType] = useState("application");
  const [targetId, setTargetId] = useState("");
  const [dueAt, setDueAt] = useState("");
  const [channel, setChannel] = useState("in_app");
  const [reminderBusy, setReminderBusy] = useState(false);
  const [reminderError, setReminderError] = useState<string | null>(null);
  const [reminderNote, setReminderNote] = useState<string | null>(null);

  useEffect(() => {
    const today = preferences.data?.today;
    if (today && !month) {
      setMonth(today.slice(0, 7));
      setSelected(today);
    }
  }, [preferences.data, month]);

  const byDate = useMemo(() => {
    const map = new Map<string, Opportunity[]>();
    for (const item of opportunities.data ?? []) {
      if (!item.deadlineAt) continue;
      const date = item.deadlineAt.slice(0, 10);
      const list = map.get(date) ?? [];
      list.push(item);
      map.set(date, list);
    }
    return map;
  }, [opportunities.data]);

  const targetOptions = useMemo(() => {
    if (targetType === "application") {
      return (applications.data ?? []).map((item) => ({
        id: item.id,
        label: `${item.companyName || item.company} — ${item.role}`,
      }));
    }
    if (targetType === "goal") {
      return (goals.data ?? []).map((item) => ({ id: item.id, label: item.title }));
    }
    if (targetType === "opportunity") {
      return (opportunities.data ?? []).slice(0, 200).map((item) => ({
        id: item.id,
        label: item.title,
      }));
    }
    return [];
  }, [targetType, applications.data, goals.data, opportunities.data]);

  async function addReminder(event: React.FormEvent) {
    event.preventDefault();
    if (!targetId || !dueAt) {
      setReminderError("Choose a record and a due date.");
      return;
    }
    setReminderBusy(true);
    setReminderError(null);
    setReminderNote(null);
    try {
      await api.createReminder({
        targetType,
        targetId,
        dueAt: new Date(dueAt).toISOString(),
        channel,
      });
      setReminderNote("Reminder created. An identical one will not be duplicated.");
      setDueAt("");
      reminders.reload();
    } catch (cause) {
      setReminderError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setReminderBusy(false);
    }
  }

  async function setReminderStatus(id: string, status: string) {
    setReminderError(null);
    try {
      await api.patchReminder(id, { status });
      reminders.reload();
    } catch (cause) {
      setReminderError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    }
  }

  async function removeReminder(id: string) {
    if (!window.confirm("Delete this reminder?")) return;
    setReminderError(null);
    try {
      await api.deleteReminder(id);
      reminders.reload();
    } catch (cause) {
      setReminderError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    }
  }

  function reminderLabel(target_type: string, target_id: string): string {
    if (target_type === "opportunity") return (opportunities.data ?? []).find((item) => item.id === target_id)?.title ?? "Opportunity";
    if (target_type === "application") {
      const app = (applications.data ?? []).find((item) => item.id === target_id);
      return app ? `${app.companyName || app.company} — ${app.role}` : "Application";
    }
    if (target_type === "goal") return (goals.data ?? []).find((item) => item.id === target_id)?.title ?? "Goal";
    return target_type.replace("_", " ");
  }

  const cells = month ? grid(month) : [];
  const today = preferences.data?.today ?? null;
  const selectedItems = selected ? byDate.get(selected) ?? [] : [];

  const visibleReminders = useMemo(() => {
    const all = reminders.data ?? [];
    if (scope === "all" || !today) return all;
    return all.filter((r) => (r.dueAt ?? "").slice(0, 10) === today);
  }, [reminders.data, scope, today]);
  const monthDeadlines = cells.reduce(
    (sum, cell) => sum + (cell.date ? byDate.get(cell.date)?.length ?? 0 : 0),
    0,
  );

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Find · calendar"
        title={
          <>
            Deadlines,
            <br />
            one grid.
          </>
        }
        lede="Every role with a published closing date, placed on the day it closes. Dates are read as UTC and are never re-interpreted by the browser's timezone."
        aside={
          <div className="flex items-end gap-8 border-l border-line pl-6">
            <div>
              <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
                {opportunities.loading ? "—" : monthDeadlines}
              </div>
              <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
                this month
              </p>
            </div>
            <div className="hidden sm:block">
              <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
                {needsDate.loading ? "—" : (needsDate.data ?? []).length}
              </div>
              <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
                need a date
              </p>
            </div>
          </div>
        }
      />

      <div className="grid gap-4 lg:grid-cols-12">
        <div className="min-w-0 lg:col-span-8">
          <Panel>
            <div className="flex items-center justify-between gap-3 border-b border-line px-4 py-3">
              <span className="text-[13px] text-ink" aria-live="polite">
                {month ? monthLabel(month) : "Loading…"}
              </span>
              <div className="flex items-center gap-1">
                <button
                  type="button"
                  onClick={() => {
                    if (!today) return;
                    setMonth(today.slice(0, 7));
                    setSelected(today);
                  }}
                  className="h-7 px-2 font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3 transition-colors hover:text-ink"
                >
                  Today
                </button>
                <button
                  type="button"
                  aria-label="Previous month"
                  onClick={() => month && setMonth(shiftMonth(month, -1))}
                  className="grid h-7 w-7 place-items-center border border-line text-ink-2 transition-colors hover:border-accent hover:text-ink"
                >
                  <CaretLeft size={12} weight="bold" />
                </button>
                <button
                  type="button"
                  aria-label="Next month"
                  onClick={() => month && setMonth(shiftMonth(month, 1))}
                  className="grid h-7 w-7 place-items-center border border-line text-ink-2 transition-colors hover:border-accent hover:text-ink"
                >
                  <CaretRight size={12} weight="bold" />
                </button>
              </div>
            </div>

            {opportunities.error ? (
              <ErrorNote
                title="The feed did not load"
                detail={describeError(opportunities.error)}
                action={<Button onClick={opportunities.reload}>Try again</Button>}
              />
            ) : opportunities.loading || !month ? (
              <div className="p-4">
                <Skeleton className="h-[336px] w-full" />
              </div>
            ) : (
              <div className="p-3">
                <div className="grid grid-cols-7 gap-px bg-line">
                  {WEEKDAYS.map((day) => (
                    <div key={day} className="bg-canvas px-2 py-1.5">
                      <span className="gutter">{day}</span>
                    </div>
                  ))}
                  {cells.map((cell, index) => {
                    if (!cell.date) {
                      return <div key={`blank-${index}`} className="min-h-[58px] bg-canvas" />;
                    }
                    const items = byDate.get(cell.date) ?? [];
                    const isToday = cell.date === today;
                    const isSelected = cell.date === selected;
                    return (
                      <button
                        key={cell.date}
                        type="button"
                        onClick={() => setSelected(cell.date)}
                        aria-pressed={isSelected}
                        aria-current={isToday ? "date" : undefined}
                        aria-label={`${cell.date}${isToday ? ", today" : ""}${items.length ? `, ${items.length} deadlines` : ""}`}
                        className={cn(
                          "group relative flex min-h-[58px] flex-col items-start gap-2 bg-canvas p-2 text-left transition-colors hover:bg-raise/70",
                          isSelected && "bg-raise",
                        )}
                      >
                        <span
                          className={cn(
                            "mono-num text-[11px]",
                            isToday ? "text-ink" : "text-ink-2",
                          )}
                        >
                          {String(cell.day).padStart(2, "0")}
                        </span>
                        {items.length > 0 ? (
                          <span className="flex items-center gap-1">
                            <span className="h-1.5 w-1.5 bg-accent" />
                            <span className="mono-num text-[9.5px] text-ink-3">
                              {items.length}
                            </span>
                          </span>
                        ) : null}
                        {isToday ? (
                          <span className="absolute right-1.5 top-1.5 h-1 w-1 border border-ink-3" />
                        ) : null}
                        {isSelected ? (
                          <span className="absolute inset-x-0 bottom-0 h-px bg-accent" />
                        ) : null}
                      </button>
                    );
                  })}
                </div>
              </div>
            )}
          </Panel>
        </div>

        <div className="min-w-0 lg:col-span-4">
          <Panel className="h-full">
            <PanelHead
              label={selected ? readable(selected) : "Pick a day"}
              action={<Badge tone="quiet">{selectedItems.length}</Badge>}
            />
            {selectedItems.length === 0 ? (
              <EmptyState
                title="Nothing closes this day."
                body="Select a day with a square marker, or widen the month. Deadlines only appear when the source published one."
              />
            ) : (
              <Stagger className="divide-y divide-line" step={0.04}>
                {selectedItems.map((item) => (
                  <StaggerItem key={item.id} y={6}>
                    <a
                      href={item.url}
                      target="_blank"
                      rel="noreferrer"
                      className="block px-4 py-3 transition-colors hover:bg-raise/60"
                    >
                      <p className="text-[12.5px] leading-snug text-ink">{item.title}</p>
                      <p className="mt-1 font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
                        {item.companyNameKnown ? item.companyName : item.organizer} ·{" "}
                        {item.source}
                      </p>
                    </a>
                  </StaggerItem>
                ))}
              </Stagger>
            )}
          </Panel>
        </div>
      </div>

      <div className="grid gap-4 lg:grid-cols-12">
        <div className="min-w-0 lg:col-span-8">
          <Panel>
            <PanelHead
              label="Reminders"
              action={
                <span className="flex items-center gap-2">
                  <span className="flex border border-line" role="tablist" aria-label="Reminder range">
                    <button type="button" role="tab" aria-selected={scope === "today"} onClick={() => setScope("today")} className={`px-2.5 py-1 font-mono text-[9.5px] uppercase tracking-[0.12em] ${scope === "today" ? "bg-accent text-accent-ink" : "text-ink-3 hover:text-ink"}`}>Today</button>
                    <button type="button" role="tab" aria-selected={scope === "all"} onClick={() => setScope("all")} className={`px-2.5 py-1 font-mono text-[9.5px] uppercase tracking-[0.12em] ${scope === "all" ? "bg-accent text-accent-ink" : "text-ink-3 hover:text-ink"}`}>All</button>
                  </span>
                  <span className="mono-num text-[10px] text-ink-3">{visibleReminders.length}</span>
                </span>
              }
            />
            {reminders.error ? (
              <ErrorNote title="Reminders did not load" detail={describeError(reminders.error)} action={<Button onClick={reminders.reload}>Try again</Button>} />
            ) : reminders.loading ? (
              <div className="p-4"><Skeleton className="h-20 w-full" /></div>
            ) : visibleReminders.length === 0 ? (
              <EmptyState
                title={scope === "today" ? "Nothing due today." : "No reminders yet."}
                body="A reminder is a due instant tied to a real opportunity, application or goal. It is delivered by the worker, not by this page opening."
              />
            ) : (
              <ul className="divide-y divide-line">
                {visibleReminders.slice(0, 20).map((reminder) => (
                  <li key={reminder.id} className="flex flex-wrap items-center gap-2 px-4 py-2.5">
                    <div className="min-w-0 flex-1">
                      <p className="truncate text-[12px] text-ink">{reminderLabel(reminder.targetType, reminder.targetId)}</p>
                      <p className="mt-0.5 font-mono text-[9px] uppercase tracking-[0.08em] text-ink-3">
                        {reminder.targetType} · {reminder.channel} · {reminder.dueAt.replace("T", " ").slice(0, 16)}
                      </p>
                    </div>
                    <Badge tone={reminder.status === "queued" ? "line" : "quiet"}>{reminder.status}</Badge>
                    {reminder.status === "queued" ? (
                      <>
                        <Button variant="quiet" onClick={() => void setReminderStatus(reminder.id, "cancelled")}>Cancel</Button>
                        <DeleteButton label="Delete reminder" onClick={() => void removeReminder(reminder.id)} />
                      </>
                    ) : (
                      <DeleteButton label="Delete reminder" onClick={() => void removeReminder(reminder.id)} />
                    )}
                  </li>
                ))}
              </ul>
            )}
            {reminderError ? <div className="px-4 pb-4"><FormError>{reminderError}</FormError></div> : null}
          </Panel>
        </div>
        <div className="min-w-0 lg:col-span-4">
          <Panel>
            <PanelHead label="Add a reminder" />
            <form onSubmit={addReminder} className="flex flex-col gap-3 p-4">
              <Field label="Target type">
                <Select
                  value={targetType}
                  onChange={(event) => { setTargetType(event.target.value); setTargetId(""); }}
                >
                  <option value="application">Application</option>
                  <option value="opportunity">Opportunity</option>
                  <option value="goal">Goal</option>
                </Select>
              </Field>
              <Field label="Record" hint={targetOptions.length === 0 ? "Nothing of this type exists yet." : undefined}>
                <Select value={targetId} onChange={(event) => setTargetId(event.target.value)}>
                  <option value="">Choose…</option>
                  {targetOptions.map((option) => (
                    <option key={option.id} value={option.id}>{option.label}</option>
                  ))}
                </Select>
              </Field>
              <DateTimePicker label="Due" value={dueAt} onChange={setDueAt} hint="One picker: date and time together. Clear resets it." />
              <Field label="Channel" hint="Only configured channels can deliver.">
                <Select value={channel} onChange={(event) => setChannel(event.target.value)}>
                  {["in_app", "telegram", "discord", "ntfy", "email"].map((item) => (
                    <option key={item} value={item}>{item}</option>
                  ))}
                </Select>
              </Field>
              {reminderNote ? <FormNotice>{reminderNote}</FormNotice> : null}
              {reminderError ? <FormError>{reminderError}</FormError> : null}
              <Button type="submit" variant="primary" disabled={reminderBusy || !targetId || !dueAt}>
                {reminderBusy ? "Creating…" : "Create reminder"}
              </Button>
            </form>
          </Panel>
        </div>
      </div>

      <Reveal>
        <div className="flex flex-wrap items-center gap-2">
          <Gutter>
            {(needsDate.data ?? []).length > 0
              ? `${(needsDate.data ?? []).length} roles have no published date and cannot be placed on the grid.`
              : "Every open role has a published closing date."}
          </Gutter>
        </div>
      </Reveal>
          <AgentSchedulesPanel />
    </div>
  );
}
