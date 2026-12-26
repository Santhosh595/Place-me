"use client";

import { useDeferredValue, useEffect, useMemo, useRef, useState } from "react";
import Link from "next/link";
import {
  ArrowsClockwise,
  ArrowSquareOut,
  MagnifyingGlass,
  X,
} from "@phosphor-icons/react";
import { api, type Opportunity, type PipelineSources } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { PageAssistant } from "@/components/agent/page-assistant";
import { Reveal, Stagger, StaggerItem } from "@/components/motion/primitives";
import {
  Button,
  EmptyState,
  ErrorNote,
  Gutter,
  Panel,
  SkeletonRows,
} from "@/components/ui/kit";
import { cn, titleCase } from "@/lib/utils";

type Filter = "all" | "soon" | "india" | "remote" | "international";
type TypeFilter = "all" | "internship" | "event";

function deadlineLabel(days: number | null): string {
  if (days === null || days === undefined) return "no deadline";
  if (days < 0) return "closed";
  if (days === 0) return "closes today";
  return `${days}d left`;
}

function Row({ item, index }: { item: Opportunity; index: number }) {
  return (
    <div className="group grid grid-cols-[28px_minmax(0,1fr)] items-start gap-x-3 gap-y-2 border-b border-line px-4 py-4 transition-colors last:border-b-0 hover:bg-raise/60 lg:grid-cols-[28px_minmax(0,1fr)_130px_110px_122px]">
      <span className="mono-num pt-[3px] text-[11px] text-ink-3">
        {String(index + 1).padStart(2, "0")}
      </span>

      <div className="min-w-0">
        <Link
          href={`/opportunities/${item.id}`}
          className="block truncate text-[14px] text-ink transition-transform duration-300 group-hover:translate-x-0.5 hover:text-accent"
        >
          {item.title}
        </Link>
        <p className="mt-1 truncate font-mono text-[10px] uppercase tracking-[0.12em] text-ink-3">
          {item.companyNameKnown ? item.companyName : item.organizer}
          {item.type ? ` · ${titleCase(item.type)}` : ""}
        </p>
        {item.skills.length > 0 ? (
          <div className="mt-2 flex flex-wrap gap-1.5 lg:hidden">
            {item.skills.slice(0, 4).map((skill) => (
              <span
                key={skill}
                className="border border-line px-1.5 py-0.5 font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3"
              >
                {skill}
              </span>
            ))}
          </div>
        ) : null}
      </div>

      <div className="col-start-2 flex flex-wrap items-center gap-x-3 gap-y-1 lg:contents">
        <span className="truncate text-[12px] text-ink-2 lg:col-start-auto lg:pt-[3px]">
          {item.country
            ? `${item.country}${item.remote ? " · Remote" : ""}`
            : item.remote
              ? "Remote"
              : item.location ?? "—"}
          <span className="ml-1.5 font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3">
            {item.bucket === "home" ? "India" : item.bucket === "remote" ? "Remote" : "International"}
          </span>
        </span>

        <span className="font-mono text-[10px] uppercase tracking-[0.12em] text-ink-3 lg:col-start-auto lg:pt-[4px]">
          {item.source}
        </span>

        <span className="ml-auto flex items-center gap-2 lg:col-start-auto lg:ml-0 lg:justify-end lg:pt-[3px]">
          <span
            className={cn(
              "mono-num text-[11.5px]",
              item.daysLeft !== null && item.daysLeft <= 3 ? "text-ink" : "text-ink-2",
            )}
          >
            {deadlineLabel(item.daysLeft)}
          </span>
          <a
            href={item.url}
            target="_blank"
            rel="noreferrer"
            aria-label={`Open the original posting for ${item.title}`}
            className="grid h-5 w-5 shrink-0 place-items-center border border-line text-ink-3 transition-colors hover:border-accent hover:text-ink"
          >
            <ArrowSquareOut size={10} weight="bold" aria-hidden />
          </a>
        </span>
      </div>
    </div>
  );
}

