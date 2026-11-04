"use client";

import Image from "next/image";
import { useEffect, useMemo, useState } from "react";
import {
  ArrowSquareOut,
  CheckCircle,
  Globe,
  LockKey,
  ShieldCheck,
  WarningCircle,
} from "@phosphor-icons/react";
import {
  api,
  describeError,
  type PrivateBrowserAction,
  type PrivateBrowserAudit,
  type PrivateBrowserRun,
  type PrivateBrowserSite,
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

const AUDIT_LABEL: Record<string, string> = {
  "private-login-open": "sign-in window opened",
  "private-login-saved": "session encrypted",
  "private-disconnect": "session removed",
  "private-open": "run opened",
  "private-read": "page read",
  "private-action-proposed": "action waiting",
  "private-action-approved": "action approved",
  "private-action-rejected": "action rejected",
  "private-action-failed": "action failed",
  "private-agent-access": "agent access changed",
  "private-close": "run closed",
};

function savedLabel(value: string | null): string {
  if (!value) return "saved";
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? "saved" : date.toLocaleString();
}

function pendingLabel(action: PrivateBrowserAction): string {
  if (action.action === "navigate") return `Go to ${action.url ?? "a page"}`;
  if (action.action === "click") return `Click ${action.selector ?? action.text ?? "an element"}`;
  if (action.action === "type") {
    return `Type “${action.valuePreview ?? ""}” into ${action.selector ?? action.text ?? "a field"}`;
  }
  if (action.action === "press") return `Press ${action.key ?? "a key"}`;
  if (action.action === "scroll") return `Scroll ${action.amount ?? 700}px`;
  return action.action;
}

function SiteRow({
  site,
  onChanged,
}: {
  site: PrivateBrowserSite;
  onChanged: () => void;
}) {
  const [url, setUrl] = useState(site.startUrl);
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);

  async function start() {
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      await api.privateBrowserStartLogin(site.id, url);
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
      await api.privateBrowserCompleteLogin(site.id);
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
    if (!window.confirm(`Remove the saved ${site.label} session and close any open sign-in window?`)) {
      return;
    }
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      await api.privateBrowserDisconnect(site.id);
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
              {site.connected ? "connected" : site.loginOpen ? "sign-in open" : "not connected"}
            </Badge>
          </div>
          <p className="mt-1 font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">
            {site.connected
              ? `${site.origin ?? "session saved"} · ${savedLabel(site.savedAt)}`
              : "No password is stored. Sign in manually in a separate browser."}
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
              className="h-8 w-full border border-line bg-canvas px-2 text-[12px] text-ink focus:border-accent focus:outline-none"
            />
          </label>
          <p className="text-[11px] leading-relaxed text-ink-2">
            The URL must be on {site.label}. Passwords are typed only into the Chrome window, never
            into this page.
          </p>
          <div className="flex gap-1.5">
            <Button variant="primary" onClick={start} disabled={busy || !url}>
              {busy ? "Opening…" : "Open sign-in window"}
            </Button>
            <Button variant="quiet" onClick={() => setOpen(false)} disabled={busy}>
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

function RunCard({ run, onChanged }: { run: PrivateBrowserRun; onChanged: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const expired = new Date(run.expiresAt).getTime() < Date.now();

  async function toggleAgentAccess() {
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      await api.privateBrowserSetAgentAccess(run.id, !run.agentAccess);
      setNote(run.agentAccess ? "Agent access revoked." : "Agent access enabled.");
      onChanged();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  async function refresh() {
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      await api.privateBrowserGetRun(run.id);
      onChanged();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  async function close() {
    if (!window.confirm("Close this private browser window? Nothing is submitted by closing it.")) {
      return;
    }
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      await api.privateBrowserClose(run.id);
      onChanged();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  async function decide(action: PrivateBrowserAction, approve: boolean) {
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      await api.privateBrowserApprove(run.id, action.id, approve);
      setNote(approve ? "Action approved and run once." : "Action rejected.");
      onChanged();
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
          <p className="truncate text-[13.5px] text-ink">{run.title || run.finalUrl}</p>
          <p className="mt-1 truncate font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">
            {run.siteLabel} · {run.finalUrl} · expires {new Date(run.expiresAt).toLocaleTimeString()}
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-1.5">
          <Badge tone={run.agentAccess ? "solid" : "quiet"}>
            {run.agentAccess ? "agent access" : "agent off"}
          </Badge>
          {run.pendingAction ? <Badge tone="line">approval waiting</Badge> : null}
          {expired ? <Badge tone="quiet">expired</Badge> : null}
        </div>
      </div>

      {run.screenshotUrl ? (
        <a
          href={run.screenshotUrl}
          target="_blank"
          rel="noreferrer"
          className="block border-b border-line bg-canvas"
          aria-label="Open the full private browser screenshot"
        >
          <Image
            src={run.screenshotUrl}
            alt={`Private browser page for ${run.title}`}
            width={1280}
            height={900}
            unoptimized
            className="max-h-[340px] w-full object-cover object-top"
          />
        </a>
      ) : null}

      {run.pendingAction ? (
        <div className="border-b border-line bg-raise/40 px-4 py-3">
          <div className="flex items-start gap-2">
            <WarningCircle size={14} weight="bold" aria-hidden className="mt-0.5 shrink-0 text-ink" />
            <div className="min-w-0 flex-1">
              <p className="text-[12px] text-ink">{pendingLabel(run.pendingAction)}</p>
              <p className="mt-1 text-[11px] leading-relaxed text-ink-2">
                Reason: {run.pendingAction.reason}
              </p>
            </div>
          </div>
          <div className="mt-3 flex flex-wrap gap-1.5">
            <Button
              variant="primary"
              onClick={() => decide(run.pendingAction!, true)}
              disabled={busy}
            >
              {busy ? "Running…" : "Approve once"}
            </Button>
            <Button
              variant="quiet"
              onClick={() => decide(run.pendingAction!, false)}
              disabled={busy}
            >
              Reject
            </Button>
          </div>
        </div>
      ) : null}

      <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
        <p className="text-[11px] leading-relaxed text-ink-2">
          The Chrome window stays open. Every mutating agent action waits here for your approval.
        </p>
        <div className="flex flex-wrap gap-1.5">
          <a
            href={run.screenshotUrl ?? run.finalUrl}
            target="_blank"
            rel="noreferrer"
            className="inline-flex h-9 items-center gap-1.5 border border-line px-3 font-mono text-[10px] uppercase tracking-[0.1em] text-ink-2 hover:border-line-strong hover:text-ink"
          >
            <ArrowSquareOut size={11} weight="bold" aria-hidden />
            Screenshot
          </a>
          <Button variant="outline" onClick={refresh} disabled={busy || expired}>
            Refresh
          </Button>
          <Button variant="outline" onClick={toggleAgentAccess} disabled={busy || expired}>
            {run.agentAccess ? "Turn agent off" : "Allow agent"}
          </Button>
          <Button variant="quiet" onClick={close} disabled={busy}>
            Close
          </Button>
        </div>
      </div>

      {note ? <p className="border-t border-line px-4 py-3 text-[11px] leading-relaxed text-accent">{note}</p> : null}
      {error ? <p className="border-t border-line px-4 py-3 text-[11px] leading-relaxed text-ink-2">{error}</p> : null}
    </Panel>
  );
}

function AuditRow({ entry }: { entry: PrivateBrowserAudit }) {
  return (
    <div className="flex flex-wrap items-start justify-between gap-2 border-b border-line px-4 py-3 last:border-b-0">
      <div className="min-w-0">
        <p className="text-[12px] text-ink">{AUDIT_LABEL[entry.event] ?? entry.event}</p>
        <p className="mt-0.5 font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
          {entry.site ?? "browser"} {entry.action ? `· ${entry.action}` : ""}
          {entry.reason ? ` · ${entry.reason}` : ""}
        </p>
      </div>
      <span className="font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
        {new Date(entry.at).toLocaleTimeString()}
      </span>
    </div>
  );
}

export default function PrivateBrowserPage() {
  const status = useResource(() => api.privateBrowserStatus());
  const [site, setSite] = useState("");
  const [url, setUrl] = useState("");
  const [agentAccess, setAgentAccess] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);

  const data = status.data;
  const reloadStatus = status.reload;
  const sites = useMemo(() => data?.sites ?? [], [data]);
  const runs = useMemo(() => data?.runs ?? [], [data]);
  const audit = useMemo(() => data?.audit ?? [], [data]);
  const connected = useMemo(() => sites.filter((item) => item.connected), [sites]);
  const selected = useMemo(
    () => sites.find((item) => item.id === site) ?? null,
    [site, sites],
  );
  const selectedId = selected?.id;
  const selectedStartUrl = selected?.startUrl;
  const loginOpen = sites.some((item) => item.loginOpen);

  useEffect(() => {
    if (!site && sites.length > 0) setSite(sites[0].id);
  }, [site, sites]);

  useEffect(() => {
    if (selectedStartUrl) setUrl(selectedStartUrl);
  }, [selectedId, selectedStartUrl]);

  useEffect(() => {
    if (runs.length === 0 && !loginOpen) return;
    const timer = window.setInterval(() => reloadStatus(), 5000);
    return () => window.clearInterval(timer);
  }, [runs.length, loginOpen, reloadStatus]);

  async function openRun() {
    if (!selected) return;
    if (!selected.connected) {
      setError(`Connect ${selected.label} first, then open a run.`);
      return;
    }
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      await api.privateBrowserOpenRun({
        site: selected.id,
        url: url.trim() || selected.startUrl,
        agentAccess,
      });
      setNote(
        agentAccess
          ? "Run opened with agent access. Mutating agent actions still wait for your approval here."
          : "Run opened with agent access off. You can turn it on when you are ready.",
      );
      status.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Find · private browser"
        title={
          <>
            A signed-in browser.
            <br />
            You approve every move.
          </>
        }
        lede="Keep LinkedIn and X sessions in an encrypted local vault. Open a visible Chrome window for the agent, and approve each click, keystroke or navigation before it runs."
        aside={
          <div className="border-l border-line pl-6">
            <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
              {status.loading ? "—" : runs.length}
            </div>
            <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">open runs</p>
          </div>
        }
      />

      <div className="grid gap-4 lg:grid-cols-12">
        <div className="flex min-w-0 flex-col gap-4 lg:col-span-7">
          <Reveal>
            <Panel>
              <PanelHead
                label="Open a private run"
                action={
                  <Badge tone={status.data?.running ? "solid" : "line"}>
                    {status.data?.running ? "worker ready" : "not running"}
                  </Badge>
                }
              />
              {status.loading ? (
                <div className="flex flex-col gap-2 p-4">
                  <Skeleton className="h-8 w-full" />
                  <Skeleton className="h-20 w-full" />
                </div>
              ) : sites.length === 0 ? (
                <EmptyState
                  title="No private sites are available."
                  body="The local browser worker did not report LinkedIn or X. Check that Node and Chrome are installed."
                />
              ) : (
                <div className="flex flex-col gap-3 p-4">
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
                            {item.connected ? "" : " (connect first)"}
                          </option>
                        ))}
                      </select>
                    </label>
                    <label className="flex items-center gap-2 self-end pb-2">
                      <input
                        type="checkbox"
                        checked={agentAccess}
                        onChange={(event) => setAgentAccess(event.target.checked)}
                        className="h-3.5 w-3.5 accent-accent"
                      />
                      <span className="text-[11px] leading-snug text-ink-2">
                        Let the agent propose actions
                      </span>
                    </label>
                  </div>
                  <label className="flex flex-col gap-1">
                    <span className="font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3">
                      Page URL
                    </span>
                    <input
                      value={url}
                      onChange={(event) => setUrl(event.target.value)}
                      placeholder={selected?.startUrl ?? "https://"}
                      className="h-9 w-full border border-line bg-canvas px-2 text-[12px] text-ink focus:border-accent focus:outline-none"
                    />
                  </label>
                  <div className="flex flex-wrap items-center gap-2">
                    <Button
                      variant="primary"
                      onClick={openRun}
                      disabled={busy || !selected || !selected.connected}
                    >
                      <LockKey size={12} weight="bold" aria-hidden />
                      {busy ? "Opening…" : "Open private run"}
                    </Button>
                    <Button variant="quiet" onClick={() => status.reload()} disabled={status.loading}>
                      Refresh status
                    </Button>
                  </div>
                  {connected.length === 0 ? (
                    <p className="text-[11.5px] leading-relaxed text-ink-2">
                      Connect a site on the right first. The sign-in window is where you type the
                      password; this page never sees it.
                    </p>
                  ) : null}
                  {note ? <p className="text-[11.5px] leading-relaxed text-accent">{note}</p> : null}
                  {error ? <p className="text-[11.5px] leading-relaxed text-ink-2">{error}</p> : null}
                </div>
              )}
            </Panel>
          </Reveal>

          <Reveal delay={0.05}>
            <div className="flex flex-col gap-4">
              <div className="flex items-end justify-between gap-3">
                <h2 className="font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
                  Open private runs
                </h2>
                <Badge tone="quiet">{runs.length} total</Badge>
              </div>
              {status.error ? (
                <ErrorNote
                  title="The private browser status did not load"
                  detail={describeError(status.error)}
                  action={<Button onClick={() => status.reload()}>Try again</Button>}
                />
              ) : runs.length === 0 ? (
                <Panel>
                  <EmptyState
                    title="No private browser is open."
                    body="Connect a site, open a run, then decide whether the agent may propose actions. Nothing runs without your approval."
                  />
                </Panel>
              ) : (
                runs.map((run) => <RunCard key={run.id} run={run} onChanged={() => status.reload()} />)
              )}
            </div>
          </Reveal>
        </div>

        <div className="flex min-w-0 flex-col gap-4 lg:col-span-5">
          <Reveal delay={0.08}>
            <Panel>
              <PanelHead
                label="Private sessions"
                action={<Badge tone="quiet">{connected.length} saved</Badge>}
              />
              <div className="gutter">
                <p className="text-[11.5px] leading-relaxed text-ink-2">
                  Sign in manually. The saved cookies are encrypted before they reach disk, and the
                  key stays in the OS keyring when one is available.{" "}
                  {status.data?.keySource === "key-file-0600"
                    ? "The keyring was unavailable, so this install uses a 0600 key file. That is weaker."
                    : null}
                </p>
              </div>
              {sites.map((item) => (
                <SiteRow key={item.id} site={item} onChanged={() => status.reload()} />
              ))}
            </Panel>
          </Reveal>

          <Reveal delay={0.12}>
            <Panel>
              <PanelHead label="Recent browser audit" action={<ShieldCheck size={15} weight="bold" aria-hidden />} />
              {audit.length === 0 ? (
                <p className="border-t border-line px-4 py-4 text-[11.5px] leading-relaxed text-ink-3">
                  No private browser actions yet.
                </p>
              ) : (
                <div className="border-t border-line">
                  {audit.slice(0, 8).map((entry, index) => (
                    <AuditRow key={`${entry.at}-${entry.event}-${index}`} entry={entry} />
                  ))}
                </div>
              )}
            </Panel>
          </Reveal>

          <Reveal delay={0.16}>
            <Panel>
              <PanelHead label="Security boundary" action={<CheckCircle size={15} weight="bold" aria-hidden />} />
              <div className="flex flex-col gap-3 px-4 py-4 text-[11.5px] leading-relaxed text-ink-2">
                <p className="flex items-start gap-2">
                  <Globe size={13} weight="bold" aria-hidden className="mt-0.5 shrink-0 text-ink-3" />
                  Only LinkedIn and X hosts are allowed. Every navigation is re-checked, and private
                  or link-local addresses are blocked.
                </p>
                <p>
                  Agent access is off by default. A mutating action waits for Approve once; the worker
                  refuses password, one-time-code, payment and file fields for typing.
                </p>
                <p className="text-ink-3">
                  Screenshots contain account data. They stay under the local data directory with
                  0600 permissions and are served only through the authenticated API.
                </p>
              </div>
            </Panel>
          </Reveal>
        </div>
      </div>
    </div>
  );
}
