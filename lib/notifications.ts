import type {
  AgentRun,
  GrowthStaleApplication,
  PipelineSource,
  Reminder,
} from "@/lib/api";

/**
 * The Notifications snapshot builder.
 *
 * Ported from Carrier OS final, minus its Gmail-proposal and saved-search
 * kinds (Place Me has neither Gmail nor saved searches — inventing notices
 * for feeds that do not exist would be exactly the fake-data pattern this
 * app refuses). Everything here derives from records already in the local
 * database: reminders, stale applications, failing sources, agent runs
 * waiting on approval.
 */

export type Notice = {
  id: string;
  kind: string;
  severity: "info" | "warning" | "action_required";
  title: string;
  detail: string;
  href: string;
  due?: string | null;
};

export type NoticeInput = {
  today: string;
  reminders: Reminder[];
  staleApplications: GrowthStaleApplication[];
  sources: PipelineSource[];
  runs: AgentRun[];
};

export function buildNotices(input: NoticeInput): Notice[] {
  const items: Notice[] = [];

  for (const reminder of input.reminders) {
    if (reminder.status !== "queued") continue;
    const due = reminder.dueAt?.slice(0, 10) ?? null;
    const isDue = due !== null && due <= input.today;
    items.push({
      id: `reminder:${reminder.id}`,
      kind: "reminder",
      severity: isDue ? "action_required" : "info",
      title: `Reminder · ${reminder.targetType.replaceAll("_", " ")}`,
      detail: `Due ${reminder.dueAt?.replace("T", " ").slice(0, 16) ?? "unknown"}`,
      href: "/calendar",
      due,
    });
  }

  for (const stale of input.staleApplications) {
    items.push({
      id: `stale:${stale.id}`,
      kind: "stale_application",
      severity: stale.ageDays >= 14 ? "warning" : "info",
      title: `No reply from ${stale.company}`,
      detail: `${stale.role} · ${stale.ageDays} days old · suggested ${stale.nextStepAt ?? "no next step set"}`,
      href: "/applications",
      due: stale.nextStepAt,
    });
  }

  for (const source of input.sources) {
    if (source.health !== "failing") continue;
    items.push({
      id: `source:${source.id}`,
      kind: "failing_source",
      severity: "warning",
      title: `Source failing · ${source.name}`,
      detail:
        source.lastError?.split("\n")[0]?.trim() ||
        `${source.consecutiveFailures} consecutive failures`,
      href: "/sources",
    });
  }

  for (const run of input.runs) {
    if (run.status !== "waiting" && run.status !== "running") continue;
    items.push({
      id: `agent:${run.id}`,
      kind: "agent_run",
      severity: run.status === "waiting" ? "action_required" : "info",
      title: `Copilot ${run.status} · ${run.kind ?? "run"}`,
      detail: run.error || "Open Copilot to review the run.",
      href: "/copilot",
    });
  }

  const rank = { action_required: 0, warning: 1, info: 2 };
  return items.sort((a, b) => rank[a.severity] - rank[b.severity]);
}

export function filterNotices(
  notices: Notice[],
  severity: "all" | Notice["severity"],
  kind: string,
): Notice[] {
  return notices.filter(
    (item) =>
      (severity === "all" || item.severity === severity) &&
      (kind === "all" || item.kind === kind),
  );
}
