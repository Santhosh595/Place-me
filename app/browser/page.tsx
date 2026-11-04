"use client";

import { useEffect, useMemo, useState } from "react";
import Image from "next/image";
import {
  ArrowSquareOut,
  CheckCircle,
  Clock,
  Globe,
  LinkSimple,
  ShieldCheck,
  WarningCircle,
} from "@phosphor-icons/react";
import {
  api,
  describeError,
  type Application,
  type BrowserDraft,
  type BrowserQueueJob,
  type BrowserSite,
  type BrowserSubmitResult,
} from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { Reveal } from "@/components/motion/primitives";
import {
  Badge,
  Button,
  EmptyState,
  ErrorNote,
  Panel,
  PanelHead,
  Skeleton,
} from "@/components/ui/kit";

const SITE_DEFAULT: Record<string, string> = {
  greenhouse: "https://boards.greenhouse.io/",
  lever: "https://jobs.lever.co/",
  ashby: "https://jobs.ashbyhq.com/",
  workday: "",
};

function appLabel(item: Application): string {
  const company = item.companyNameKnown ? item.companyName : item.company;
  return `${item.role} · ${company}`;
}

function missingLabels(draft: BrowserDraft): string[] {
  if (!Array.isArray(draft.missing)) return [];
  return draft.missing.map((item) => item.label.replace(/\*+$/, "").trim()).filter(Boolean);
}

function queueStateTone(state: string): "solid" | "line" | "quiet" {
  if (state === "done") return "solid";
  if (state === "queued" || state === "running") return "line";
  return "quiet";
}

function savedLabel(value: string | null): string {
  if (!value) return "saved";
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? "saved" : date.toLocaleString();
}

