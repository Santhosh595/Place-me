"use client";

import { useEffect, useState } from "react";
import Link from "next/link";
import { useParams } from "next/navigation";
import {
  ArrowLeft,
  ArrowSquareOut,
  CalendarBlank,
  MapPin,
  ShieldCheck,
} from "@phosphor-icons/react";
import {
  api,
  describeError,
  type Application,
  type OpportunityDetail,
} from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { ApplicationForm } from "@/components/applications/application-form";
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
} from "@/components/ui/kit";
import { Field, FormError, Input, Select } from "@/components/ui/form";

function daysLeft(value: number | null | undefined): string {
  if (value === null || value === undefined) return "no deadline";
  if (value < 0) return "closed";
  if (value === 0) return "closes today";
  return `${value}d left`;
}

function clock(value: string | null | undefined): string {
  if (!value) return "—";
  return value.replace("T", " ").replace(/\.\d+Z?$/, "").slice(0, 16);
}

export default function OpportunityDetailPage() {
  const params = useParams<{ id: string }>();
  const id = typeof params.id === "string" ? params.id : params.id?.[0] ?? "";
  const opportunity = useResource(() => api.opportunity(id), [id]);
  const breakdown = useResource(() => api.scoreBreakdown(id), [id]);
  const reports = useResource(() => api.trustReports(id), [id]);
  const applications = useResource(() => api.applications());

  const [tracking, setTracking] = useState(false);
  const [deadline, setDeadline] = useState("");
  const [savingDate, setSavingDate] = useState(false);
  const [dateError, setDateError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [status, setStatus] = useState("active");
  const [relevance, setRelevance] = useState(0.2);
  const [savingMeta, setSavingMeta] = useState(false);
  const [metaError, setMetaError] = useState<string | null>(null);
  const [metaNote, setMetaNote] = useState<string | null>(null);

  const item: OpportunityDetail | null = opportunity.data;
  const tracked: Application | undefined = (applications.data ?? []).find(
    (application) => application.opportunityId === id,
  );

  useEffect(() => {
    if (!item) return;
    setStatus(item.status ?? "active");
    setRelevance(item.relevanceScore ?? 0.2);
  }, [item]);

  async function saveMeta(event: React.FormEvent) {
    event.preventDefault();
    setSavingMeta(true);
    setMetaError(null);
    setMetaNote(null);
    try {
      await api.patchOpportunity(id, {
        status,
        relevanceScore: Number(relevance.toFixed(2)),
      });
      setMetaNote("Status and relevance saved.");
      opportunity.reload();
      breakdown.reload();
    } catch (cause) {
      setMetaError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setSavingMeta(false);
    }
  }

  async function saveDeadline(event: React.FormEvent) {
    event.preventDefault();
    if (!deadline) {
      setDateError("Choose a date before saving.");
      return;
    }
    setSavingDate(true);
    setDateError(null);
    try {
      await api.patchOpportunity(id, { deadlineAt: deadline });
      setNote(`Deadline recorded as ${deadline}.`);
      opportunity.reload();
    } catch (cause) {
      setDateError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setSavingDate(false);
    }
  }

  if (opportunity.error) {
    return (
      <div className="flex flex-col gap-6">
        <Link
          href="/opportunities"
          className="inline-flex w-fit items-center gap-2 font-mono text-[10px] uppercase tracking-[0.14em] text-ink-3 transition-colors hover:text-ink"
        >
          <ArrowLeft size={12} weight="bold" aria-hidden />
          All opportunities
        </Link>
        <Panel>
          <ErrorNote
            title="This role did not load"
            detail={describeError(opportunity.error)}
            action={
              <div className="flex flex-wrap gap-2">
                <Button onClick={opportunity.reload}>Try again</Button>
                <ButtonLink href="/opportunities">Back to the feed</ButtonLink>
              </div>
            }
          />
        </Panel>
      </div>
    );
  }

  if (opportunity.loading || !item) {
    return (
      <div className="flex flex-col gap-6">
        <Skeleton className="h-3 w-32" />
        <Skeleton className="h-16 w-2/3" />
        <div className="grid gap-4 lg:grid-cols-12">
          <Skeleton className="h-80 lg:col-span-8" />
          <Skeleton className="h-80 lg:col-span-4" />
        </div>
      </div>
    );
  }

  const org = item.companyNameKnown ? item.companyName : item.organizer;

  return (
    <div className="flex flex-col gap-8">
      <Link
        href="/opportunities"
        className="inline-flex w-fit items-center gap-2 font-mono text-[10px] uppercase tracking-[0.14em] text-ink-3 transition-colors hover:text-ink"
      >
        <ArrowLeft size={12} weight="bold" aria-hidden />
        All opportunities
      </Link>

      <header className="border-b border-line pb-8">
        <div className="flex flex-wrap items-center gap-2">
          <p className="gutter">Find · opportunity</p>
          {item.trust ? (
            <Link href="/trust">
              <Badge tone={item.trust.verdict === "safe" ? "line" : "solid"}>
                <ShieldCheck size={10} weight="bold" aria-hidden />
                {item.trust.verdict} · {item.trust.score}
              </Badge>
            </Link>
          ) : (
            <Badge tone="quiet">unscored</Badge>
          )}
          {tracked ? <Badge tone="line">tracked</Badge> : null}
        </div>
        <h1 className="mt-4 max-w-[24ch] text-[clamp(2rem,4.6vw,3.4rem)] font-semibold leading-[1] tracking-[-0.045em] text-ink">
          {item.title}
        </h1>
        <p className="mt-3 font-mono text-[10.5px] uppercase tracking-[0.12em] text-ink-3">
          {org}
          {item.location ? ` · ${item.location}` : item.remote ? " · remote" : ""}
          {` · ${item.source}`}
        </p>
        <div className="mt-6 flex flex-wrap items-center gap-2">
          <a
            href={item.url}
            target="_blank"
            rel="noreferrer"
            className="inline-flex h-9 items-center justify-center gap-2 border border-accent bg-accent px-3.5 font-mono text-[11px] uppercase tracking-[0.12em] text-accent-ink"
          >
            Open original
            <ArrowSquareOut size={12} weight="bold" aria-hidden />
          </a>
          {tracked ? (
            <ButtonLink href="/applications">Open pipeline</ButtonLink>
          ) : (
            <Button onClick={() => setTracking((open) => !open)}>
              {tracking ? "Close form" : "Track this role"}
            </Button>
          )}
          <ButtonLink href="/trust" variant="quiet">
            <ShieldCheck size={12} weight="bold" aria-hidden />
            Scam Shield
          </ButtonLink>
        </div>
      </header>

      {note ? (
        <p role="status" className="border border-line px-3 py-2 text-[11.5px] text-ink-2">
          {note}
        </p>
      ) : null}

      {tracking ? (
        <ApplicationForm
          opportunityId={id}
          defaultCompany={org}
          defaultRole={item.title}
          onCancel={() => setTracking(false)}
          onCreated={() => {
            setTracking(false);
            setNote("Added to the pipeline as Wishlist.");
            applications.reload();
          }}
        />
      ) : null}

      <div className="grid gap-4 lg:grid-cols-12">
        <div className="flex min-w-0 flex-col gap-4 lg:col-span-7">
          <Panel>
            <PanelHead label="Stored facts" />
            <dl className="grid grid-cols-2 gap-px bg-line sm:grid-cols-3">
              {[
                ["Closes", item.deadlineAt ? item.deadlineAt.slice(0, 10) : "not published"],
                ["Time left", daysLeft(item.daysLeft)],
                ["Posted", item.postedAt ? item.postedAt.slice(0, 10) : `${item.postedDaysAgo ?? 0}d since first seen`],
                ["Type", item.type ?? "—"],
                ["Verified", item.verified ?? "—"],
                ["Country", item.country ?? "—"],
                ["First seen", clock(item.firstSeenAt)],
                ["Last seen", clock(item.lastSeenAt)],
                ["Relevance", item.relevanceScore === null || item.relevanceScore === undefined ? "not rated" : item.relevanceScore.toFixed(2)],
              ].map(([label, value]) => (
                <div key={label} className="bg-surface px-4 py-3">
                  <dt className="gutter">{label}</dt>
                  <dd className="mono-num mt-1 truncate text-[11.5px] text-ink-2">{value}</dd>
                </div>
              ))}
            </dl>
            {item.eligibility ? (
              <div className="border-t border-line p-4">
                <p className="gutter">Eligibility</p>
                <p className="mt-2 text-[12.5px] leading-relaxed text-ink-2">{item.eligibility}</p>
              </div>
            ) : null}
            {item.prize ? (
              <div className="border-t border-line p-4">
                <p className="gutter">Prize</p>
                <p className="mt-2 text-[12.5px] leading-relaxed text-ink-2">{item.prize}</p>
              </div>
            ) : null}
            {item.skills.length > 0 ? (
              <div className="flex flex-wrap gap-1.5 border-t border-line p-4">
                {item.skills.map((skill) => (
                  <span
                    key={skill}
                    className="border border-line px-1.5 py-0.5 font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3"
                  >
                    {skill}
                  </span>
                ))}
              </div>
            ) : null}
            {!item.deadlineAt ? (
              <form onSubmit={saveDeadline} className="border-t border-line p-4">
                <p className="gutter">Missing deadline</p>
                <p className="mt-2 max-w-[58ch] text-[12px] leading-relaxed text-ink-2">
                  This item arrived without a date. Recording one moves it out of the review
                  queue and into the calendar.
                </p>
                <div className="mt-3 flex flex-wrap items-end gap-2">
                  <Field label="Deadline" className="w-44">
                    <Input type="date" value={deadline} onChange={(event) => setDeadline(event.target.value)} />
                  </Field>
                  <Button type="submit" variant="primary" disabled={savingDate}>
                    {savingDate ? "Saving…" : "Record date"}
                  </Button>
                </div>
                {dateError ? (
                  <div className="mt-3">
                    <FormError>{dateError}</FormError>
                  </div>
                ) : null}
              </form>
            ) : null}
          </Panel>

          <Panel>
            <PanelHead label="Triage" />
            <form onSubmit={saveMeta} className="flex flex-col gap-3 p-4">
              <div className="grid gap-3 sm:grid-cols-2">
                <Field label="Status">
                  <Select value={status} onChange={(event) => setStatus(event.target.value)}>
                    <option value="active">Active</option>
                    <option value="saved">Saved</option>
                    <option value="applied">Applied</option>
                    <option value="dismissed">Not interested</option>
                    <option value="archived">Archived</option>
                    <option value="needs_date">Needs a date</option>
                  </Select>
                </Field>
                <Field label="Your relevance" hint="0 = irrelevant, 1 = strong fit. Feeds the score; it does not change the posting.">
                  <div className="flex items-center gap-3">
                    <input
                      type="range"
                      min={0}
                      max={1}
                      step={0.05}
                      value={relevance}
                      onChange={(event) => setRelevance(Number(event.target.value))}
                      className="w-full accent-[var(--accent)]"
                      aria-label="Relevance rating"
                    />
                    <span className="mono-num w-9 shrink-0 text-[11px] text-ink-2">{relevance.toFixed(2)}</span>
                  </div>
                </Field>
              </div>
              {metaError ? <FormError>{metaError}</FormError> : null}
              {metaNote ? <p role="status" className="text-[11px] text-ink-2">{metaNote}</p> : null}
              <Button type="submit" variant="primary" disabled={savingMeta}>
                {savingMeta ? "Saving…" : "Save triage"}
              </Button>
            </form>
          </Panel>

          <Panel>
            <PanelHead
              label="Relevance breakdown"
              action={
                <span className="mono-num text-[11px] text-ink-3">
                  {breakdown.data ? breakdown.data.total.toFixed(1) : "—"}
                </span>
              }
            />
            {breakdown.error ? (
              <ErrorNote
                title="The score breakdown did not load"
                detail={describeError(breakdown.error)}
                action={<Button onClick={breakdown.reload}>Try again</Button>}
              />
            ) : breakdown.loading ? (
              <div className="p-4">
                <Skeleton className="h-28 w-full" />
              </div>
            ) : !breakdown.data || breakdown.data.components.length === 0 ? (
              <EmptyState
                title="No score components."
                body="The scorer returned a total but no components, so there is nothing to explain."
              />
            ) : (
              <ul className="divide-y divide-line">
                {breakdown.data.components.map((component) => {
                  const share = Math.max(
                    0,
                    Math.min(100, Math.round((component.contribution / Math.max(1, component.weight)) * 100)),
                  );
                  return (
                    <li key={component.name} className="px-4 py-3">
                      <div className="flex items-baseline justify-between gap-3">
                        <span className="text-[12px] text-ink-2">{component.name.replace(/_/g, " ")}</span>
                        <span className="mono-num text-[11px] text-ink-3">
                          {component.contribution.toFixed(1)} / {component.weight}
                        </span>
                      </div>
                      <div className="mt-2 h-px w-full bg-line">
                        <div className="h-px bg-accent" style={{ width: `${share}%` }} />
                      </div>
                      <p className="mt-2 text-[11px] leading-relaxed text-ink-3">{component.reason}</p>
                    </li>
                  );
                })}
              </ul>
            )}
          </Panel>
        </div>

        <div className="flex min-w-0 flex-col gap-4 lg:col-span-5">
          <Panel>
            <PanelHead
              label="Trust history"
              action={
                <span className="mono-num text-[10px] text-ink-3">
                  {(reports.data ?? []).length} reports
                </span>
              }
            />
            {reports.error ? (
              <ErrorNote
                title="Trust history did not load"
                detail={describeError(reports.error)}
                action={<Button onClick={reports.reload}>Try again</Button>}
              />
            ) : reports.loading ? (
              <div className="p-4">
                <Skeleton className="h-24 w-full" />
              </div>
            ) : (reports.data ?? []).length === 0 ? (
              <EmptyState
                title="Never analysed."
                body="This item has no stored trust report. Analyse the message it arrived in from Scam Shield."
                action={<ButtonLink href="/trust">Open Scam Shield</ButtonLink>}
              />
            ) : (
              <ol className="divide-y divide-line">
                {(reports.data ?? []).map((report) => (
                  <li key={report.id} className="p-4">
                    <div className="flex flex-wrap items-center gap-2">
                      <Badge tone={report.verdict === "safe" ? "line" : "solid"}>
                        {report.verdict} · {report.score}
                      </Badge>
                      <span className="font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
                        {report.source.replace(/_/g, " ")} · {clock(report.checkedAt)}
                      </span>
                    </div>
                    <p className="mt-2 text-[11.5px] leading-relaxed text-ink-2">
                      {report.explanation}
                    </p>
                  </li>
                ))}
              </ol>
            )}
          </Panel>

          <Panel>
            <PanelHead label="Method" />
            <div className="flex flex-col gap-3 p-4">
              <p className="text-[12px] leading-relaxed text-ink-2">
                Relevance is computed from your profile, skills and source trust. Trust is
                computed from the message and domain rules; neither is a decision made for
                you.
              </p>
              <p className="font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">
                <CalendarBlank size={10} className="mr-1 inline" aria-hidden />
                dates use your profile timezone
                <MapPin size={10} className="ml-3 mr-1 inline" aria-hidden />
                place comes from the source
              </p>
            </div>
          </Panel>

          <Gutter>
            The original posting is the only authoritative copy of this role. The stored row
            can lag behind it.
          </Gutter>
        </div>
      </div>
    </div>
  );
}
