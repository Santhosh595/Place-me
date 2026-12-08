"use client";

import { useState } from "react";
import Link from "next/link";
import {
  ArrowClockwise,
  CheckCircle,
  MagnifyingGlass,
  WarningCircle,
} from "@phosphor-icons/react";
import {
  api,
  describeError,
  type SearchHit,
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
import { Field, FormError, FormNotice, Input, Select, Textarea } from "@/components/ui/form";
import { cn } from "@/lib/utils";

const UUID = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/gi;

function clean(value: string): string {
  return value.replace(UUID, "…").replace(/\s+/g, " ").trim();
}

function clock(value: string | null | undefined): string {
  if (!value) return "—";
  return clean(value).replace("T", " ").replace(/\.\d+Z?$/, "Z").slice(0, 19);
}

function resultHref(hit: SearchHit): string | null {
  if (hit.kind === "opportunity") return `/opportunities/${hit.id}`;
  return hit.url;
}


function DoctorChat() {
  const [messages, setMessages] = useState<{ role: "user" | "assistant"; content: string }[]>([]);
  const [input, setInput] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function send(event: React.FormEvent) {
    event.preventDefault();
    if (!input.trim() || busy) return;
    const next = [...messages, { role: "user" as const, content: input.trim() }];
    setMessages(next);
    setInput("");
    setBusy(true);
    setError(null);
    try {
      const run = await api.doctorChat(next);
      const content = run.output?.content;
      if (content) {
        setMessages([...next, { role: "assistant", content }]);
      } else {
        setError(run.error ?? "The run finished without an answer.");
      }
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Panel>
      <PanelHead label="Ask the doctor" action={<Badge tone="quiet">uses your provider</Badge>} />
      <div className="flex flex-col gap-3 p-4">
        <p className="text-[11.5px] leading-relaxed text-ink-2">
          The doctor reads the same report above. It cannot fix anything without your approval, and a run with no provider configured fails instead of inventing an answer.
        </p>
        {messages.length > 0 ? (
          <ul className="flex max-h-72 flex-col gap-2 overflow-y-auto border border-line p-2">
            {messages.map((message, index) => (
              <li key={`${message.role}-${index}`} className={message.role === "user" ? "border-l border-line-strong pl-2" : "pl-2"}>
                <p className="font-mono text-[8.5px] uppercase tracking-[0.12em] text-ink-3">{message.role}</p>
                <p className="mt-0.5 whitespace-pre-wrap text-[11.5px] leading-relaxed text-ink-2">{message.content}</p>
              </li>
            ))}
          </ul>
        ) : null}
        {error ? <FormError>{error}</FormError> : null}
        <form onSubmit={send} className="flex flex-col gap-2">
          <Field label="Question for the diagnostics assistant">
            <Textarea
              value={input}
              onChange={(event) => setInput(event.target.value)}
              placeholder="Why did the last sync fail? What should I fix first?"
              className="min-h-20"
            />
          </Field>
          <div className="flex items-center gap-2">
            <Button type="submit" variant="primary" disabled={busy || !input.trim()}>
              {busy ? "Thinking…" : "Ask"}
            </Button>
            {messages.length > 0 ? (
              <Button variant="quiet" onClick={() => { setMessages([]); setError(null); }}>Clear</Button>
            ) : null}
          </div>
        </form>
      </div>
    </Panel>
  );
}

export default function DiagnosticsPage() {
  const doctor = useResource(() => api.doctor());
  const audit = useResource(() => api.audit(50));
  const deliveries = useResource(() => api.deliveries(50));
  const digest = useResource(() => api.digest("daily"));
  const jobs = useResource(() => api.jobs(30));
  const rejects = useResource(() => api.rejects(30));

  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<SearchHit[] | null>(null);
  const [searchBusy, setSearchBusy] = useState(false);
  const [searchError, setSearchError] = useState<string | null>(null);
  const [actionBusy, setActionBusy] = useState<string | null>(null);
  const [actionNote, setActionNote] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [channel, setChannel] = useState("telegram");
  const [notifyBusy, setNotifyBusy] = useState(false);
  const [digestKind, setDigestKind] = useState<"daily" | "weekly">("daily");
  const [preview, setPreview] = useState<"daily" | "weekly">("daily");

  async function search(event: React.FormEvent) {
    event.preventDefault();
    if (!query.trim() || searchBusy) return;
    setSearchBusy(true);
    setSearchError(null);
    try {
      const result = await api.search(query.trim(), 20);
      setHits(result.hits);
    } catch (cause) {
      setSearchError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
      setHits(null);
    } finally {
      setSearchBusy(false);
    }
  }

  async function runAction(action: string, confirm = false) {
    if (confirm && !window.confirm("This action changes data. Continue?")) return;
    setActionBusy(action);
    setActionError(null);
    setActionNote(null);
    try {
      const outcome = await api.doctorAction({ action, confirm });
      setActionNote(outcome.detail);
      doctor.reload();
    } catch (cause) {
      setActionError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setActionBusy(null);
    }
  }

  async function sendTest() {
    setNotifyBusy(true);
    setActionError(null);
    setActionNote(null);
    try {
      const result = await api.notifyTest(channel);
      setActionNote(
        result.delivered
          ? `${result.channel} delivered: ${result.detail}`
          : `${result.channel} was not delivered: ${result.detail}`,
      );
      deliveries.reload();
    } catch (cause) {
      setActionError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setNotifyBusy(false);
    }
  }

  async function loadDigest(kind: "daily" | "weekly") {
    setDigestKind(kind);
    setPreview(kind);
    digest.reload();
  }

  const report = doctor.data;
  const digestData = preview === digestKind ? digest.data : null;

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="System · diagnostics"
        title={
          <>
            Measure it
            <br />
            before fixing it.
          </>
        }
        lede="The doctor reads the same verify report, sources and jobs the rest of the app uses. Search, audit and notification history are here because they describe the installation, not a marketing page."
        aside={
          <div className="border-l border-line pl-6">
            <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
              {doctor.loading ? "—" : report?.verifyOk ? "ok" : "check"}
            </div>
            <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
              verification
            </p>
          </div>
        }
      />

      <Reveal>
        <Panel>
          <PanelHead label="Search everything stored" action={<Badge tone="quiet">local index</Badge>} />
          <form onSubmit={search} className="flex flex-col gap-3 p-4 sm:flex-row sm:items-end">
            <Field label="Query" className="min-w-0 flex-1">
              <Input
                value={query}
                onChange={(event) => setQuery(event.target.value)}
                placeholder="Rust, product intern, scholarship…"
                aria-label="Search stored records"
              />
            </Field>
            <Button type="submit" variant="primary" disabled={searchBusy || !query.trim()}>
              <MagnifyingGlass size={12} weight="bold" aria-hidden />
              {searchBusy ? "Searching…" : "Search"}
            </Button>
          </form>
          {searchError ? (
            <div className="px-4 pb-4"><FormError>{searchError}</FormError></div>
          ) : null}
          {hits ? (
            hits.length === 0 ? (
              <EmptyState title="No matches." body={`Nothing stored matches “${query.trim()}”.`} />
            ) : (
              <ul className="divide-y divide-line border-t border-line">
                {hits.map((hit) => {
                  const href = resultHref(hit);
                  const body = (
                    <>
                      <span className="flex flex-wrap items-center gap-2">
                        <Badge tone="quiet">{hit.kind}</Badge>
                        <span className="truncate text-[12.5px] text-ink">{clean(hit.title)}</span>
                      </span>
                      <span className="mt-1 block truncate text-[11px] leading-relaxed text-ink-3">
                        {clean(hit.snippet)}
                      </span>
                    </>
                  );
                  return (
                    <li key={`${hit.kind}-${hit.id}`}>
                      {href ? (
                        href.startsWith("/") ? (
                          <Link href={href} className="block px-4 py-3 transition-colors hover:bg-raise/60">
                            {body}
                          </Link>
                        ) : (
                          <a href={href} target="_blank" rel="noreferrer" className="block px-4 py-3 transition-colors hover:bg-raise/60">
                            {body}
                          </a>
                        )
                      ) : (
                        <div className="px-4 py-3">{body}</div>
                      )}
                    </li>
                  );
                })}
              </ul>
            )
          ) : null}
        </Panel>
      </Reveal>

      {actionNote ? (
        <p role="status" className="border border-line px-3 py-2 text-[11.5px] text-ink-2">{actionNote}</p>
      ) : null}
      {actionError ? (
        <p role="alert" className="border border-line-strong px-3 py-2 text-[11.5px] text-ink-2">{actionError}</p>
      ) : null}

      <div className="grid gap-4 lg:grid-cols-12">
        <div className="flex min-w-0 flex-col gap-4 lg:col-span-7">
          <Panel>
            <PanelHead
              label="Project doctor"
              action={
                <Button variant="quiet" onClick={doctor.reload}>
                  <ArrowClockwise size={11} weight="bold" aria-hidden />
                  Reread
                </Button>
              }
            />
            {doctor.error ? (
              <ErrorNote
                title="The doctor did not answer"
                detail={describeError(doctor.error)}
                action={<Button onClick={doctor.reload}>Try again</Button>}
              />
            ) : doctor.loading ? (
              <div className="p-4"><Skeleton className="h-32 w-full" /></div>
            ) : report ? (
              <>
                <div className="grid grid-cols-2 gap-px bg-line sm:grid-cols-4">
                  {[
                    ["database", report.databaseOk ? "ok" : "unreachable"],
                    ["migrations", report.migrationsCurrent ? "current" : "behind"],
                    ["verify", report.verifyOk ? "clean" : `${report.verifyProblems.length} problems`],
                    ["generated", clock(report.generatedAt)],
                  ].map(([label, value]) => (
                    <div key={label} className="bg-surface px-4 py-3">
                      <p className="gutter">{label}</p>
                      <p className="mono-num mt-1 truncate text-[11px] text-ink-2">{value}</p>
                    </div>
                  ))}
                </div>

                <div className="border-t border-line p-4">
                  <p className="gutter mb-2">Counts</p>
                  <div className="flex flex-wrap gap-x-4 gap-y-2">
                    {Object.entries(report.counts).map(([key, value]) => (
                      <span key={key} className="font-mono text-[10px] uppercase tracking-[0.08em] text-ink-3">
                        {key} <span className="mono-num text-ink-2">{value}</span>
                      </span>
                    ))}
                  </div>
                </div>

                {report.missingOcrTools.length > 0 ? (
                  <div className="border-t border-line px-4 py-3">
                    <p className="gutter mb-1">Scanned-document OCR unavailable</p>
                    <p className="text-[11.5px] leading-relaxed text-ink-2">
                      Missing on this machine:{" "}
                      <span className="mono-num">{report.missingOcrTools.join(", ")}</span>. Scanned PDFs
                      and images return an honest unavailable result until these are installed
                      (Tesseract + Poppler).
                    </p>
                  </div>
                ) : null}

                {report.verifyProblems.length > 0 ? (
                  <ul className="divide-y divide-line border-t border-line">
                    {report.verifyProblems.map((problem) => (
                      <li key={problem} className="flex items-start gap-2 px-4 py-2.5">
                        <WarningCircle size={12} className="mt-0.5 shrink-0 text-ink-3" aria-hidden />
                        <span className="text-[11.5px] leading-relaxed text-ink-2">{clean(problem)}</span>
                      </li>
                    ))}
                  </ul>
                ) : (
                  <div className="flex items-center gap-2 border-t border-line px-4 py-3">
                    <CheckCircle size={13} className="text-ink-3" aria-hidden />
                    <span className="text-[11.5px] text-ink-3">No verification problems.</span>
                  </div>
                )}

                <div className="flex flex-wrap gap-2 border-t border-line p-4">
                  <Button onClick={() => void runAction("verify")} disabled={actionBusy !== null}>
                    {actionBusy === "verify" ? "Verifying…" : "Run verify"}
                  </Button>
                  <Button onClick={() => void runAction("backup", true)} disabled={actionBusy !== null}>
                    {actionBusy === "backup" ? "Backing up…" : "Back up database"}
                  </Button>
                  <Button
                    onClick={() => void runAction("retry_failed_jobs", true)}
                    disabled={actionBusy !== null || report.jobIssues.length === 0}
                  >
                    Retry failed jobs
                  </Button>
                </div>
              </>
            ) : null}
          </Panel>

          <Panel>
            <PanelHead
              label="Recent audit entries"
              action={<span className="mono-num text-[10px] text-ink-3">{(audit.data ?? []).length}</span>}
            />
            {audit.error ? (
              <ErrorNote title="Audit did not load" detail={describeError(audit.error)} />
            ) : audit.loading ? (
              <SkeletonRows rows={4} />
            ) : (audit.data ?? []).length === 0 ? (
              <EmptyState title="No audit entries." body="Nothing has written a tracked change yet." />
            ) : (
              <ul className="divide-y divide-line">
                {(audit.data ?? []).map((entry) => (
                  <li key={entry.id} className="flex flex-wrap items-baseline gap-x-3 gap-y-1 px-4 py-2.5">
                    <span className="mono-num text-[9.5px] text-ink-3">{clock(entry.at)}</span>
                    <span className="text-[12px] text-ink">{clean(entry.action)}</span>
                    <span className="font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">
                      {clean(entry.entity)} · {clean(entry.actor)}
                    </span>
                  </li>
                ))}
              </ul>
            )}
          </Panel>
        </div>

        <div className="flex min-w-0 flex-col gap-4 lg:col-span-5">
          <Panel>
            <PanelHead label="Issues" />
            {doctor.loading ? (
              <div className="p-4"><Skeleton className="h-20 w-full" /></div>
            ) : !report ? (
              <p className="p-4 text-[12px] text-ink-3">The report is unavailable.</p>
            ) : report.sourceIssues.length === 0 && report.jobIssues.length === 0 ? (
              <div className="flex items-center gap-2 px-4 py-4">
                <CheckCircle size={13} className="text-ink-3" aria-hidden />
                <span className="text-[11.5px] text-ink-3">No source or job issues.</span>
              </div>
            ) : (
              <ul className="divide-y divide-line">
                {report.sourceIssues.map((issue) => (
                  <li key={issue.id} className="px-4 py-3">
                    <div className="flex flex-wrap items-center gap-2">
                      <Badge tone={issue.health === "failing" ? "solid" : "line"}>{issue.health}</Badge>
                      <span className="truncate text-[12px] text-ink">{clean(issue.name)}</span>
                    </div>
                    <p className="mt-1 font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">
                      {issue.consecutiveFailures} consecutive failures
                    </p>
                    {issue.lastError ? (
                      <p className="mt-1 text-[11px] leading-relaxed text-ink-2">{clean(issue.lastError)}</p>
                    ) : null}
                  </li>
                ))}
                {report.jobIssues.map((job) => (
                  <li key={job.id} className="px-4 py-3">
                    <div className="flex flex-wrap items-center gap-2">
                      <Badge tone={job.state === "failed" ? "solid" : "line"}>{job.state}</Badge>
                      <span className="text-[12px] text-ink">{clean(job.kind)}</span>
                    </div>
                    <p className="mt-1 font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">
                      {job.attempts} attempts
                    </p>
                  </li>
                ))}
              </ul>
            )}
            <div className="border-t border-line p-4">
              <p className="gutter mb-2">Last warnings</p>
              {report && report.log.lines.length > 0 ? (
                <ul className="flex flex-col gap-1.5">
                  {report.log.lines.slice(0, 5).map((line, index) => (
                    <li key={`${line.at}-${index}`} className="font-mono text-[9.5px] leading-relaxed text-ink-3">
                      {clean(line.level)} · {clean(line.message)}
                    </li>
                  ))}
                </ul>
              ) : (
                <p className="text-[11px] text-ink-3">No warning lines were readable.</p>
              )}
            </div>
          </Panel>

          <Panel>
            <PanelHead
              label="Digest preview"
              action={
                <div className="flex gap-1">
                  {(["daily", "weekly"] as const).map((kind) => (
                    <button
                      key={kind}
                      type="button"
                      onClick={() => void loadDigest(kind)}
                      aria-pressed={preview === kind}
                      className={cn(
                        "h-7 border px-2 font-mono text-[9px] uppercase tracking-[0.1em]",
                        preview === kind
                          ? "border-accent bg-accent text-accent-ink"
                          : "border-line text-ink-3 hover:text-ink",
                      )}
                    >
                      {kind}
                    </button>
                  ))}
                </div>
              }
            />
            {digest.error ? (
              <ErrorNote title="The digest did not build" detail={describeError(digest.error)} />
            ) : digest.loading ? (
              <div className="p-4"><Skeleton className="h-24 w-full" /></div>
            ) : digestData ? (
              <>
                <div className="border-b border-line px-4 py-3">
                  <p className="text-[12.5px] text-ink">{digestData.title}</p>
                  <p className="mt-1 font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
                    {digestData.items.length} items · {clock(digestData.generatedAt)}
                  </p>
                </div>
                {digestData.items.length === 0 ? (
                  <p className="px-4 py-4 text-[11.5px] text-ink-3">Nothing to send in this window.</p>
                ) : (
                  <ul className="divide-y divide-line">
                    {digestData.items.slice(0, 8).map((item) => (
                      <li key={`${item.url}-${item.label}`} className="px-4 py-2.5">
                        <a href={item.url} target="_blank" rel="noreferrer" className="block truncate text-[11.5px] text-ink-2 hover:text-ink">
                          {clean(item.label)}
                        </a>
                        {item.detail ? (
                          <span className="mt-0.5 block font-mono text-[9px] uppercase tracking-[0.08em] text-ink-3">
                            {clean(item.detail)}
                          </span>
                        ) : null}
                      </li>
                    ))}
                  </ul>
                )}
              </>
            ) : (
              <div className="px-4 py-4">
                <p className="text-[11.5px] text-ink-3">Choose a digest window to preview it.</p>
              </div>
            )}
            <div className="flex flex-col gap-2 border-t border-line p-4">
              <Field label="Test channel">
                <Select value={channel} onChange={(event) => setChannel(event.target.value)}>
                  {["telegram", "discord", "ntfy", "email", "in_app"].map((item) => (
                    <option key={item} value={item}>{item}</option>
                  ))}
                </Select>
              </Field>
              <div className="flex flex-wrap items-center gap-2">
                <Button onClick={() => void sendTest()} disabled={notifyBusy}>
                  {notifyBusy ? "Sending…" : "Send test"}
                </Button>
                <span className="font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
                  only configured channels can deliver
                </span>
              </div>
            </div>
          </Panel>

          <Panel>
            <PanelHead
              label="Delivery history"
              action={<span className="mono-num text-[10px] text-ink-3">{(deliveries.data ?? []).length}</span>}
            />
            {deliveries.error ? (
              <ErrorNote title="Deliveries did not load" detail={describeError(deliveries.error)} />
            ) : deliveries.loading ? (
              <div className="p-4"><Skeleton className="h-16 w-full" /></div>
            ) : (deliveries.data ?? []).length === 0 ? (
              <p className="px-4 py-4 text-[11.5px] text-ink-3">No notification has been attempted.</p>
            ) : (
              <ul className="divide-y divide-line">
                {(deliveries.data ?? []).slice(0, 6).map((delivery) => (
                  <li key={delivery.id} className="flex flex-wrap items-baseline gap-2 px-4 py-2.5">
                    <Badge tone={delivery.status === "sent" ? "line" : "quiet"}>{delivery.status}</Badge>
                    <span className="text-[11.5px] text-ink-2">{delivery.channel}</span>
                    <span className="ml-auto font-mono text-[9px] uppercase tracking-[0.08em] text-ink-3">
                      {clock(delivery.sentAt)}
                    </span>
                  </li>
                ))}
              </ul>
            )}
          </Panel>
        </div>
      </div>


      <div className="grid gap-4 lg:grid-cols-12">
        <div className="min-w-0 lg:col-span-5">
          <DoctorChat />
        </div>
        <div className="flex min-w-0 flex-col gap-4 lg:col-span-7">
          <Panel>
            <PanelHead
              label="Jobs"
              action={<span className="mono-num text-[10px] text-ink-3">{jobs.data ? `${jobs.data.depth} waiting` : "—"}</span>}
            />
            {jobs.error ? (
              <ErrorNote title="Jobs did not load" detail={describeError(jobs.error)} />
            ) : jobs.loading ? (
              <div className="p-4"><Skeleton className="h-16 w-full" /></div>
            ) : (jobs.data?.jobs ?? []).length === 0 ? (
              <p className="px-4 py-4 text-[11.5px] text-ink-3">The queue is empty.</p>
            ) : (
              <ul className="divide-y divide-line">
                {(jobs.data?.jobs ?? []).slice(0, 8).map((job) => (
                  <li key={job.id} className="flex flex-wrap items-start gap-2 px-4 py-2.5">
                    <Badge tone={job.state === "failed" ? "solid" : "quiet"}>{job.state}</Badge>
                    <span className="text-[11.5px] text-ink-2">{job.kind}</span>
                    <span className="ml-auto font-mono text-[9px] uppercase tracking-[0.08em] text-ink-3">
                      {job.attempts} attempt{job.attempts === 1 ? "" : "s"} · {clock(job.runAt)}
                    </span>
                    {job.lastError ? <p className="w-full text-[10.5px] leading-relaxed text-ink-2">{clean(job.lastError)}</p> : null}
                  </li>
                ))}
              </ul>
            )}
          </Panel>
          <Panel>
            <PanelHead
              label="Rejected rows"
              action={<span className="mono-num text-[10px] text-ink-3">{(rejects.data ?? []).length}</span>}
            />
            {rejects.error ? (
              <ErrorNote title="Rejected rows did not load" detail={describeError(rejects.error)} />
            ) : rejects.loading ? (
              <div className="p-4"><Skeleton className="h-16 w-full" /></div>
            ) : (rejects.data ?? []).length === 0 ? (
              <p className="px-4 py-4 text-[11.5px] text-ink-3">No source row has been rejected.</p>
            ) : (
              <ul className="divide-y divide-line">
                {(rejects.data ?? []).slice(0, 8).map((reject) => (
                  <li key={reject.id} className="px-4 py-2.5">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">{reject.reason}</span>
                      <span className="ml-auto font-mono text-[9px] text-ink-3">{clock(reject.at)}</span>
                    </div>
                    {reject.detail ? <p className="mt-1 text-[11px] leading-relaxed text-ink-2">{clean(reject.detail)}</p> : null}
                  </li>
                ))}
              </ul>
            )}
          </Panel>
        </div>
      </div>

      <div className="flex flex-wrap items-start gap-2">
        <Gutter>
          Actions marked as changing data ask for confirmation. The doctor never edits a
          source or a job without one.
        </Gutter>
        <FormNotice>Log lines are truncated for display and have identifiers redacted.</FormNotice>
      </div>
    </div>
  );
}