function SiteRow({
  site,
  onChanged,
}: {
  site: BrowserSite;
  onChanged: () => void;
}) {
  const [url, setUrl] = useState(SITE_DEFAULT[site.id] ?? "");
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);

  async function start() {
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      await api.browserStartLogin(site.id, url);
      setNote("A separate Chrome window is open. Sign in there, then press Finish connection.");
      onChanged();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  async function finish() {
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      await api.browserCompleteLogin(site.id);
      setNote("Session encrypted and saved.");
      setOpen(false);
      onChanged();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  async function disconnect() {
    if (!window.confirm(`Remove the saved ${site.label} session and close any open login window?`)) return;
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      await api.browserDisconnect(site.id);
      setNote("Session removed.");
      onChanged();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="border-b border-line px-4 py-4 last:border-b-0">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0">
          <div className="flex items-center gap-2">
            <p className="text-[13.5px] text-ink">{site.label}</p>
            <Badge tone={site.connected ? "solid" : "line"}>
              {site.connected ? "connected" : site.loginOpen ? "login open" : "not connected"}
            </Badge>
            {!site.submitSupported ? <Badge tone="quiet">prepare only</Badge> : null}
          </div>
          <p className="mt-1 font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">
            {site.connected
              ? `${site.origin ?? "session saved"} · ${savedLabel(site.savedAt)}`
              : "No password is stored. Sign-in is manual in a separate browser."}
          </p>
        </div>
        <div className="flex flex-wrap gap-1.5">
          {site.loginOpen ? (
            <Button variant="primary" onClick={finish} disabled={busy}>
              {busy ? "Saving…" : "Finish connection"}
            </Button>
          ) : site.connected ? (
            <Button variant="quiet" onClick={disconnect} disabled={busy}>
              Disconnect
            </Button>
          ) : (
            <Button variant="outline" onClick={() => setOpen((value) => !value)} disabled={busy}>
              {open ? "Close" : "Connect"}
            </Button>
          )}
        </div>
      </div>

      {open && !site.connected && !site.loginOpen ? (
        <div className="mt-3 flex flex-col gap-2 border-t border-line pt-3">
          <label className="flex flex-col gap-1">
            <span className="font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3">
              Sign-in page URL
            </span>
            <input
              value={url}
              onChange={(event) => setUrl(event.target.value)}
              placeholder={site.id === "workday" ? "https://company.wd1.myworkdayjobs.com/…" : SITE_DEFAULT[site.id]}
              className="h-8 w-full border border-line bg-canvas px-2 text-[12px] text-ink focus:border-accent focus:outline-none"
            />
          </label>
          <p className="text-[11px] leading-relaxed text-ink-2">
            Optional for forms that do not ask you to sign in. The URL must be on {site.label}.
          </p>
          <div className="flex gap-1.5">
            <Button variant="primary" onClick={start} disabled={busy || !url}>
              {busy ? "Opening…" : "Open sign-in window"}
            </Button>
            <Button variant="quiet" onClick={disconnect} disabled={busy}>
              Cancel
            </Button>
          </div>
        </div>
      ) : null}

      {note ? <p className="mt-2 text-[11px] leading-relaxed text-accent">{note}</p> : null}
      {error ? <p className="mt-2 text-[11px] leading-relaxed text-ink-2">{error}</p> : null}
    </div>
  );
}

function DraftCard({
  draft,
  onChanged,
  onSubmitted,
}: {
  draft: BrowserDraft;
  onChanged: () => void;
  onSubmitted: () => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<BrowserSubmitResult | null>(null);
  const missing = missingLabels(draft);
  const expired = new Date(draft.expiresAt).getTime() < Date.now();
  const application = draft.application;

  async function discard() {
    if (!window.confirm("Close this prepared application? Nothing is submitted.")) return;
    setBusy(true);
    setError(null);
    try {
      await api.browserDiscard(draft.id);
      onChanged();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  async function submit() {
    const name = application ? `${application.role} at ${application.company}` : "this application";
    if (
      !window.confirm(
        `Submit ${name} now? This clicks the real submit button on ${draft.siteLabel ?? draft.site}. Check every answer in the open browser window first.`,
      )
    ) {
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const response = await api.browserSubmit(draft.id, draft.ref);
      setResult(response);
      if (response.confirmed) onSubmitted();
      else onChanged();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Panel as="article" className="overflow-hidden">
      <div className="flex flex-wrap items-start justify-between gap-3 border-b border-line px-4 py-3">
        <div className="min-w-0">
          <p className="truncate text-[13.5px] text-ink">
            {application ? `${application.role} · ${application.company}` : draft.title}
          </p>
          <p className="mt-1 font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">
            {draft.siteLabel ?? draft.site} · {draft.status} · expires {new Date(draft.expiresAt).toLocaleTimeString()}
          </p>
        </div>
        <Badge tone={result?.confirmed ? "solid" : draft.status === "prepared" ? "line" : "quiet"}>
          {result?.confirmed ? "submitted" : expired ? "expired" : draft.status}
        </Badge>
      </div>

      {draft.screenshotUrl ? (
        <a
          href={draft.screenshotUrl}
          target="_blank"
          rel="noreferrer"
          className="block border-b border-line bg-canvas"
          aria-label="Open the full application screenshot"
        >
          <Image
            src={draft.screenshotUrl}
            alt={`Application form for ${draft.title}`}
            width={1280}
            height={900}
            unoptimized
            className="max-h-[360px] w-full object-cover object-top"
          />
        </a>
      ) : null}

      <div className="grid gap-3 px-4 py-4 lg:grid-cols-2">
        <div>
          <p className="font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3">Filled</p>
          {draft.filled && draft.filled.length > 0 ? (
            <ul className="mt-2 flex flex-col gap-1 text-[11.5px] text-ink-2">
              {draft.filled.map((label) => (
                <li key={label} className="flex items-start gap-1.5">
                  <CheckCircle size={12} weight="bold" aria-hidden className="mt-0.5 shrink-0 text-accent" />
                  {label}
                </li>
              ))}
            </ul>
          ) : (
            <p className="mt-2 text-[11.5px] text-ink-3">Nothing matched your profile automatically.</p>
          )}
        </div>
        <div>
          <p className="font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3">Still needed</p>
          {missing.length > 0 ? (
            <ul className="mt-2 flex flex-col gap-1 text-[11.5px] text-ink-2">
              {missing.map((label) => (
                <li key={label} className="flex items-start gap-1.5">
                  <WarningCircle size={12} weight="bold" aria-hidden className="mt-0.5 shrink-0 text-ink-3" />
                  {label}
                </li>
              ))}
            </ul>
          ) : (
            <p className="mt-2 text-[11.5px] text-ink-3">No required fields are empty.</p>
          )}
        </div>
      </div>

      {draft.failed && draft.failed.length > 0 ? (
        <p className="border-t border-line px-4 py-3 text-[11px] leading-relaxed text-ink-2">
          Could not fill: {draft.failed.map((item) => `${item.label} (${item.reason})`).join(", ")}
        </p>
      ) : null}
      {draft.sensitive && draft.sensitive.length > 0 ? (
        <p className="border-t border-line px-4 py-3 text-[11px] leading-relaxed text-ink-2">
          Left for you on purpose: {draft.sensitive.map((item) => item.label).join(", ")}.
        </p>
      ) : null}

      <div className="flex flex-wrap items-center justify-between gap-3 border-t border-line px-4 py-3">
        <p className="text-[11px] leading-relaxed text-ink-2">
          The browser window stays open so you can answer questions that are not in your profile.
        </p>
        <div className="flex gap-1.5">
          <a
            href={draft.screenshotUrl ?? draft.url}
            target="_blank"
            rel="noreferrer"
            className="inline-flex h-9 items-center gap-1.5 border border-line px-3 font-mono text-[10px] uppercase tracking-[0.1em] text-ink-2 hover:border-line-strong hover:text-ink"
          >
            <ArrowSquareOut size={11} weight="bold" aria-hidden />
            Screenshot
          </a>
          <Button variant="quiet" onClick={discard} disabled={busy || result?.confirmed}>
            Discard
          </Button>
          <Button variant="primary" onClick={submit} disabled={busy || expired || result?.confirmed}>
            {busy ? "Checking…" : result?.confirmed ? "Submitted" : "Check and submit"}
          </Button>
        </div>
      </div>

      {result && !result.confirmed ? (
        <p className="border-t border-line px-4 py-3 text-[11px] leading-relaxed text-ink-2">
          Not submitted: {result.reason ?? "the page did not confirm the application"}. The browser window is still open.
        </p>
      ) : null}
      {result?.confirmed ? (
        <p className="border-t border-line px-4 py-3 text-[11px] leading-relaxed text-accent">
          The page confirmed the submission, and the application is marked applied in your tracker.
        </p>
      ) : null}
      {error ? <p className="border-t border-line px-4 py-3 text-[11px] leading-relaxed text-ink-2">{error}</p> : null}
    </Panel>
  );
}

export default function BrowserPage() {
  const applications = useResource(() => api.applications());
  const status = useResource(() => api.browserStatus());
  const queue = useResource(() => api.browserQueue());
  const [applicationId, setApplicationId] = useState("");
  const [site, setSite] = useState("greenhouse");
  const [url, setUrl] = useState("");
  const [includePhone, setIncludePhone] = useState(false);
  const [busy, setBusy] = useState(false);
  const [queueBusy, setQueueBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [queueError, setQueueError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [queueNote, setQueueNote] = useState<string | null>(null);

  const rows = useMemo(() => applications.data ?? [], [applications.data]);
  const queueJobs = useMemo<BrowserQueueJob[]>(() => queue.data?.jobs ?? [], [queue.data]);
  const activeQueue = queueJobs.filter((job) => job.state === "queued" || job.state === "running").length;
  const reloadQueue = queue.reload;
  const reloadStatus = status.reload;

  useEffect(() => {
    if (activeQueue === 0) return;
    const timer = window.setInterval(() => {
      reloadQueue();
      reloadStatus();
    }, 5000);
    return () => window.clearInterval(timer);
  }, [activeQueue, reloadQueue, reloadStatus]);
  const selected = useMemo(
    () => rows.find((item) => item.id === applicationId) ?? null,
    [rows, applicationId],
  );

  useEffect(() => {
    if (!applicationId && rows.length > 0) setApplicationId(rows[0].id);
  }, [applicationId, rows]);

  useEffect(() => {
    if (!selected) return;
    const link =
      selected.links.find((value) =>
        /(greenhouse\.io|lever\.co|ashbyhq\.com|myworkdayjobs\.com)/.test(value),
      ) ?? selected.links.find((value) => value.startsWith("https://"));
    if (!link) return;
    if (link.includes("greenhouse.io")) setSite("greenhouse");
    else if (link.includes("lever.co")) setSite("lever");
    else if (link.includes("ashbyhq.com")) setSite("ashby");
    else if (link.includes("myworkdayjobs.com")) setSite("workday");
  }, [selected]);

  async function queuePrepare() {
    if (!selected) return;
    setQueueBusy(true);
    setQueueError(null);
    setQueueNote(null);
    try {
      await api.browserQueuePrepare({
        applicationId: selected.id,
        site,
        url: url.trim() || undefined,
        includePhone,
      });
      setQueueNote(
        "Queued. The background runner will open Chrome when it reaches this job, fill what it can, and leave the draft for you. It never submits.",
      );
      queue.reload();
    } catch (cause) {
      setQueueError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setQueueBusy(false);
    }
  }

  async function prepare() {
    if (!selected) return;
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      const result = await api.browserPrepare({
        applicationId: selected.id,
        site,
        url: url.trim() || undefined,
        includePhone,
      });
      const count = missingLabels(result.draft).length;
      setNote(
        count > 0
          ? "A browser window is open and the form is partly filled. Answer the remaining questions in that window, then use Check and submit."
          : "A browser window is open with the form filled. Review it, then use Check and submit.",
      );
      status.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  const drafts = status.data?.drafts ?? [];
  const sites = status.data?.sites ?? [];
  const running = status.data?.running ?? false;

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Find · browser apply"
        title={
          <>
            Fill the form.
            <br />
            You keep the last click.
          </>
        }
        lede="A dedicated Chrome window fills the application from your profile. It never stores a password, never solves a CAPTCHA, and never submits until you press the button here."
        aside={
          <div className="border-l border-line pl-6">
            <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
              {status.loading ? "—" : drafts.filter((draft) => draft.status === "prepared").length}
            </div>
            <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">open drafts</p>
          </div>
        }
      />

      <div className="grid gap-4 lg:grid-cols-12">
        <div className="flex min-w-0 flex-col gap-4 lg:col-span-7">
          <Reveal>
            <Panel>
              <PanelHead
                label="Prepare an application"
                action={<Badge tone={running ? "solid" : "line"}>{running ? "browser ready" : "not running"}</Badge>}
              />
              {applications.loading ? (
                <div className="flex flex-col gap-2 p-4">
                  <Skeleton className="h-8 w-full" />
                  <Skeleton className="h-20 w-full" />
                </div>
              ) : rows.length === 0 ? (
                <EmptyState
                  title="No applications to prepare."
                  body="Track a role first. The browser fills from the application's link, then from the opportunity it came from."
                />
              ) : (
                <div className="flex flex-col gap-3 p-4">
                  <label className="flex flex-col gap-1">
                    <span className="font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3">Application</span>
                    <select
                      value={applicationId}
                      onChange={(event) => setApplicationId(event.target.value)}
                      className="h-9 w-full border border-line bg-canvas px-2 text-[12px] text-ink focus:border-accent focus:outline-none"
                    >
                      {rows.map((item) => (
                        <option key={item.id} value={item.id}>
                          {appLabel(item)} — {item.status}
                        </option>
                      ))}
                    </select>
                  </label>
                  <div className="grid gap-2 sm:grid-cols-2">
                    <label className="flex flex-col gap-1">
                      <span className="font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3">Site</span>
                      <select
                        value={site}
                        onChange={(event) => setSite(event.target.value)}
                        className="h-9 w-full border border-line bg-canvas px-2 font-mono text-[10.5px] uppercase tracking-[0.06em] text-ink focus:border-accent focus:outline-none"
                      >
                        {sites.map((item) => (
                          <option key={item.id} value={item.id}>
                            {item.label}
                            {item.submitSupported ? "" : " (prepare only)"}
                          </option>
                        ))}
                      </select>
                    </label>
                    <label className="flex items-center gap-2 self-end pb-2">
                      <input
                        type="checkbox"
                        checked={includePhone}
                        onChange={(event) => setIncludePhone(event.target.checked)}
                        className="h-3.5 w-3.5 accent-accent"
                      />
                      <span className="text-[11px] leading-snug text-ink-2">
                        Put my phone number in the form
                      </span>
                    </label>
                  </div>
                  <label className="flex flex-col gap-1">
                    <span className="font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3">
                      Application form URL (optional)
                    </span>
                    <input
                      value={url}
                      onChange={(event) => setUrl(event.target.value)}
                      placeholder="Uses the application's link, then the opportunity URL"
                      className="h-9 w-full border border-line bg-canvas px-2 text-[12px] text-ink focus:border-accent focus:outline-none"
                    />
                  </label>
                  <div className="flex flex-wrap items-center gap-2">
                    <Button variant="primary" onClick={prepare} disabled={busy || !selected}>
                      <LinkSimple size={12} weight="bold" aria-hidden />
                      {busy ? "Opening browser…" : "Prepare in browser"}
                    </Button>
                    <Button variant="outline" onClick={queuePrepare} disabled={queueBusy || !selected}>
                      <Clock size={12} weight="bold" aria-hidden />
                      {queueBusy ? "Queueing…" : "Queue in background"}
                    </Button>
                    <Button variant="quiet" onClick={() => status.reload()} disabled={status.loading}>
                      Refresh status
                    </Button>
                  </div>
                  {note ? <p className="text-[11.5px] leading-relaxed text-accent">{note}</p> : null}
                  {queueNote ? <p className="text-[11.5px] leading-relaxed text-accent">{queueNote}</p> : null}
                  {error ? <p className="text-[11.5px] leading-relaxed text-ink-2">{error}</p> : null}
                  {queueError ? <p className="text-[11.5px] leading-relaxed text-ink-2">{queueError}</p> : null}
                </div>
              )}
            </Panel>
          </Reveal>

          <Reveal delay={0.05}>
            <Panel>
              <PanelHead
                label="Background queue"
                action={
                  <div className="flex items-center gap-2">
                    <Badge tone={activeQueue > 0 ? "line" : "quiet"}>
                      {activeQueue > 0 ? `${activeQueue} active` : "idle"}
                    </Badge>
                    <Button variant="quiet" onClick={() => queue.reload()} disabled={queue.loading}>
                      Refresh
                    </Button>
                  </div>
                }
              />
              <div className="gutter">
                <p className="text-[11.5px] leading-relaxed text-ink-2">
                  A queued job runs in this same local process and opens Chrome when it starts. It fills the
                  form and leaves the draft for you; it never clicks submit. Keep this computer awake and the
                  browser worker available.
                </p>
              </div>
              {queue.error ? (
                <p className="border-t border-line px-4 py-3 text-[11px] leading-relaxed text-ink-2">
                  {describeError(queue.error)}
                </p>
              ) : queue.loading ? (
                <div className="p-4">
                  <Skeleton className="h-16 w-full" />
                </div>
              ) : queueJobs.length === 0 ? (
                <p className="border-t border-line px-4 py-3 text-[11.5px] leading-relaxed text-ink-3">
                  Nothing has been queued yet.
                </p>
              ) : (
                <div className="flex flex-col">
                  {queueJobs.slice(0, 6).map((job) => {
                    const app = rows.find((item) => item.id === job.payload.applicationId);
                    return (
                      <div
                        key={job.id}
                        className="flex flex-wrap items-start justify-between gap-2 border-t border-line px-4 py-3"
                      >
                        <div className="min-w-0">
                          <p className="truncate text-[12px] text-ink">
                            {app ? appLabel(app) : job.payload.applicationId ?? "application"}
                          </p>
                          <p className="mt-0.5 font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
                            {job.payload.site ?? "site"} · attempts {job.attempts}
                          </p>
                          {job.lastError ? (
                            <p className="mt-1 text-[11px] leading-relaxed text-ink-2">{job.lastError}</p>
                          ) : null}
                        </div>
                        <Badge tone={queueStateTone(job.state)}>{job.state}</Badge>
                      </div>
                    );
                  })}
                </div>
              )}
            </Panel>
          </Reveal>

          <Reveal delay={0.08}>
            <div className="flex flex-col gap-4">
              <div className="flex items-end justify-between gap-3">
                <h2 className="font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
                  Prepared applications
                </h2>
                <Badge tone="quiet">{drafts.length} total</Badge>
              </div>
              {status.error ? (
                <ErrorNote
                  title="The browser status did not load"
                  detail={describeError(status.error)}
                  action={<Button onClick={() => status.reload()}>Try again</Button>}
                />
              ) : status.loading ? (
                <Skeleton className="h-40 w-full" />
              ) : drafts.length === 0 ? (
                <Panel>
                  <EmptyState
                    title="No prepared applications."
                    body="Prepare one above. Nothing is submitted from this page until you confirm it."
                  />
                </Panel>
              ) : (
                drafts.map((draft) => (
                  <DraftCard
                    key={draft.id}
                    draft={draft}
                    onChanged={() => {
                      status.reload();
                      applications.reload();
                    }}
                    onSubmitted={() => applications.reload()}
                  />
                ))
              )}
            </div>
          </Reveal>
        </div>

        <div className="flex min-w-0 flex-col gap-4 lg:col-span-5">
          <Reveal delay={0.08}>
            <Panel>
              <PanelHead
                label="Sessions"
                action={<Badge tone="quiet">{sites.filter((item) => item.connected).length} saved</Badge>}
              />
              <div className="gutter">
                <p className="text-[11.5px] leading-relaxed text-ink-2">
                  Sign in only when the form asks you to. Cookies are encrypted before they reach disk; passwords are never
                  read or stored.{" "}
                  {status.data?.keySource === "os-keyring"
                    ? "The key lives in the OS keyring."
                    : status.data?.keySource === "key-file-0600"
                      ? "The OS keyring was unavailable, so the key is a 0600 file beside the vault. That is weaker."
                      : "The key is loaded when a session is first used."}
                </p>
              </div>
              {sites.map((item) => (
                <SiteRow key={item.id} site={item} onChanged={() => status.reload()} />
              ))}
            </Panel>
          </Reveal>

          <Reveal delay={0.12}>
            <Panel>
              <PanelHead label="Security boundary" action={<ShieldCheck size={15} weight="bold" aria-hidden />} />
              <div className="flex flex-col gap-3 px-4 py-4 text-[11.5px] leading-relaxed text-ink-2">
                <p className="flex items-start gap-2">
                  <Globe size={13} weight="bold" aria-hidden className="mt-0.5 shrink-0 text-ink-3" />
                  Only Greenhouse, Lever, Ashby and Workday hosts are allowed. Requests to loopback, private and link-local
                  addresses are blocked.
                </p>
                <p>
                  A submit is a separate, explicit action. CAPTCHAs, expired postings and empty required fields stop the run
                  instead of guessing. Workday is prepare-only for now.
                </p>
                <p className="text-ink-3">
                  Job sites can change their forms or forbid automation. This is a local assistant, not a guarantee against a
                  restricted account. Use it on your own applications only.
                </p>
              </div>
            </Panel>
          </Reveal>
        </div>
      </div>
    </div>
  );
}