export default function OpportunitiesPage() {
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<Filter>("all");
  const [typeFilter, setTypeFilter] = useState<TypeFilter>("all");
  const [visible, setVisible] = useState(30);
  const deferred = useDeferredValue(query);
  const searchRef = useRef<HTMLInputElement>(null);
  const resources = useResource(() => api.allOpportunities());
  const pipeline = useResource(() => api.pipelineSources());
  const [syncing, setSyncing] = useState(false);
  const [syncNote, setSyncNote] = useState<string | null>(null);
  const [syncError, setSyncError] = useState<string | null>(null);
  const [syncProgress, setSyncProgress] = useState<{
    done: number;
    total: number;
    label: string;
  } | null>(null);
  const syncRun = useRef(0);

  useEffect(() => {
    return () => {
      syncRun.current += 1;
    };
  }, []);

  async function startSync() {
    if (syncing) return;
    const run = ++syncRun.current;
    setSyncing(true);
    setSyncError(null);
    setSyncNote(null);
    setSyncProgress(null);

    try {
      const current: PipelineSources = pipeline.data ?? (await api.pipelineSources());
      const quickStart =
        current.counters.total === 0 || current.counters.enabled === 0;
      const before = new Map(
        current.sources.map((source) => [source.id, source.lastRunAt] as const),
      );
      const result = quickStart ? await api.quickStart() : await api.syncAll();

      if (result.sources === 0) {
        setSyncNote("No enabled sources. Add or enable a connector, then sync again.");
        setSyncing(false);
        return;
      }

      setSyncProgress({
        done: 0,
        total: result.sources,
        label: quickStart ? "Setting up the public feeds" : "Queueing the enabled sources",
      });

      // The worker drains the queue sequentially (~15s/source), so a
      // 22-source sync-all takes ~6 minutes here. The old 3-minute cap
      // expired mid-sync and reported a working sync as failed.
      const deadline = Date.now() + 600_000;
      let lastDone = 0;
      while (Date.now() < deadline && run === syncRun.current) {
        await new Promise((resolve) => setTimeout(resolve, 1_200));
        if (run !== syncRun.current) return;

        const next = await api.pipelineSources();
        if (run !== syncRun.current) return;

        const finished = (source: PipelineSources["sources"][number]) => {
          if (!before.has(source.id)) return source.lastRunAt !== null;
          return source.lastRunAt !== null && source.lastRunAt !== before.get(source.id);
        };
        const done = next.sources.filter(finished).length;
        const running = next.sources.find(
          (source) => source.enabled && !finished(source),
        );
        setSyncProgress({
          done,
          total: result.sources,
          label: running ? running.name : "Finishing",
        });

        if (done > lastDone) {
          lastDone = done;
          resources.reload();
        }

        if (done >= result.sources) {
          const failed = next.sources.filter(
            (source) => finished(source) && source.lastError,
          ).length;
          pipeline.reload();
          resources.reload();
          setSyncNote(
            failed > 0
              ? `Sync finished: ${done} sources answered, ${failed} failed. Open Sources for the exact error.`
              : `Sync finished: ${done} sources answered. New rows are in the feed.`,
          );
          setSyncing(false);
          setSyncProgress(null);
          return;
        }
      }

      if (run === syncRun.current) {
        setSyncError(
          "The sync is taking longer than 10 minutes. It may still be running; check Sources for live health.",
        );
        setSyncing(false);
        setSyncProgress(null);
      }
    } catch (cause) {
      if (run !== syncRun.current) return;
      setSyncError(cause instanceof Error ? cause.message : String(cause));
      setSyncing(false);
      setSyncProgress(null);
    }
  }

  useEffect(() => {
    function onKey(event: globalThis.KeyboardEvent) {
      const tag = (document.activeElement?.tagName ?? "").toLowerCase();
      const typing = tag === "input" || tag === "textarea" || tag === "select";
      if (event.key === "/" && !typing && !event.metaKey && !event.ctrlKey) {
        event.preventDefault();
        searchRef.current?.focus();
      }
      if (event.key === "Escape" && document.activeElement === searchRef.current) {
        setQuery("");
        setVisible(30);
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const rows = useMemo(() => resources.data ?? [], [resources.data]);
  const filtered = useMemo(() => {
    const term = deferred.trim().toLowerCase();
    return rows
      .filter((item) => {
        if (typeFilter !== "all" && item.type !== typeFilter) return false;
        if (filter === "soon" && !(item.daysLeft !== null && item.daysLeft <= 7)) return false;
        // The API emits region-relative buckets (home/remote/elsewhere);
        // the India/International tabs are the legacy spellings for the
        // home region (India) and everywhere else. Comparing the tab id
        // straight to the wire value matched nothing under either tab.
        if (filter === "india" && item.bucket !== "home") return false;
        if (filter === "international" && item.bucket !== "elsewhere") return false;
        if (filter === "remote" && item.bucket !== "remote") return false;
        if (!term) return true;
        return [item.title, item.organizer, item.companyName, item.location ?? "", ...item.skills]
          .join(" ")
          .toLowerCase()
          .includes(term);
      })
      .sort((a, b) => {
        if (a.daysLeft === null && b.daysLeft === null) return 0;
        if (a.daysLeft === null) return 1;
        if (b.daysLeft === null) return -1;
        return a.daysLeft - b.daysLeft;
      });
  }, [rows, deferred, filter, typeFilter]);

  // Same counter the Sources page shows as "ENABLED" (pipelineSources),
  // not the distinct sources in the listed rows — that read 6 vs 22 here.
  const enabledSources = pipeline.data?.counters.enabled;
  const typeCounts = useMemo(() => {
    const counts = new Map<string, number>();
    for (const item of rows) {
      const key = item.type ?? "other";
      counts.set(key, (counts.get(key) ?? 0) + 1);
    }
    return counts;
  }, [rows]);
  const undated = useMemo(() => rows.filter((item) => item.daysLeft === null).length, [rows]);
  const filterCounts = useMemo(() => {
    const counts: Record<Filter, number> = {
      all: rows.length,
      soon: rows.filter((item) => item.daysLeft !== null && item.daysLeft <= 7).length,
      india: rows.filter((item) => item.bucket === "home").length,
      remote: rows.filter((item) => item.bucket === "remote").length,
      international: rows.filter((item) => item.bucket === "elsewhere").length,
    };
    return counts;
  }, [rows]);
  const shown = filtered.slice(0, visible);
  const noSources = (pipeline.data?.counters.total ?? 0) === 0;
  const noEnabled = (pipeline.data?.counters.enabled ?? 0) === 0;
  const syncPercent =
    syncProgress && syncProgress.total > 0
      ? Math.round((syncProgress.done / syncProgress.total) * 100)
      : 0;
  const assistantContext = [
    `${rows.length} opportunities listed; ${filtered.length} match the current filters.`,
    ...filtered.slice(0, 50).map((item) => {
      const company = item.companyNameKnown ? item.companyName : item.organizer;
      const place = item.remote ? "remote" : item.location ?? "place not listed";
      return `- ${item.title} at ${company}: ${titleCase(item.type ?? "other")}; ${deadlineLabel(item.daysLeft)}; ${place}; source ${item.source}`;
    }),
    filtered.length > 50 ? `Only the first 50 of ${filtered.length} matches are included.` : "",
  ]
    .filter(Boolean)
    .join("\n")
    .slice(0, 12000);

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Find · opportunities"
        title={
          <>
            Everything open,
            <br />
            nearest first.
          </>
        }
        lede="Internships, roles and competitions collected by the local connectors. Sort order is time to deadline, because that is the only ordering that costs you something to ignore."
        aside={
          <div className="flex items-end gap-8 border-l border-line pl-6">
            <div>
              <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
                {resources.loading ? "—" : rows.length}
              </div>
              <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
                listed
              </p>
            </div>
            <div className="hidden sm:block">
              <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
                {pipeline.loading || enabledSources === undefined ? "—" : enabledSources}
              </div>
              <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
                enabled sources
              </p>
            </div>
          </div>
        }
      />

      <Reveal>
        <div className="flex flex-col gap-3 border border-line bg-surface/70 p-3 md:flex-row md:items-center">
          <label className="relative flex min-w-0 flex-1 items-center">
            <MagnifyingGlass size={15} className="absolute left-3 text-ink-3" aria-hidden />
            <span className="sr-only">Search opportunities</span>
            <input
              ref={searchRef}
              value={query}
              onChange={(event) => {
                setQuery(event.target.value);
                setVisible(30);
              }}
              placeholder="Search title, company, skill…"
              aria-keyshortcuts="/"
              className="h-10 w-full border border-line bg-canvas pl-9 pr-9 text-[13px] text-ink placeholder:text-ink-3 focus:border-accent focus:outline-none"
            />
            {query ? (
              <button
                type="button"
                onClick={() => setQuery("")}
                aria-label="Clear search"
                className="absolute right-2 grid h-6 w-6 place-items-center text-ink-3 hover:text-ink"
              >
                <X size={13} weight="bold" />
              </button>
            ) : null}
          </label>

          <div className="flex flex-wrap items-center gap-1.5">
            <div className="flex flex-wrap items-center gap-1" role="group" aria-label="Opportunity type">
              {(
                [
                  ["all", "All"],
                  ["internship", "Internships"],
                  ["event", "Hackathons"],
                ] as [TypeFilter, string][]
              ).map(([id, label]) => (
                <button
                  key={id}
                  type="button"
                  onClick={() => {
                    setTypeFilter(id);
                    setVisible(30);
                  }}
                  aria-pressed={typeFilter === id}
                  aria-label={`${label}${id !== "all" ? `, ${typeCounts.get(id) ?? 0}` : ""}`}
                  className={cn(
                    "h-10 border px-3 font-mono text-[10px] uppercase tracking-[0.12em] transition-colors",
                    typeFilter === id
                      ? "border-accent bg-accent text-accent-ink"
                      : "border-line text-ink-2 hover:border-line-strong hover:text-ink",
                  )}
                >
                  {label}
                  {id !== "all" ? <span className="ml-1.5 opacity-60">{typeCounts.get(id) ?? 0}</span> : null}
                </button>
              ))}
              <Link
                href="/perks"
                className="inline-flex h-10 items-center border border-line px-3 font-mono text-[10px] uppercase tracking-[0.12em] text-ink-2 transition-colors hover:border-line-strong hover:text-ink"
              >
                Perks
              </Link>
            </div>
            <span className="hidden h-5 w-px bg-line sm:block" aria-hidden />
            <div className="flex flex-wrap items-center gap-1" role="group" aria-label="Time and place filters">
              {(
                [
                  ["all", "All places"],
                  ["soon", "≤ 7d"],
                  ["india", "India"],
                  ["remote", "Remote"],
                  ["international", "International"],
                ] as [Filter, string][]
              ).map(([id, label]) => (
                <button
                  key={id}
                  type="button"
                  onClick={() => {
                    setFilter(id);
                    setVisible(30);
                  }}
                  aria-pressed={filter === id}
                  aria-label={`${label}, ${filterCounts[id]} opportunities`}
                  className={cn(
                    "h-10 border px-2.5 font-mono text-[10px] uppercase tracking-[0.12em] transition-colors",
                    filter === id
                      ? "border-accent bg-accent text-accent-ink"
                      : "border-line text-ink-2 hover:border-line-strong hover:text-ink",
                  )}
                >
                  {label}
                  <span className="ml-1.5 opacity-60">{filterCounts[id]}</span>
                </button>
              ))}
            </div>
          </div>

          <span className="flex shrink-0 items-center gap-3 px-2">
            <Button
              onClick={startSync}
              disabled={syncing}
              variant={noSources || noEnabled ? "primary" : "outline"}
              aria-live="polite"
            >
              <ArrowsClockwise
                size={13}
                weight="bold"
                className={syncing ? "animate-spin" : ""}
                aria-hidden
              />
              {syncing
                ? "Syncing…"
                : noSources || noEnabled
                  ? "Set up & sync"
                  : "Sync now"}
            </Button>
            <span className="hidden font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3 lg:inline">
              <kbd className="border border-line px-1 py-0.5">/</kbd> to search
            </span>
            <span
              role="status"
              aria-live="polite"
              className="mono-num text-[11px] text-ink-3"
            >
              {resources.loading ? "—" : `${filtered.length} shown`}
            </span>
          </span>
        </div>
      </Reveal>

      {syncing && syncProgress ? (
        <div
          className="border border-accent/40 bg-accent/5 px-4 py-3"
          role="status"
          aria-live="polite"
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="flex items-center gap-2 text-[12px] text-ink">
              <ArrowsClockwise size={13} weight="bold" className="animate-spin" aria-hidden />
              Syncing {syncProgress.done} of {syncProgress.total} sources
              <span className="font-mono text-[10px] uppercase tracking-[0.12em] text-ink-3">
                {syncProgress.label}
              </span>
            </span>
            <span className="mono-num text-[11px] text-ink-2">{syncPercent}%</span>
          </div>
          <div
            className="mt-2 h-1 overflow-hidden bg-line"
            role="progressbar"
            aria-valuemin={0}
            aria-valuemax={syncProgress.total}
            aria-valuenow={syncProgress.done}
          >
            <div
              className="h-full bg-accent transition-[width] duration-500"
              style={{ width: `${syncPercent}%` }}
            />
          </div>
          <p className="mt-2 text-[11.5px] text-ink-3">
            Rows appear as each connector finishes. You can keep using the page.
          </p>
        </div>
      ) : syncError ? (
        <ErrorNote
          title="The sync did not finish"
          detail={syncError}
          action={<Button onClick={startSync}>Try again</Button>}
        />
      ) : syncNote ? (
        <div className="border border-line bg-surface/70 px-4 py-3 text-[12px] text-ink-2">
          {syncNote}
        </div>
      ) : null}

      <Panel>
        <div className="hidden grid-cols-[28px_minmax(0,1fr)_130px_110px_122px] gap-x-3 border-b border-line px-4 py-2.5 lg:grid">
          {["#", "Role", "Place", "Source", "Closes"].map((label, index) => (
            <span
              key={label}
              className={cn("gutter", index === 4 && "text-right")}
            >
              {label}
            </span>
          ))}
        </div>

        {resources.loading ? (
          <SkeletonRows rows={8} />
        ) : resources.error ? (
          <ErrorNote
            title="The feed did not answer"
            detail={`${resources.error.status ? `HTTP ${resources.error.status} · ` : ""}${resources.error.message}`}
            action={<Button onClick={resources.reload}>Try again</Button>}
          />
        ) : rows.length === 0 ? (
          <EmptyState
            title={noSources ? "No sources yet." : "No opportunities yet."}
            body={
              noSources
                ? "Place Me has no connectors configured. Set up the public student feeds and fetch them now — no keys needed."
                : noEnabled
                  ? "Every connector is switched off. Turn one on and sync, or set up the public feeds again."
                  : "The connectors have not reported anything yet. Sync now and this list fills as each source finishes."
            }
            action={
              <div className="flex flex-col items-center gap-3">
                <Button
                  onClick={startSync}
                  disabled={syncing}
                  variant="primary"
                >
                  <ArrowsClockwise
                    size={13}
                    weight="bold"
                    className={syncing ? "animate-spin" : ""}
                    aria-hidden
                  />
                  {syncing
                    ? "Syncing…"
                    : noSources || noEnabled
                      ? "Set up public sources & sync"
                      : "Sync all sources"}
                </Button>
                <Link
                  href="/sources"
                  className="font-mono text-[10px] uppercase tracking-[0.12em] text-ink-3 underline-offset-4 hover:text-ink hover:underline"
                >
                  Or choose sources manually
                </Link>
              </div>
            }
          />
        ) : filtered.length === 0 ? (
          <EmptyState
            title="Nothing matches that."
            body="The filter is narrower than the feed. Clear the search or widen it to closing-soon and remote."
            action={
              <Button
                onClick={() => {
                  setQuery("");
                  setFilter("all");
                  setTypeFilter("all");
                }}
              >
                Clear filters
              </Button>
            }
          />
        ) : (
          <>
            <Stagger key={`${filter}:${deferred}`} step={0.025}>
              {shown.map((item, index) => (
                <StaggerItem key={item.id} y={6}>
                  <Row item={item} index={index} />
                </StaggerItem>
              ))}
            </Stagger>
            {filtered.length > shown.length ? (
              <div className="flex items-center justify-between gap-4 border-t border-line px-4 py-3">
                <span className="mono-num text-[11px] text-ink-3">
                  {shown.length} of {filtered.length}
                </span>
                <Button onClick={() => setVisible((n) => n + 50)}>
                  Show 50 more
                </Button>
              </div>
            ) : null}
          </>
        )}
      </Panel>

      <div className="flex flex-wrap items-center gap-2">
        <Gutter>
          {rows.length === 0
            ? "Deadlines come from the source, not the browser."
            : undated === 0
              ? "Every listed role has a published deadline."
              : `${undated} of ${rows.length} roles have no published deadline and are listed last.`}
        </Gutter>
      </div>

      <PageAssistant
        page="opportunities"
        label="Opportunities"
        context={assistantContext}
        suggestions={[
          "Which roles close soonest?",
          "What should I apply to first?",
          "Summarize the remote roles.",
        ]}
      />
    </div>
  );
}
