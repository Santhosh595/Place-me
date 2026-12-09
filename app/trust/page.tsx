"use client";

import { useState } from "react";
import Link from "next/link";
import { ArrowClockwise, ShieldCheck, ShieldWarning, Trash } from "@phosphor-icons/react";
import {
  api,
  describeError,
  type QuarantineItem,
  type TrustAnalysis,
  type TrustVerdict,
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
  Skeleton,
  SkeletonRows,
} from "@/components/ui/kit";
import { Field, FormError, FormNotice, Input, Textarea } from "@/components/ui/form";
import { AskAiAboutThis } from "@/components/trust/ask-ai";
import { OfferUploadPanel } from "@/components/trust/offer-upload-panel";
import { useSearchParams } from "next/navigation";

function verdictTone(verdict: TrustVerdict): "solid" | "line" {
  return verdict === "suspicious" || verdict === "scam" ? "solid" : "line";
}

function when(value: string | null | undefined): string {
  if (!value) return "never";
  return value.replace("T", " ").replace(/\.\d+Z$/, "Z").slice(0, 16);
}

function AnalysisResult({ result, context }: { result: TrustAnalysis; context: { message: string; url?: string; company?: string } }) {
  return (
    <div className="border-t border-line">
      <div className="flex flex-wrap items-start justify-between gap-4 p-4 md:p-5">
        <div className="min-w-0">
          <div className="flex items-center gap-2">
            <Badge tone={verdictTone(result.verdict)}>{result.verdict}</Badge>
            <span className="mono-num text-[11px] text-ink-3">{result.score}/100</span>
          </div>
          <p className="mt-3 max-w-[62ch] text-[13px] leading-relaxed text-ink-2">
            {result.explanation}
          </p>
        </div>
        <span className="mono-num shrink-0 text-[10px] uppercase tracking-[0.12em] text-ink-3">
          checked {when(result.checkedAt)}
        </span>
      </div>

      <div className="px-4 pb-4 md:px-5">
        <div className="flex items-center justify-between gap-3">
          <span className="gutter">score</span>
          <span className="gutter">0 safe · 100 scam</span>
        </div>
        <div className="mt-2 h-1 w-full bg-line">
          <div
            className="h-full bg-accent transition-[width] duration-700"
            style={{ width: `${Math.min(100, Math.max(0, result.score))}%` }}
          />
        </div>
      </div>

      {result.reasons.length > 0 ? (
        <ol className="divide-y divide-line border-t border-line">
          {result.reasons.map((reason, index) => (
            <li key={`${reason.code}-${index}`} className="flex items-start gap-3 px-4 py-3">
              <span className="mono-num w-6 shrink-0 pt-0.5 text-[10px] text-ink-3">
                +{reason.weight}
              </span>
              <div className="min-w-0">
                <p className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
                  {reason.code.replace(/_/g, " ")}
                </p>
                <p className="mt-1 text-[12px] leading-relaxed text-ink-2">{reason.detail}</p>
                {reason.evidence?.length ? (
                  <ul className="mt-2.5 flex flex-col gap-1.5">
                    {reason.evidence.map((evidence, evidenceIndex) => (
                      <li
                        key={`${evidence.kind}-${evidenceIndex}`}
                        className="border-l border-accent/40 pl-2.5"
                      >
                        <span className="font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3">
                          {evidence.label}
                        </span>
                        <p className="mt-0.5 break-words font-mono text-[10.5px] leading-relaxed text-ink-2">
                          {evidence.value}
                        </p>
                        {evidence.url ? (
                          <a
                            href={evidence.url}
                            target="_blank"
                            rel="noreferrer"
                            className="mt-0.5 block truncate font-mono text-[10px] text-accent hover:underline"
                          >
                            {evidence.url}
                          </a>
                        ) : null}
                      </li>
                    ))}
                  </ul>
                ) : null}
              </div>
            </li>
          ))}
        </ol>
      ) : (
        <p className="border-t border-line px-4 py-3 text-[12px] text-ink-3">
          No rule fired. That is a clean content reading, not a guarantee.
        </p>
      )}

      <AskAiAboutThis
        message={context.message}
        url={context.url}
        company={context.company}
        localVerdict={`${result.verdict} (${result.score}/100)`}
      />

      <div className="flex flex-wrap items-center justify-between gap-2 border-t border-line px-4 py-2.5 md:px-5">
        <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
          rule pack {result.rulePack.version}
        </span>
        <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
          {result.rulePack.rules} rules · updated {result.rulePack.updated}
        </span>
      </div>

      {result.domain ? (
        <div className="border-t border-line p-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="gutter">domain · {result.domain.domain}</span>
            {result.domainIncomplete ? <Badge tone="quiet">partial lookup</Badge> : null}
          </div>
          <dl className="mt-3 grid grid-cols-2 gap-px bg-line sm:grid-cols-4">
            {[
              ["age", result.domain.ageDays === null ? "unknown" : `${result.domain.ageDays}d`],
              ["mx", result.domain.hasMx === null ? "unknown" : result.domain.hasMx ? "yes" : "no"],
              ["spf", result.domain.hasSpf === null ? "unknown" : result.domain.hasSpf ? "yes" : "no"],
              ["dmarc", result.domain.hasDmarc === null ? "unknown" : result.domain.hasDmarc ? "yes" : "no"],
              ["certificate", result.domain.certValid ? "valid" : "not valid"],
              ["reachable", result.domain.reachable ? "yes" : "no"],
              ["redirects", String(result.domain.redirectCount)],
              ["status", result.domain.status === null ? "none" : String(result.domain.status)],
            ].map(([label, value]) => (
              <div key={label} className="bg-surface px-3 py-2.5">
                <dt className="gutter">{label}</dt>
                <dd className="mono-num mt-1 truncate text-[11px] text-ink-2">{value}</dd>
              </div>
            ))}
          </dl>
          {result.domain.finalUrl ? (
            <p className="mt-3 truncate font-mono text-[10px] text-ink-3">
              final · {result.domain.finalUrl}
            </p>
          ) : null}
        </div>
      ) : (
        <p className="border-t border-line px-4 py-3 text-[11.5px] text-ink-3">
          No URL was supplied, so domain intelligence did not run. The content verdict is the
          whole picture.
        </p>
      )}
    </div>
  );
}

