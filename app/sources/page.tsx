"use client";

import { useState } from "react";
import { ArrowsClockwise, FileArrowUp, Lifebuoy, PencilSimple, Plus } from "@phosphor-icons/react";
import {
  api,
  describeError,
  type ImportReport,
  type PipelineSource,
  type SourceKind,
  type SyncAllResult,
} from "@/lib/api";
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
import { Field, FormError, FormNotice, Input, Select, Textarea } from "@/components/ui/form";
import { cn } from "@/lib/utils";

function healthTone(health: string): "solid" | "line" | "quiet" {
  if (health === "failing") return "solid";
  if (health === "ok") return "line";
  return "quiet";
}

function when(value: string | null): string {
  if (!value) return "never";
  return value.replace("T", " ").replace(/\.\d+Z?$/, "Z").slice(0, 16);
}

function SourceForm({
  kinds,
  onCreated,
  onCancel,
}: {
  kinds: SourceKind[];
  onCreated: () => void;
  onCancel: () => void;
}) {
  const [kindId, setKindId] = useState(kinds[0]?.id ?? "");
  const [name, setName] = useState("");
  const [schedule, setSchedule] = useState("");
  const [config, setConfig] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const kind = kinds.find((item) => item.id === kindId);

  async function submit(event: React.FormEvent) {
    event.preventDefault();
    if (busy) return;
    if (!kind) {
      setError("Choose a connector.");
      return;
    }
    const missing = kind.configFields.find(
      (field) => !field.secret && !config[field.key]?.trim(),
    );
    if (missing) {
      setError(`${missing.label} is required for a ${kind.label} source.`);
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const clean = Object.fromEntries(
        Object.entries(config)
          .map(([key, value]) => [key, value.trim()])
          .filter(([, value]) => value.length > 0),
      );
      await api.createSource({
        kind: kind.id,
        name: name.trim() || undefined,
        schedule: schedule.trim() || undefined,
        config: clean,
        enabled: true,
      });
      onCreated();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Panel>
      <PanelHead label="Add a connector" action={<Button variant="quiet" onClick={onCancel}>Close</Button>} />
      <form onSubmit={submit} className="flex flex-col gap-4 p-4 md:p-5">
        <div className="grid gap-3 sm:grid-cols-2">
          <Field label="Connector">
            <Select
              value={kindId}
              onChange={(event) => {
                setKindId(event.target.value);
                setConfig({});
              }}
            >
              {kinds.map((item) => (
                <option key={item.id} value={item.id}>{item.label}</option>
              ))}
            </Select>
          </Field>
          <Field label="Name" hint="Optional. Defaults to the connector label.">
            <Input value={name} onChange={(event) => setName(event.target.value)} placeholder="My campus feed" />
          </Field>
        </div>
        {kind ? (
          <p className="text-[11.5px] leading-relaxed text-ink-2">
            {kind.blurb}
            {kind.needsAuth ? " This connector needs credentials you supply." : ""}
          </p>
        ) : null}
        {kind && kind.configFields.length > 0 ? (
          <div className="grid gap-3 sm:grid-cols-2">
            {kind.configFields.map((field) => (
              <Field
                key={field.key}
                label={field.label}
                hint={field.secret ? "Stored locally; never echoed back." : undefined}
              >
                <Input
                  type={field.secret ? "password" : "text"}
                  value={config[field.key] ?? ""}
                  onChange={(event) =>
                    setConfig((current) => ({ ...current, [field.key]: event.target.value }))
                  }
                  placeholder={field.placeholder}
                  autoComplete="off"
                />
              </Field>
            ))}
          </div>
        ) : null}
        <Field label="Schedule" hint="Cron expression. Blank uses the build's default twice-daily schedule.">
          <Input value={schedule} onChange={(event) => setSchedule(event.target.value)} placeholder="0 12 * * *" />
        </Field>
        {error ? <FormError>{error}</FormError> : null}
        <div className="flex flex-wrap items-center gap-2">
          <Button type="submit" variant="primary" disabled={busy}>
            {busy ? "Adding…" : "Add source"}
          </Button>
          <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
            enqueues nothing until you sync
          </span>
        </div>
      </form>
    </Panel>
  );
}



const FALLBACK_BY_KIND: Record<string, string[]> = {
  devfolio: ["devpost", "unstop"],
  internshala: ["simplifyjobs", "unstop"],
  mlh: ["devpost"],
  devpost: ["unstop"],
  unstop: ["devpost"],
  ctftime: ["devpost"],
  simplifyjobs: ["unstop"],
  remotive: ["arbeitnow", "remoteok", "simplifyjobs"],
  arbeitnow: ["remotive", "remoteok", "simplifyjobs"],
  remoteok: ["remotive", "arbeitnow", "simplifyjobs"],
  jobicy: ["himalayas", "workingnomads", "remotive"],
  himalayas: ["jobicy", "workingnomads", "remotive"],
  workingnomads: ["jobicy", "himalayas", "remotive"],
  studentperks: ["resourify"],
  resourify: ["studentperks"],
};

function FailedSourcesPanel({
  sources,
  onChanged,
}: {
  sources: PipelineSource[];
  onChanged: () => void;
}) {
  const failed = sources
    .filter((source) => source.health === "failing" || source.consecutiveFailures > 0)
    .sort((a, b) => b.consecutiveFailures - a.consecutiveFailures);
  const [openId, setOpenId] = useState<string | null>(null);
  const [url, setUrl] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);

  async function addFallback(source: PipelineSource) {
    if (!/^https?:\/\//i.test(url.trim())) {
      setError("A fallback feed needs an http(s) URL.");
      return;
    }
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      await api.createSource({
        kind: "rss",
        name: `Fallback · ${source.name}`,
        schedule: source.schedule,
        config: { url: url.trim() },
        enabled: true,
      });
      setNote(`Fallback feed added for ${source.name}. Sync it when you are ready.`);
      setUrl("");
      setOpenId(null);
      onChanged();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  if (failed.length === 0) return null;

  const healthy = sources.filter((source) => source.health === "ok" && source.enabled);

  return (
    <Reveal>
      <Panel>
        <PanelHead
          label="Failed sources"
          action={<Badge tone="solid">{failed.length} need attention</Badge>}
        />
        <div className="border-b border-line px-4 py-2.5">
          <p className="text-[11px] leading-relaxed text-ink-2">
            Ordered by consecutive failures. A fallback is an additional RSS source you point at a mirror or federation feed; nothing is guessed and no fake row is inserted.
          </p>
        </div>
        <ul className="divide-y divide-line">
          {failed.map((source) => {
            const fallbackKinds = FALLBACK_BY_KIND[source.type] ?? [];
            const coveredBy = healthy.filter((candidate) => fallbackKinds.includes(candidate.type));
            const repairing = openId === source.id;
            return (
              <li key={source.id} className="px-4 py-3">
                <div className="flex flex-wrap items-start gap-3">
                  <span className="mono-num w-8 shrink-0 text-[14px] text-ink">{source.consecutiveFailures}</span>
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <p className="text-[12.5px] text-ink">{source.name}</p>
                      <Badge tone="solid">failing</Badge>
                      {coveredBy.length > 0 ? <Badge tone="quiet" className="max-w-full normal-case tracking-[0.06em] whitespace-normal">covered by {coveredBy.map((item) => item.name).join(", ")}</Badge> : <Badge tone="line">no live fallback</Badge>}
                    </div>
                    {source.lastError ? <p className="mt-1 max-w-[80ch] text-[10.5px] leading-relaxed text-ink-2">{source.lastError}</p> : null}
                  </div>
                  <div className="flex shrink-0 gap-1.5">
                    <Button variant="quiet" onClick={() => { setOpenId(repairing ? null : source.id); setUrl(""); setError(null); setNote(null); }}>
                      <Lifebuoy size={11} weight="bold" aria-hidden />
                      {repairing ? "Close" : "Add fallback"}
                    </Button>
                    <Button variant="quiet" onClick={() => void api.patchSource(source.id, { enabled: false }).then(onChanged).catch((cause) => setError(describeError(cause instanceof Error ? cause : new Error(String(cause)))))}>
                      Disable
                    </Button>
                  </div>
                </div>
                {repairing ? (
                  <form onSubmit={(event) => { event.preventDefault(); void addFallback(source); }} className="mt-3 flex flex-col gap-2 border-t border-line pt-3 sm:flex-row sm:items-end">
                    <Field label="Fallback RSS URL" className="min-w-0 flex-1" hint="Only add a feed you have checked. It will be stored as a separate enabled source.">
                      <Input value={url} onChange={(event) => setUrl(event.target.value)} placeholder="https://…/feed.xml" />
                    </Field>
                    <Button type="submit" variant="primary" disabled={busy}>{busy ? "Adding…" : "Add fallback feed"}</Button>
                  </form>
                ) : null}
              </li>
            );
          })}
        </ul>
        {note ? <div className="border-t border-line p-3"><FormNotice>{note}</FormNotice></div> : null}
        {error ? <div className="border-t border-line p-3"><FormError>{error}</FormError></div> : null}
      </Panel>
    </Reveal>
  );
}

function ScheduleEditor({ source, onChanged }: { source: PipelineSource; onChanged: () => void }) {
  const [editing, setEditing] = useState(false);
  const [schedule, setSchedule] = useState(source.schedule);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function save() {
    if (!schedule.trim()) {
      setError("A schedule is required. Cron syntax, e.g. 0 12 * * *.");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await api.patchSource(source.id, { schedule: schedule.trim() });
      setEditing(false);
      onChanged();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="mt-2 border-t border-line pt-2">
      <div className="flex flex-wrap items-center gap-2">
        <span className="font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">schedule</span>
        {editing ? (
          <>
            <Input value={schedule} onChange={(event) => setSchedule(event.target.value)} className="h-7 max-w-48 text-[11px]" />
            <Button variant="quiet" onClick={() => void save()} disabled={busy}>{busy ? "Saving…" : "Save"}</Button>
            <Button variant="quiet" onClick={() => { setEditing(false); setSchedule(source.schedule); }}>Cancel</Button>
          </>
        ) : (
          <>
            <code className="font-mono text-[10.5px] text-ink-2">{source.schedule}</code>
            <Button variant="quiet" onClick={() => setEditing(true)} aria-label={`Edit schedule for ${source.name}`}>
              <PencilSimple size={11} weight="bold" />
              Edit
            </Button>
          </>
        )}
      </div>
      {error ? <p role="alert" className="mt-1 text-[10.5px] text-ink-2">{error}</p> : null}
      <p className="mt-1 text-[10px] leading-relaxed text-ink-3">
        Connection credentials are write-only on this build: the API does not return stored config, so editing them here would risk wiping values it cannot show.
      </p>
    </div>
  );
}

function ImportPanel({ onImported }: { onImported: () => void }) {
  const [format, setFormat] = useState<"csv" | "json">("csv");
  const [body, setBody] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [report, setReport] = useState<ImportReport | null>(null);

  async function submit(event: React.FormEvent) {
    event.preventDefault();
    if (!body.trim()) {
      setError("Paste CSV or JSON first.");
      return;
    }
    setBusy(true);
    setError(null);
    setReport(null);
    try {
      const result = await api.importOpportunities(body, format);
      setReport(result);
      onImported();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Panel>
      <PanelHead label="Manual import" action={<span className="mono-num text-[10px] text-ink-3">CSV / JSON</span>} />
      <form onSubmit={submit} className="flex flex-col gap-3 p-4">
        <div className="grid gap-3 sm:grid-cols-[1fr_10rem]">
          <Field label="Paste rows" hint="Imported rows go through the same pipeline as scraped ones: scored, tagged and trust-checked.">
            <Textarea
              value={body}
              onChange={(event) => setBody(event.target.value)}
              className="min-h-32 font-mono text-[10.5px]"
              placeholder={format === "csv" ? "title,url,deadline,organizer\n..." : '[{"title":"...","url":"..."}]'}
            />
          </Field>
          <div className="flex flex-col gap-3">
            <Field label="Format">
              <Select value={format} onChange={(event) => setFormat(event.target.value as "csv" | "json")}>
                <option value="csv">CSV</option>
                <option value="json">JSON</option>
              </Select>
            </Field>
            <Button type="submit" variant="primary" disabled={busy}>
              <FileArrowUp size={11} weight="bold" aria-hidden />
              {busy ? "Importing…" : "Import"}
            </Button>
          </div>
        </div>
        {error ? <FormError>{error}</FormError> : null}
        {report ? (
          <FormNotice>
            Imported {report.accepted} row(s).
            {report.rejected.length > 0 ? ` ${report.rejected.length} rejected: ${report.rejected.slice(0, 3).map((row) => `row ${row.row}: ${row.reason}`).join("; ")}` : " No rows were rejected."}
          </FormNotice>
        ) : null}
      </form>
    </Panel>
  );
}

export default function SourcesPage() {
  const pipeline = useResource(() => api.pipelineSources());
  const kinds = useResource(() => api.sourceKinds());
  const [adding, setAdding] = useState(false);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [syncing, setSyncing] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [syncResult, setSyncResult] = useState<SyncAllResult | null>(null);

  const counters = pipeline.data?.counters;
  const sources = pipeline.data?.sources ?? [];

  async function syncAll() {
    setSyncing(true);
    setError(null);
    setNote(null);
    try {
      const result = await api.syncAll();
      setSyncResult(result);
      pipeline.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setSyncing(false);
    }
  }

  async function quickStart() {
    setSyncing(true);
    setError(null);
    setNote(null);
    try {
      const result = await api.quickStart();
      setSyncResult(result);
      setNote(
        `Set up ${result.created} public source${result.created === 1 ? "" : "s"}` +
          (result.reenabled > 0 ? ` and re-enabled ${result.reenabled}` : "") +
          `. ${result.queued} sync${result.queued === 1 ? "" : "s"} queued.`,
      );
      pipeline.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setSyncing(false);
    }
  }

  async function syncOne(id: string, name: string) {
    setBusyId(id);
    setError(null);
    setNote(null);
    try {
      await api.syncSource(id);
      setNote(`${name} queued. The worker writes rows when the fetch finishes.`);
      pipeline.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusyId(null);
    }
  }

  async function removeSource(id: string, name: string) {
    if (!window.confirm(`Remove source "${name}"? It will stop appearing here and in sync-all. Already-fetched opportunities stay.`)) return;
    setBusyId(id);
    setError(null);
    setNote(null);
    try {
      await api.deleteSource(id);
      setNote(`Removed ${name}.`);
      pipeline.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusyId(null);
    }
  }

  async function toggle(id: string, enabled: boolean, name: string) {
    setBusyId(id);
    setError(null);
    setNote(null);
    try {
      await api.patchSource(id, { enabled: !enabled });
      setNote(`${name} ${enabled ? "disabled" : "enabled"}.`);
      pipeline.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusyId(null);
    }
  }

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="System · sources"
        title={
          <>
            Where the
            <br />
            rows come from.
          </>
        }
        lede="Every connector, its real last success, its next scheduled run and how many rows it has actually written. A disabled source has no next run."
        aside={
          <div className="flex items-end gap-8 border-l border-line pl-6">
            <div>
              <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
                {pipeline.loading ? "—" : counters?.enabled ?? 0}
              </div>
              <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
                enabled
              </p>
            </div>
            <div className="hidden sm:block">
              <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
                {pipeline.loading ? "—" : counters?.collected ?? 0}
              </div>
              <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
                rows collected
              </p>
            </div>
          </div>
        }
      />

      <div className="flex flex-wrap items-center justify-between gap-3">
        <p className="font-mono text-[10px] uppercase tracking-[0.12em] text-ink-3">
          {pipeline.loading
            ? "reading connectors"
            : `${counters?.total ?? 0} sources · ${counters?.failing ?? 0} failing`}
        </p>
        <div className="flex flex-wrap gap-2">
          {sources.length === 0 ? (
            <Button variant="primary" onClick={quickStart} disabled={syncing}>
              <ArrowsClockwise
                size={12}
                weight="bold"
                className={syncing ? "animate-spin" : ""}
                aria-hidden
              />
              {syncing ? "Setting up…" : "Set up public sources"}
            </Button>
          ) : (
            <Button onClick={syncAll} disabled={syncing || (counters?.enabled ?? 0) === 0}>
              <ArrowsClockwise size={12} weight="bold" aria-hidden />
              {syncing ? "Queueing…" : "Sync all"}
            </Button>
          )}
          <Button variant={sources.length === 0 ? "outline" : "primary"} onClick={() => setAdding((open) => !open)}>
            <Plus size={12} weight="bold" aria-hidden />
            {adding ? "Close form" : "Add source"}
          </Button>
        </div>
      </div>

      {note ? (
        <p role="status" className="border border-line px-3 py-2 text-[11.5px] text-ink-2">{note}</p>
      ) : null}
      {syncResult ? (
        <FormNotice>
          Queued {syncResult.queued} of {syncResult.sources} enabled sources. Retention
          removed {syncResult.expiredDeleted} expired rows and kept {syncResult.expiredKept}{" "}
          that you are still tracking.
        </FormNotice>
      ) : null}
      {error ? (
        <p role="alert" className="border border-line-strong px-3 py-2 text-[11.5px] text-ink-2">{error}</p>
      ) : null}

      {adding ? (
        <SourceForm
          kinds={kinds.data ?? []}
          onCancel={() => setAdding(false)}
          onCreated={() => {
            setAdding(false);
            setNote("Source added. Run a sync to collect the first rows.");
            pipeline.reload();
          }}
        />
      ) : null}

      <FailedSourcesPanel sources={sources} onChanged={pipeline.reload} />

      <Reveal>
        <Panel>
          <PanelHead
            label="Connectors"
            action={
              <span className="mono-num text-[10px] text-ink-3">
                {sources.length} rows
              </span>
            }
          />
          {pipeline.error ? (
            <ErrorNote
              title="Sources did not load"
              detail={describeError(pipeline.error)}
              action={<Button onClick={pipeline.reload}>Try again</Button>}
            />
          ) : pipeline.loading ? (
            <SkeletonRows rows={4} />
          ) : sources.length === 0 ? (
            <EmptyState
              title="No sources configured."
              body="Start with the public student feeds, or add one connector yourself. Nothing is fetched until you ask."
              action={
                <div className="flex flex-col items-center gap-3">
                  <Button variant="primary" onClick={quickStart} disabled={syncing}>
                    <ArrowsClockwise
                      size={12}
                      weight="bold"
                      className={syncing ? "animate-spin" : ""}
                      aria-hidden
                    />
                    {syncing ? "Setting up…" : "Set up public sources"}
                  </Button>
                  <Button variant="quiet" onClick={() => setAdding(true)}>
                    Add a source manually
                  </Button>
                </div>
              }
            />
          ) : (
            <ul className="divide-y divide-line">
              {sources.map((source) => (
                <li key={source.id} className="flex flex-col gap-3 px-4 py-4">
                  <div className="flex flex-wrap items-start gap-3">
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-2">
                        <p className="truncate text-[13px] text-ink">{source.name}</p>
                        <Badge tone={healthTone(source.health)}>{source.health}</Badge>
                        <Badge tone="quiet">{source.type}</Badge>
                        {!source.enabled ? <Badge tone="quiet">disabled</Badge> : null}
                      </div>
                      <p className="mt-1 font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">
                        {source.schedule} · last ok {when(source.lastOkAt)} · next{" "}
                        {source.enabled ? when(source.nextRunAt) : "none while disabled"}
                      </p>
                      {source.lastError ? (
                        <p className="mt-2 max-w-[70ch] border-l border-line-strong pl-2 text-[11px] leading-relaxed text-ink-2">
                          {source.lastError}
                        </p>
                      ) : null}
                    </div>
                    <div className="flex shrink-0 flex-wrap gap-1.5">
                      <Button
                        onClick={() => void syncOne(source.id, source.name)}
                        disabled={busyId === source.id || !source.enabled}
                      >
                        <ArrowsClockwise size={11} weight="bold" aria-hidden />
                        Sync
                      </Button>
                      <Button
                        variant="quiet"
                        onClick={() => void toggle(source.id, source.enabled, source.name)}
                        disabled={busyId === source.id}
                      >
                        {source.enabled ? "Disable" : "Enable"}
                      </Button>
                      <Button
                        variant="quiet"
                        onClick={() => void removeSource(source.id, source.name)}
                        disabled={busyId === source.id}
                      >
                        Remove
                      </Button>
                    </div>
                  </div>
                  <dl className="grid grid-cols-2 gap-px bg-line sm:grid-cols-4">
                    {[
                      ["collected", String(source.collected)],
                      ["last run", when(source.lastRunAt)],
                      ["failures", String(source.consecutiveFailures)],
                      ["has data", source.hasData ? "yes" : "no"],
                    ].map(([label, value]) => (
                      <div key={label} className="bg-surface px-3 py-2">
                        <dt className="gutter">{label}</dt>
                        <dd className={cn("mono-num mt-1 truncate text-[11px]", "text-ink-2")}>{value}</dd>
                      </div>
                    ))}
                  </dl>
                  <ScheduleEditor source={source} onChanged={pipeline.reload} />
                </li>
              ))}
            </ul>
          )}
        </Panel>
      </Reveal>

      <Reveal delay={0.05}>
        <ImportPanel onImported={pipeline.reload} />
      </Reveal>

      <Gutter>
        Collected counts rows carrying this source&apos;s id. A connector that fetched
        duplicates reports zero new material honestly.
      </Gutter>
    </div>
  );
}
