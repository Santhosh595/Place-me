"use client";

import { useMemo, useState } from "react";
import Link from "next/link";
import { AnimatePresence, motion } from "motion/react";
import { Bell, CheckCircle, X } from "@phosphor-icons/react";
import { api, describeError, type Reminder } from "@/lib/api";
import { buildNotices, filterNotices, type Notice } from "@/lib/notifications";
import { useResource } from "@/lib/use-resource";
import { Badge, Button, EmptyState, ErrorNote, Skeleton } from "@/components/ui/kit";
import { FormNotice, Select } from "@/components/ui/form";
import { cn } from "@/lib/utils";

/**
 * Bell + right-side notifications panel (Overview header).
 * Replaces the standalone Notifications page: same aggregation
 * (reminders, stale applications, failing sources, waiting runs),
 * same mark-done actions — now one click from Overview.
 */
export function NotificationsBell({ compact = false }: { compact?: boolean }) {
  const reminders = useResource(() => api.reminders());
  const growth = useResource(() => api.growthOverview());
  const sources = useResource(() => api.pipelineSources());
  const runs = useResource(() => api.runs());
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [severity, setSeverity] = useState<"all" | Notice["severity"]>("all");
  const [kind, setKind] = useState("all");

  const notices = useMemo(
    () =>
      buildNotices({
        today: new Date().toISOString().slice(0, 10),
        reminders: reminders.data ?? [],
        staleApplications: growth.data?.staleApplications ?? [],
        sources: sources.data?.sources ?? [],
        runs: runs.data ?? [],
      }),
    [reminders.data, growth.data, sources.data, runs.data],
  );
  const visible = useMemo(() => filterNotices(notices, severity, kind), [notices, severity, kind]);
  const actionCount = notices.filter((n) => n.severity === "action_required").length;

  async function finishReminder(reminder: Reminder) {
    setBusy(reminder.id);
    setError(null);
    setNote(null);
    try {
      await api.patchReminder(reminder.id, { status: "sent" });
      reminders.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(null);
    }
  }

  async function markAllRead() {
    setBusy("all");
    setError(null);
    setNote(null);
    try {
      const ids = notices
        .filter((item) => item.kind === "reminder")
        .map((item) => item.id.replace("reminder:", ""));
      await Promise.all(ids.map((id) => api.patchReminder(id, { status: "sent" })));
      reminders.reload();
      setNote(`Marked ${ids.length} reminder${ids.length === 1 ? "" : "s"} done.`);
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(null);
    }
  }

  const reminderById = useMemo(() => {
    const map = new Map<string, Reminder>();
    for (const r of reminders.data ?? []) map.set(r.id, r);
    return map;
  }, [reminders.data]);

  return (
    <>
      <button
        type="button"
        onClick={() => setOpen(true)}
        aria-label={actionCount > 0 ? `Notifications, ${actionCount} need action` : "Notifications"}
        className={cn(
          "relative grid place-items-center border border-line text-ink-2 transition-colors hover:border-line-strong hover:text-ink",
          compact ? "h-9 w-9" : "h-11 w-11 sm:h-9 sm:w-9",
        )}
      >
        <Bell size={16} aria-hidden />
        {notices.length > 0 ? (
          <span className="absolute -right-1.5 -top-1.5 grid h-5 min-w-5 place-items-center rounded-full bg-accent px-1 font-mono text-[9px] font-bold text-accent-ink">
            {notices.length}
          </span>
        ) : null}
      </button>

      <AnimatePresence>
        {open ? (
          <>
            <motion.button
              type="button"
              aria-label="Close notifications"
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              onClick={() => setOpen(false)}
              className="fixed inset-0 z-[80] bg-canvas/70 backdrop-blur-[2px]"
            />
            <motion.aside
              role="dialog"
              aria-label="Notifications"
              initial={{ x: "100%" }}
              animate={{ x: 0 }}
              exit={{ x: "100%" }}
              transition={{ duration: 0.3, ease: [0.16, 1, 0.3, 1] }}
              className="fixed right-0 top-0 z-[81] flex h-[100dvh] w-full max-w-md flex-col border-l border-line-strong bg-surface shadow-[-24px_0_60px_rgba(0,0,0,0.35)]"
            >
              <div className="flex items-center justify-between border-b border-line px-4 py-3">
                <div>
                  <p className="gutter">Notifications</p>
                  <p className="mt-0.5 text-[11px] text-ink-3">
                    {notices.length} item{notices.length === 1 ? "" : "s"}
                    {actionCount > 0 ? ` · ${actionCount} need action` : ""}
                  </p>
                </div>
                <button
                  type="button"
                  onClick={() => setOpen(false)}
                  aria-label="Close notifications"
                  className="grid h-9 w-9 place-items-center text-ink-3 transition-colors hover:text-ink"
                >
                  <X size={16} aria-hidden />
                </button>
              </div>

              <div className="overflow-y-auto px-4 py-3">
                {note ? <div className="mb-3"><FormNotice>{note}</FormNotice></div> : null}
                {error ? <div className="mb-3"><ErrorNote title="Could not update" detail={error} /></div> : null}

                {reminders.loading || growth.loading ? (
                  <div className="flex flex-col gap-2">
                    <Skeleton className="h-16 w-full" />
                    <Skeleton className="h-16 w-full" />
                  </div>
                ) : notices.length === 0 ? (
                  <EmptyState
                    title="All clear."
                    body="No due reminders, stale applications, failing sources, or waiting Copilot runs right now."
                  />
                ) : (
                  <>
                    <div className="flex flex-wrap items-center gap-2">
                      {(["all", "action_required", "warning", "info"] as const).map((value) => (
                        <Button
                          key={value}
                          type="button"
                          variant={severity === value ? "primary" : "quiet"}
                          onClick={() => setSeverity(value)}
                        >
                          {value.replace("_", " ")}
                        </Button>
                      ))}
                      <Select value={kind} onChange={(event) => setKind(event.target.value)} className="w-auto">
                        <option value="all">All kinds</option>
                        {[...new Set(notices.map((n) => n.kind))].map((value) => (
                          <option key={value} value={value}>
                            {value.replaceAll("_", " ")}
                          </option>
                        ))}
                      </Select>
                    </div>

                    <ul className="mt-3 divide-y divide-line">
                      {visible.map((item) => (
                        <li key={item.id} className="flex items-start gap-3 py-3">
                          <div className="min-w-0 flex-1">
                            <div className="flex flex-wrap items-center gap-2">
                              <Badge tone={item.severity === "action_required" ? "solid" : "line"}>
                                {item.severity.replace("_", " ")}
                              </Badge>
                              <span className="font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3">
                                {item.kind.replaceAll("_", " ")}
                              </span>
                            </div>
                            <Link
                              href={item.href}
                              onClick={() => setOpen(false)}
                              className="mt-1 block text-[13px] font-medium text-ink hover:text-accent"
                            >
                              {item.title}
                            </Link>
                            <p className="mt-0.5 text-[11.5px] leading-relaxed text-ink-2">{item.detail}</p>
                          </div>
                          {item.kind === "reminder" && reminderById.get(item.id.replace("reminder:", "")) ? (
                            <Button
                              type="button"
                              variant="quiet"
                              disabled={busy === item.id.replace("reminder:", "")}
                              onClick={() => {
                                const r = reminderById.get(item.id.replace("reminder:", ""));
                                if (r) void finishReminder(r);
                              }}
                            >
                              <CheckCircle size={11} aria-hidden /> Done
                            </Button>
                          ) : null}
                        </li>
                      ))}
                    </ul>

                    {notices.some((n) => n.kind === "reminder") ? (
                      <div className="mt-4 border-t border-line pt-3">
                        <Button type="button" variant="quiet" disabled={busy === "all"} onClick={() => void markAllRead()}>
                          {busy === "all" ? "Marking…" : "Mark all reminders done"}
                        </Button>
                      </div>
                    ) : null}
                  </>
                )}
              </div>
            </motion.aside>
          </>
        ) : null}
      </AnimatePresence>
    </>
  );
}