function QuarantineRow({
  item,
  busy,
  onRelease,
  onConfirm,
}: {
  item: QuarantineItem;
  busy: boolean;
  onRelease: () => void;
  onConfirm: () => void;
}) {
  const title = item.title ?? "Untitled item";
  const host = item.url ? item.url.replace(/^https?:\/\//, "").split("/")[0] : null;
  return (
    <div className="flex flex-col gap-3 px-4 py-4 md:flex-row md:items-start">
      <div className="min-w-0 flex-1">
        <div className="flex flex-wrap items-center gap-2">
          <Badge tone={verdictTone(item.verdict)}>{item.verdict}</Badge>
          <span className="mono-num text-[10.5px] text-ink-3">{item.score}/100</span>
          {item.blockedDomain ? <Badge tone="quiet">domain blocked</Badge> : null}
        </div>
        <Link
          href={`/opportunities/${item.opportunityId}`}
          className="mt-2 block truncate text-[13.5px] text-ink transition-colors hover:text-accent"
        >
          {title}
        </Link>
        <p className="mt-1 truncate font-mono text-[10px] uppercase tracking-[0.12em] text-ink-3">
          {item.company ?? "unknown company"}
          {host ? ` · ${host}` : ""}
        </p>
        {item.reasons[0] ? (
          <p className="mt-2 max-w-[64ch] text-[11.5px] leading-relaxed text-ink-2">
            {item.reasons[0].detail}
          </p>
        ) : null}
      </div>
      <div className="flex shrink-0 flex-wrap gap-2">
        <Button onClick={onRelease} disabled={busy}>
          Release
        </Button>
        <Button variant="primary" onClick={onConfirm} disabled={busy}>
          Confirm scam
        </Button>
      </div>
    </div>
  );
}

export default function TrustPage() {
  const quarantine = useResource(() => api.quarantine());
  const blocklist = useResource(() => api.blocklist());
  const profile = useResource(() => api.profile());
  const searchParams = useSearchParams();
  const [tab, setTab] = useState<"paste" | "upload">(
    searchParams.get("tab") === "upload" ? "upload" : "paste",
  );

  const [message, setMessage] = useState("");
  const [url, setUrl] = useState("");
  const [sender, setSender] = useState("");
  const [company, setCompany] = useState("");
  const [postedAt, setPostedAt] = useState("");
  const [duplicateCount, setDuplicateCount] = useState("");
  const [source, setSource] = useState("");
  const [analysis, setAnalysis] = useState<TrustAnalysis | null>(null);
  const [analyzing, setAnalyzing] = useState(false);
  const [formError, setFormError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [listError, setListError] = useState<string | null>(null);
  const [rechecking, setRechecking] = useState(false);
  const [recheckNote, setRecheckNote] = useState<string | null>(null);

  const quarantined = quarantine.data ?? [];
  const blocked = blocklist.data ?? [];

  async function analyze(event: React.FormEvent) {
    event.preventDefault();
    if (analyzing) return;
    if (!message.trim() && !url.trim()) {
      setFormError("Add the message or the URL to analyse.");
      return;
    }
    setAnalyzing(true);
    setFormError(null);
    setRecheckNote(null);
    try {
      const result = await api.trustAnalyze({
        message,
        url: url.trim() || undefined,
        senderEmail: sender.trim() || undefined,
        company: company.trim() || undefined,
        postedAt: postedAt || undefined,
        duplicateCount: duplicateCount ? Number(duplicateCount) : undefined,
        source: source.trim() || undefined,
      });
      setAnalysis(result);
      quarantine.reload();
    } catch (cause) {
      setAnalysis(null);
      setFormError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setAnalyzing(false);
    }
  }

  async function release(item: QuarantineItem) {
    setBusyId(item.opportunityId);
    setListError(null);
    try {
      await api.releaseQuarantine(item.opportunityId);
      quarantine.reload();
      blocklist.reload();
    } catch (cause) {
      setListError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusyId(null);
    }
  }

  async function confirm(item: QuarantineItem) {
    const host = item.url ? item.url.replace(/^https?:\/\//, "").split("/")[0] : "this domain";
    const block = window.confirm(
      `Confirm “${item.title ?? "this item"}” as a scam?\n\nThe domain ${host} will be blocked so future items from it are quarantined automatically.`,
    );
    if (!block) return;
    setBusyId(item.opportunityId);
    setListError(null);
    try {
      await api.confirmScam(item.opportunityId, true, "confirmed from Trust page");
      quarantine.reload();
      blocklist.reload();
    } catch (cause) {
      setListError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusyId(null);
    }
  }

  async function unblock(domain: string) {
    setBusyId(domain);
    setListError(null);
    try {
      await api.unblockDomain(domain);
      blocklist.reload();
      quarantine.reload();
    } catch (cause) {
      setListError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusyId(null);
    }
  }

  async function recheck() {
    setRechecking(true);
    setListError(null);
    setRecheckNote(null);
    try {
      const result = await api.trustRecheck();
      setRecheckNote(
        `Checked ${result.checked}; quarantined ${result.movedToQuarantine}; released ${result.released}.`,
      );
      quarantine.reload();
    } catch (cause) {
      setListError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setRechecking(false);
    }
  }

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Find · trust"
        title={
          <>
            Read the offer
            <br />
            before the offer.
          </>
        }
        lede="Scam Shield scores a message, a sender and a domain against the rules in this build. Analysis is advice: only you can release an item or block a domain."
        aside={
          <div className="flex items-end gap-8 border-l border-line pl-6">
            <div>
              <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
                {quarantine.loading ? "—" : quarantined.length}
              </div>
              <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
                quarantined
              </p>
            </div>
            <div className="hidden sm:block">
              <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
                {blocklist.loading ? "—" : blocked.length}
              </div>
              <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
                blocked
              </p>
            </div>
          </div>
        }
      />

      <div className="grid gap-4 lg:grid-cols-12">
        <Reveal className="min-w-0 lg:col-span-7">
          <Panel>
            <div className="flex gap-1 border-b border-line p-2" role="tablist" aria-label="Check method">
              <Button variant={tab === "paste" ? "primary" : "quiet"} onClick={() => setTab("paste")} aria-selected={tab === "paste"}>Paste message</Button>
              <Button variant={tab === "upload" ? "primary" : "quiet"} onClick={() => setTab("upload")} aria-selected={tab === "upload"}>Upload offer letter</Button>
            </div>
            <PanelHead
              label={tab === "paste" ? "Analyse a message" : "Upload an offer letter"}
              action={<Badge tone="quiet">local rules</Badge>}
            />
            {tab === "paste" ? (<>
              <form onSubmit={analyze} className="flex flex-col gap-4 p-4 md:p-5">
              <Field label="Message" hint="Paste the recruiter email, DM or job post. Quoted phrases stay short in the report.">
                <Textarea
                  value={message}
                  onChange={(event) => setMessage(event.target.value)}
                  placeholder="Dear candidate, to confirm your offer we need a ₹2,500 registration fee…"
                  maxLength={20000}
                />
              </Field>
              <div className="grid gap-3 sm:grid-cols-2">
                <Field label="URL in the message">
                  <Input
                    value={url}
                    onChange={(event) => setUrl(event.target.value)}
                    placeholder="https://example.com/job"
                    inputMode="url"
                  />
                </Field>
                <Field label="Sender email">
                  <Input
                    value={sender}
                    onChange={(event) => setSender(event.target.value)}
                    placeholder="recruiter@example.com"
                    inputMode="email"
                  />
                </Field>
              </div>
              <Field label="Company it claims to be from">
                <Input
                  value={company}
                  onChange={(event) => setCompany(event.target.value)}
                  placeholder={profile.data?.targetRoles[0] ? "The company named in the message" : "Example Corp"}
                />
              </Field>
              <fieldset className="border-t border-line pt-3">
                <legend className="gutter">posting check · optional</legend>
                <div className="mt-2 grid gap-3 sm:grid-cols-3">
                  <Field label="Posted on">
                    <Input
                      type="date"
                      value={postedAt}
                      onChange={(event) => setPostedAt(event.target.value)}
                    />
                  </Field>
                  <Field label="Times seen">
                    <Input
                      type="number"
                      min={1}
                      max={99}
                      value={duplicateCount}
                      onChange={(event) => setDuplicateCount(event.target.value)}
                      placeholder="1"
                    />
                  </Field>
                  <Field label="Source">
                    <Input
                      value={source}
                      onChange={(event) => setSource(event.target.value)}
                      placeholder="LinkedIn, Remotive…"
                    />
                  </Field>
                </div>
                <p className="mt-2 text-[10.5px] leading-relaxed text-ink-3">
                  A listing older than 45 days adds a stale-listing check. A high
                  source count adds a repost prompt. Neither is treated as fraud.
                </p>
              </fieldset>
              {formError ? <FormError>{formError}</FormError> : null}
              <div className="flex flex-wrap items-center gap-3">
                <Button type="submit" variant="primary" disabled={analyzing}>
                  <ShieldCheck size={13} weight="bold" aria-hidden />
                  {analyzing ? "Analysing…" : "Analyse"}
                </Button>
                <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
                  no message leaves this machine unless a domain lookup is enabled
                </span>
              </div>
            </form>
            {analysis ? <AnalysisResult result={analysis} context={{ message, url: url.trim() || undefined, company: company.trim() || undefined }} /> : null}
            </>
            ) : (
              <OfferUploadPanel />
            )}
          </Panel>
        </Reveal>

        <Reveal delay={0.06} className="min-w-0 lg:col-span-5">
          <Panel className="h-full">
            <PanelHead
              label="Quarantine"
              action={
                <Button variant="quiet" onClick={recheck} disabled={rechecking}>
                  <ArrowClockwise size={12} weight="bold" aria-hidden />
                  {rechecking ? "Checking…" : "Recheck"}
                </Button>
              }
            />
            {recheckNote ? (
              <div className="border-b border-line p-3">
                <FormNotice>{recheckNote}</FormNotice>
              </div>
            ) : null}
            {listError ? (
              <p role="alert" className="border-b border-line px-4 py-2.5 text-[11.5px] text-ink-2">
                {listError}
              </p>
            ) : null}
            {quarantine.error ? (
              <ErrorNote
                title="Quarantine did not load"
                detail={describeError(quarantine.error)}
                action={<Button onClick={quarantine.reload}>Try again</Button>}
              />
            ) : quarantine.loading ? (
              <SkeletonRows rows={3} />
            ) : quarantined.length === 0 ? (
              <EmptyState
                title="Nothing is quarantined."
                body="No stored item is currently held back. Analysed messages stay in the report history even when nothing is quarantined."
                action={<Badge tone="quiet">clear</Badge>}
              />
            ) : (
              <div className="divide-y divide-line">
                {quarantined.map((item) => (
                  <QuarantineRow
                    key={item.opportunityId}
                    item={item}
                    busy={busyId === item.opportunityId}
                    onRelease={() => void release(item)}
                    onConfirm={() => void confirm(item)}
                  />
                ))}
              </div>
            )}
          </Panel>
        </Reveal>
      </div>

      <Reveal delay={0.1}>
        <Panel>
          <PanelHead
            label="Blocked domains"
            action={
              <span className="mono-num text-[10px] text-ink-3">
                {blocked.length} blocked
              </span>
            }
          />
          {blocklist.error ? (
            <ErrorNote
              title="The blocklist did not load"
              detail={describeError(blocklist.error)}
              action={<Button onClick={blocklist.reload}>Try again</Button>}
            />
          ) : blocklist.loading ? (
            <div className="p-4">
              <Skeleton className="h-16 w-full" />
            </div>
          ) : blocked.length === 0 ? (
            <EmptyState
              title="No domain is blocked."
              body="Confirming a scam quarantines this one item and blocks its domain. Unblocking is always available here."
            />
          ) : (
            <ul className="divide-y divide-line">
              {blocked.map((entry) => (
                <li key={entry.domain} className="flex flex-wrap items-center gap-3 px-4 py-3">
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-[13px] text-ink">{entry.domain}</p>
                    <p className="mt-0.5 font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
                      {entry.reason ?? "confirmed by you"} · {when(entry.addedAt)}
                    </p>
                  </div>
                  <Button
                    onClick={() => void unblock(entry.domain)}
                    disabled={busyId === entry.domain}
                  >
                    <Trash size={12} weight="bold" aria-hidden />
                    Unblock
                  </Button>
                </li>
              ))}
            </ul>
          )}
        </Panel>
      </Reveal>

      <div className="flex flex-wrap items-start gap-3">
        <ShieldWarning size={14} className="mt-0.5 shrink-0 text-ink-3" aria-hidden />
        <Gutter>
          A safe verdict is not an endorsement. The rules miss novel scams, and a domain
          lookup can be incomplete; the score is evidence, not a decision.
        </Gutter>
      </div>
    </div>
  );
}
