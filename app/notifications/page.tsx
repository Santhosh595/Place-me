"use client";

import { useMemo, useState } from "react";
import { api, describeError, type Reminder } from "@/lib/api";
import { buildNotices, filterNotices, type Notice } from "@/lib/notifications";
import { useResource } from "@/lib/use-resource";
import { Select } from "@/components/ui/form";
import { PageHeader } from "@/components/page-header";
import {
  Badge,
  Button,
  ButtonLink,
  EmptyState,
  ErrorNote,
  Gutter,
  Panel,
  PanelHead,
} from "@/components/ui/kit";

/**
 * Notifications inbox: one local snapshot of everything that needs you —
 * due reminders, applications gone quiet, failing sources, and agent runs
 * waiting on approval. No outbound call is made here; approving or
 * cancelling a run stays on its owning page (Copilot).
 */
export default function NotificationsPage() {
  const reminders = useResource(() => api.reminders());
  const growth = useResource(() => api.growthOverview());
  const sources = useResource(() => api.pipelineSources());
  const runs = useResource(() => api.runs());
  const [busy, setBusy] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [severity, setSeverity] = useState<"all" | Notice["severity"]>("all");
  const [kind, setKind] = useState("all");

  const notices = buildNotices({
    today: new Date().toISOString().slice(0, 10),
    reminders: reminders.data ?? [],
    staleApplications: growth.data?.staleApplications ?? [],
    sources: sources.data?.sources ?? [],
    runs: runs.data ?? [],
  });

  const visible = useMemo(() => filterNotices(notices, severity, kind), [notices, severity, kind]);

  async function markAllRead() {
    setBusy("all");
    setError(null);
    setNote(null);
    try {
      const reminderIds = notices
        .filter((item) => item.kind === "reminder")
        .map((item) => item.id.replace("reminder:", ""));
      await Promise.all(reminderIds.map((id) => api.patchReminder(id, { status: "sent" })));
      reminders.reload();
      setNote(`Marked ${reminderIds.length} reminder${reminderIds.length === 1 ? "" : "s"} done.`);
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(null);
    }
  }

  async function finishReminder(reminder: Reminder) {
    setBusy(reminder.id);
    setError(null);
    setNote(null);
    try {
      await api.patchReminder(reminder.id, { status: "sent" });
      reminders.reload();
      setNote("Reminder marked done.");
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(null);
    }
  }

  const counts = {
    reminders: notices.filter((item) => item.kind === "reminder").length,
    applications: notices.filter((item) => item.kind === "stale_application").length,
    sources: notices.filter((item) => item.kind === "failing_source").length,
    agent: notices.filter((item) => item.kind === "agent_run").length,
  };

  const tone = (value: Notice["severity"]) =>
    value === "action_required" ? "solid" : value === "warning" ? "line" : "quiet";

  const anyFeedFailed = reminders.error || growth.error || sources.error || runs.error;

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Today · notifications"
        title="Everything that needs you"
        lede="One local snapshot of reminders, quiet applications, failing sources and agent approvals. No outbound call is made here."
      />

      {error ? <ErrorNote title="Notification error" detail={error} /> : null}
      {anyFeedFailed ? (
        <ErrorNote
          title="Some notification feeds did not load"
          detail="The inbox below shows only feeds that answered. Retry in a moment."
        />
      ) : null}
      {note ? (
        <p role="status" className="border border-line px-3 py-2 text-[11.5px] text-ink-2">
          {note}
        </p>
      ) : null}

      <Panel>
        <div className="flex flex-wrap gap-2">
          <Badge tone="quiet">reminders {counts.reminders}</Badge>
          <Badge tone="quiet">applications {counts.applications}</Badge>
          <Badge tone="quiet">sources {counts.sources}</Badge>
          <Badge tone="quiet">agent {counts.agent}</Badge>
        </div>
        <div className="mt-3 flex flex-wrap items-center gap-2 border-t border-line pt-3">
          {(["all", "action_required", "warning", "info"] as const).map((value) => (
            <Button
              key={value}
              variant={severity === value ? "primary" : "quiet"}
              onClick={() => setSeverity(value)}
            >
              {value.replace("_", " ")}
            </Button>
          ))}
          <Select value={kind} onChange={(event) => setKind(event.target.value)} className="w-auto">
            <option value="all">all sources</option>
            {Object.keys(counts).map((value) => (
              <option key={value} value={value}>
                {value.replace("_", " ")}
              </option>
            ))}
          </Select>
          <Button
            variant="outline"
            disabled={busy !== null || counts.reminders === 0}
            onClick={() => void markAllRead()}
          >
            {busy === "all" ? "Marking…" : "Mark all read"}
          </Button>
          <span className="font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
            {visible.length} shown
          </span>
        </div>
      </Panel>

      <Panel>
        <PanelHead label="Inbox" />
        {visible.length === 0 ? (
          <div className="p-4">
            <EmptyState
              title="Nothing needs attention"
              body="You are clear across every local feed."
            />
          </div>
        ) : (
          <div className="divide-y divide-line px-4">
            {visible.map((item) => (
              <div key={item.id} className="flex flex-wrap items-start justify-between gap-3 py-3">
                <div className="min-w-0">
                  <div className="flex flex-wrap items-center gap-2">
                    <Badge tone={tone(item.severity)}>{item.severity.replace("_", " ")}</Badge>
                    <span className="text-[13px] text-ink">{item.title}</span>
                  </div>
                  <p className="mt-1 break-words text-[11.5px] text-ink-2">{item.detail}</p>
                  <p className="mt-1 font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
                    {item.kind.replaceAll("_", " ")}
                    {item.due ? ` · due ${item.due}` : ""}
                  </p>
                </div>
                <div className="flex shrink-0 flex-wrap gap-1.5">
                  <ButtonLink href={item.href} variant="quiet">
                    Open
                  </ButtonLink>
                  {item.kind === "reminder" ? (
                    <Button
                      variant="quiet"
                      disabled={busy !== null}
                      onClick={() => {
                        const reminder = (reminders.data ?? []).find(
                          (row: Reminder) => `reminder:${row.id}` === item.id,
                        );
                        if (reminder) void finishReminder(reminder);
                      }}
                    >
                      Done
                    </Button>
                  ) : null}
                </div>
              </div>
            ))}
          </div>
        )}
      </Panel>

      <Gutter>
        This page reads local records only. Agent runs are shown for review; approving or
        cancelling them stays on the Copilot page.
      </Gutter>
    </div>
  );
}
