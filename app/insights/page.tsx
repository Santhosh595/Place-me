"use client";

import { api, describeError } from "@/lib/api";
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
  Skeleton,
  Stat,
} from "@/components/ui/kit";
import { cn, titleCase } from "@/lib/utils";
import { ActivityHeatmap } from "@/components/ui/activity-heatmap";

const SOURCE_LABELS: Record<string, string> = {
  github: "GitHub",
  leetcode: "LeetCode",
  picoctf: "picoCTF",
  manual: "Manual",
};

const COUNT_LABELS: Record<string, string> = {
  opportunities: "Roles collected",
  active: "Still open",
  skills: "Skills tracked",
  resources: "Resources",
  sources: "Sources",
  needsDate: "Missing a date",
};

export default function InsightsPage() {
  const summary = useResource(() => api.progressSummary());
  const heatmap = useResource(() => api.heatmap("180d"));
  const streaks = useResource(() => api.streaks());
  const verify = useResource(() => api.verify());

  const days = heatmap.data?.days ?? [];
  const totals = summary.data?.totals ?? [];
  const recorded = days.reduce((sum, day) => sum + day.total, 0);
  const best = days.reduce((top, day) => (day.total > top.total ? day : top), { date: "—", total: 0, perSource: [] });

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Grow · insights"
        title={
          <>
            Evidence,
            <br />
            not applause.
          </>
        }
        lede="Activity that was actually recorded, across the sources you connected. Zero is shown as zero; nothing here is projected or filled in."
        aside={
          <div className="flex items-end gap-8 border-l border-line pl-6">
            <div>
              <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
                {heatmap.loading ? "—" : heatmap.data?.activeDays ?? 0}
              </div>
              <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">active days</p>
            </div>
            <div className="hidden sm:block">
              <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-[#39d353]">
                {heatmap.loading ? "—" : recorded}
              </div>
              <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">recorded actions</p>
            </div>
          </div>
        }
      />

      <div className="grid gap-4 lg:grid-cols-12">
        <div className="min-w-0 lg:col-span-8">
          <Panel>
            <PanelHead
              label="Six months of activity"
              action={
                <span className="mono-num text-[10px] text-ink-3">
                  {heatmap.data ? `${heatmap.data.from} → ${heatmap.data.to}` : "—"}
                </span>
              }
            />
            {heatmap.error ? (
              <ErrorNote
                title="The heatmap did not load"
                detail={describeError(heatmap.error)}
                action={<Button onClick={heatmap.reload}>Try again</Button>}
              />
            ) : heatmap.loading ? (
              <div className="p-4">
                <Skeleton className="h-32 w-full" />
              </div>
            ) : days.length === 0 ? (
              <EmptyState
                title="No activity recorded."
                body="The heatmap covers the last six months. With no recorded days there is nothing to draw — this is not a failed request."
              />
            ) : (
              <div className="p-4">
                <p className="sr-only">
                  Activity from {heatmap.data?.from} to {heatmap.data?.to}:{" "}
                  {heatmap.data?.activeDays ?? 0} active days out of {days.length}.
                </p>
                <ActivityHeatmap days={days} />
                <div className="mt-4 flex flex-wrap items-center gap-x-4 gap-y-2 border-t border-line pt-3">
                  <span className="text-[10.5px] text-ink-3">
                    {recorded} recorded actions · best day {best.date === "—" ? "—" : `${best.date} (${best.total})`}
                  </span>
                  <div className="ml-auto flex items-center gap-1.5">
                  <span className="gutter">less</span>
                  {[0, 1, 2, 3, 4].map((level) => (
                    <span
                      key={level}
                      className={cn(
                        "h-[9px] w-[9px] border border-line/60",
                        `heat-${level}`,
                      )}
                    />
                  ))}
                  <span className="gutter">more</span>
                  </div>
                </div>
              </div>
            )}
          </Panel>
        </div>

        <div className="min-w-0 lg:col-span-4">
          <Panel className="h-full">
            <PanelHead label="Streaks by source" />
            {streaks.error ? (
              <ErrorNote
                title="Streaks did not load"
                detail={describeError(streaks.error)}
              />
            ) : streaks.loading ? (
              <div className="flex flex-col gap-2 p-4">
                {[0, 1, 2, 3].map((index) => (
                  <Skeleton key={index} className="h-9" />
                ))}
              </div>
            ) : (streaks.data ?? []).length === 0 ? (
              <EmptyState title="No sources connected." body="Connect a source and its streak appears here." />
            ) : (
              <ul className="divide-y divide-line">
                {(streaks.data ?? []).map((streak) => (
                  <li key={streak.source} className="flex items-center gap-3 px-4 py-3">
                    <div className="min-w-0 flex-1">
                      <p className="truncate text-[12.5px] text-ink-2">
                        {SOURCE_LABELS[streak.source] ?? titleCase(streak.source)}
                      </p>
                      <p className="mt-0.5 font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
                        longest {streak.longest}
                      </p>
                    </div>
                    <span className="mono-num text-[16px] text-ink">{streak.current}</span>
                    <span
                      className={cn(
                        "h-1.5 w-1.5",
                        streak.activeToday ? "bg-accent" : "bg-line-strong",
                      )}
                      aria-label={streak.activeToday ? "active today" : "quiet today"}
                    />
                  </li>
                ))}
              </ul>
            )}
          </Panel>
        </div>
      </div>

      <Reveal delay={0.05}>
        <Panel>
          <PanelHead
            label="What the database holds"
            action={<Badge tone="quiet">{verify.data?.ok ? "consistent" : "needs attention"}</Badge>}
          />
          {verify.error ? (
            <ErrorNote title="The verification report did not load" detail={describeError(verify.error)} />
          ) : verify.loading ? (
            <div className="grid grid-cols-2 gap-px bg-line md:grid-cols-3 lg:grid-cols-6">
              {[0, 1, 2, 3, 4, 5].map((index) => (
                <Skeleton key={index} className="h-24" />
              ))}
            </div>
          ) : (
            <div className="grid grid-cols-2 gap-px bg-line md:grid-cols-3 lg:grid-cols-6">
              {Object.entries(verify.data?.counts ?? {})
                .slice(0, 6)
                .map(([key, value]) => (
                  <div key={key} className="bg-surface px-4 py-5">
                    <Stat value={value} label={COUNT_LABELS[key] ?? titleCase(key)} />
                  </div>
                ))}
            </div>
          )}
          {verify.data && verify.data.problems.length > 0 ? (
            <ul className="divide-y divide-line border-t border-line">
              {verify.data.problems.map((problem) => (
                <li key={problem} className="flex items-start gap-2 px-4 py-2.5">
                  <span className="mt-1.5 h-1 w-1 shrink-0 bg-ink-3" />
                  <span className="text-[11.5px] leading-relaxed text-ink-3">{problem}</span>
                </li>
              ))}
            </ul>
          ) : null}
        </Panel>
      </Reveal>

      {totals.length > 0 ? (
        <div className="grid border-l border-t border-line sm:grid-cols-2 lg:grid-cols-4">
          {totals.map(([label, value]) => (
            <div key={label} className="border-b border-r border-line bg-canvas px-4 py-5">
              <Stat value={value} label={titleCase(label)} />
            </div>
          ))}
        </div>
      ) : null}

      <Gutter>
        The heatmap counts recorded events. A gap means nothing was recorded, not that
        nothing happened.
      </Gutter>
    </div>
  );
}
