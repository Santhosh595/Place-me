"use client";

import { useEffect, useState, type ReactNode } from "react";
import { CheckCircle, EnvelopeSimple, WarningCircle } from "@phosphor-icons/react";
import { api, describeError, type GmailMessage } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { Reveal } from "@/components/motion/primitives";
import {
  Badge,
  Button,
  ErrorNote,
  Gutter,
  Panel,
  PanelHead,
  Skeleton,
} from "@/components/ui/kit";
import { Field, Input } from "@/components/ui/form";

function Step({ number, title, children }: { number: string; title: string; children: ReactNode }) {
  return (
    <li className="flex gap-3 border-b border-line px-4 py-3 last:border-b-0">
      <span className="mono-num w-5 shrink-0 pt-0.5 text-[11px] text-ink-3">{number}</span>
      <div className="min-w-0">
        <p className="text-[12.5px] text-ink">{title}</p>
        <div className="mt-1 text-[11.5px] leading-relaxed text-ink-2">{children}</div>
      </div>
    </li>
  );
}

export default function IntegrationsPage() {
  const gmail = useResource(() => api.gmailStatus());
  const status = gmail.data;
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [clientId, setClientId] = useState("");
  const [clientSecret, setClientSecret] = useState("");
  const [redirectUri, setRedirectUri] = useState("");
  const [mail, setMail] = useState<GmailMessage[] | null>(null);
  const [mailBusy, setMailBusy] = useState(false);
  const [mailError, setMailError] = useState<string | null>(null);

  useEffect(() => {
    const params = new URLSearchParams(window.location.search);
    if (params.get("gmail") === "connected") {
      setNotice("Gmail is connected. The read-only token is stored on this machine.");
    }
  }, []);

  useEffect(() => {
    if (!status) return;
    setClientId(status.clientId ?? "");
    setRedirectUri(status.redirectUri ?? "");
  }, [status]);

  async function connect() {
    setBusy(true);
    setActionError(null);
    setNotice(null);
    try {
      const { authUrl } = await api.gmailConnect();
      window.location.assign(authUrl);
    } catch (error) {
      setActionError(error instanceof Error ? describeError(error) : String(error));
      setBusy(false);
    }
  }

  async function saveCredentials() {
    setBusy(true);
    setActionError(null);
    setNotice(null);
    try {
      await api.gmailSaveCredentials({
        clientId: clientId.trim(),
        clientSecret: clientSecret.trim(),
        redirectUri: redirectUri.trim() || undefined,
      });
      setClientSecret("");
      setNotice("OAuth credentials saved on this machine. You can connect Gmail now.");
      gmail.reload();
    } catch (error) {
      setActionError(error instanceof Error ? describeError(error) : String(error));
    } finally {
      setBusy(false);
    }
  }

  async function removeCredentials() {
    setBusy(true);
    setActionError(null);
    setNotice(null);
    try {
      await api.gmailRemoveCredentials();
      setClientId("");
      setClientSecret("");
      setRedirectUri("");
      setNotice("Stored OAuth credentials removed. Environment credentials, if any, are still used.");
      gmail.reload();
    } catch (error) {
      setActionError(error instanceof Error ? describeError(error) : String(error));
    } finally {
      setBusy(false);
    }
  }

  async function disconnect() {
    setBusy(true);
    setActionError(null);
    setNotice(null);
    try {
      await api.gmailDisconnect();
      setMail(null);
      gmail.reload();
    } catch (error) {
      setActionError(error instanceof Error ? describeError(error) : String(error));
    } finally {
      setBusy(false);
    }
  }

  async function readMail() {
    setMailBusy(true);
    setMailError(null);
    try {
      const result = await api.gmailMessages(10);
      setMail(result.messages);
    } catch (error) {
      setMailError(error instanceof Error ? describeError(error) : String(error));
    } finally {
      setMailBusy(false);
    }
  }

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="System · integrations"
        title={
          <>
            Outside accounts,
            <br />
            explicit access.
          </>
        }
        lede="Integrations are disabled until their credentials exist on this machine. Nothing here connects to a third party behind your back, and no token is invented for a demo."
        aside={
          <div className="border-l border-line pl-6">
            <Badge tone={status?.connected || status?.configured ? "solid" : "line"}>
              {gmail.loading
                ? "reading"
                : status?.connected
                  ? "connected"
                  : status?.configured
                    ? "ready to connect"
                    : "not configured"}
            </Badge>
            <p className="mt-3 max-w-[22ch] text-[11px] leading-relaxed text-ink-3">
              {status?.connected ? "Connected." : "No account is connected."}
            </p>
          </div>
        }
      />

      <div className="grid gap-4 lg:grid-cols-12">
        <Reveal className="min-w-0 lg:col-span-7">
          <Panel>
            <PanelHead
              label="Gmail"
              action={
                <Badge tone={status?.connected ? "solid" : "quiet"}>
                  {status?.connected ? "connected" : "setup only"}
                </Badge>
              }
            />
            {gmail.loading ? (
              <div className="p-4">
                <Skeleton className="h-28 w-full" />
              </div>
            ) : gmail.error ? (
              <ErrorNote
                title="The integration status did not load"
                detail={describeError(gmail.error)}
                action={<Button onClick={gmail.reload}>Try again</Button>}
              />
            ) : status ? (
              <>
                <div className="flex items-start gap-3 border-b border-line p-4">
                  <span className="grid h-9 w-9 shrink-0 place-items-center border border-line text-ink-2">
                    <EnvelopeSimple size={18} aria-hidden />
                  </span>
                  <div className="min-w-0">
                    <p className="text-[13px] text-ink">Read-only job mail</p>
                    <p className="mt-1 max-w-[62ch] text-[11.5px] leading-relaxed text-ink-2">
                      {status.message}
                    </p>
                    <p className="mt-2 font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
                      token storage · {status.tokenStorage}
                    </p>
                  </div>
                </div>

                <div className="p-4">
                  <p className="gutter">What the read-only scope allows</p>
                  <ul className="mt-2 flex flex-col gap-2 text-[11.5px] leading-relaxed text-ink-2">
                    <li className="flex items-start gap-2">
                      <CheckCircle size={12} className="mt-0.5 shrink-0 text-ink-3" aria-hidden />
                      Read application confirmations and interview invitations, with the least-privilege scope below.
                    </li>
                    <li className="flex items-start gap-2">
                      <CheckCircle size={12} className="mt-0.5 shrink-0 text-ink-3" aria-hidden />
                      Show recent message headers and snippets on demand. It does not open attachments or change an application.
                    </li>
                    <li className="flex items-start gap-2">
                      <WarningCircle size={12} className="mt-0.5 shrink-0 text-ink-3" aria-hidden />
                      Send nothing. Sending mail is out of scope for this integration.
                    </li>
                  </ul>
                  <div className="mt-4 flex flex-wrap gap-1.5">
                    {status.scopes.map((scope) => (
                      <code key={scope} className="border border-line px-2 py-1 font-mono text-[9.5px] text-ink-3">
                        {scope}
                      </code>
                    ))}
                  </div>
                  {notice ? (
                    <p className="mt-4 border border-line bg-surface px-3 py-2 text-[11.5px] text-ink-2">
                      {notice}
                    </p>
                  ) : null}
                  {actionError ? (
                    <p className="mt-4 border border-danger/40 px-3 py-2 text-[11.5px] text-danger">
                      {actionError}
                    </p>
                  ) : null}
                  <div className="mt-4 flex flex-wrap items-center gap-3 border-t border-line pt-4">
                    {status.connected ? (
                      <Button onClick={disconnect} disabled={busy}>
                        {busy ? "Disconnecting..." : "Disconnect Gmail"}
                      </Button>
                    ) : (
                      <Button
                        variant="primary"
                        onClick={connect}
                        disabled={!status.configured || busy}
                        title={
                          status.configured
                            ? "Open Google consent in this tab."
                            : "Set GOOGLE_CLIENT_ID and GOOGLE_CLIENT_SECRET first."
                        }
                      >
                        {busy ? "Opening Google..." : "Connect Gmail"}
                      </Button>
                    )}
                    <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
                      {status.connected
                        ? status.expiresAt
                          ? `token expires ${new Date(status.expiresAt).toLocaleString()}`
                          : "token stored"
                        : status.configured
                          ? "read-only · no mail is sent"
                          : "credentials required"}
                    </span>
                  </div>
                  {status.connected ? (
                    <div className="mt-4 border-t border-line pt-4">
                      <div className="flex flex-wrap items-start justify-between gap-3">
                        <div>
                          <p className="text-[12.5px] text-ink">Recent mail</p>
                          <p className="mt-1 max-w-[52ch] text-[11px] leading-relaxed text-ink-3">
                            Headers and snippets only. Nothing is marked read, no attachment is opened, and nothing is sent.
                          </p>
                        </div>
                        <Button onClick={() => void readMail()} disabled={mailBusy}>
                          {mailBusy ? "Reading..." : "Read recent"}
                        </Button>
                      </div>
                      {mailError ? (
                        <p className="mt-3 border border-danger/40 px-3 py-2 text-[11.5px] text-danger">
                          {mailError}
                        </p>
                      ) : null}
                      {mail ? (
                        mail.length === 0 ? (
                          <Gutter className="mt-3">No messages were returned.</Gutter>
                        ) : (
                          <ul className="mt-3 flex flex-col divide-y divide-line border border-line">
                            {mail.map((message) => (
                              <li key={message.id} className="p-3">
                                <p className="text-[12px] text-ink">
                                  {message.subject || "(no subject)"}
                                </p>
                                <p className="mt-1 text-[11px] text-ink-2">
                                  {message.from || "unknown sender"}
                                </p>
                                <p className="mt-1 text-[11px] leading-relaxed text-ink-3">
                                  {message.snippet}
                                </p>
                                <p className="mt-1 font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
                                  {message.receivedAt
                                    ? new Date(message.receivedAt).toLocaleString()
                                    : message.date ?? ""}
                                </p>
                              </li>
                            ))}
                          </ul>
                        )
                      ) : null}
                    </div>
                  ) : null}
                </div>
              </>
            ) : null}
          </Panel>
        </Reveal>

        <Reveal delay={0.05} className="min-w-0 lg:col-span-5">
          <div className="flex flex-col gap-4">
            <Panel>
              <PanelHead
                label="OAuth credentials"
                action={<Badge tone={status?.configured ? "solid" : "line"}>{status?.credentialSource ?? "none"}</Badge>}
              />
              <div className="flex flex-col gap-3 p-4">
                <Field label="Client ID" hint="Google Cloud → APIs & Services → Credentials → OAuth client ID (Desktop app).">
                  <Input value={clientId} onChange={(event) => setClientId(event.target.value)} autoComplete="off" />
                </Field>
                <Field label="Client secret" hint="Sealed with AES-256-GCM on this machine. It is never returned by the API.">
                  <Input
                    type="password"
                    value={clientSecret}
                    onChange={(event) => setClientSecret(event.target.value)}
                    autoComplete="new-password"
                    placeholder={status?.configured ? "leave blank to keep the saved secret" : ""}
                  />
                </Field>
                <Field label="Redirect URI" hint="Must be a loopback URL ending in /integrations/gmail/callback.">
                  <Input
                    value={redirectUri}
                    onChange={(event) => setRedirectUri(event.target.value)}
                    className="font-mono"
                    placeholder="http://127.0.0.1:4000/integrations/gmail/callback"
                  />
                </Field>
                <div className="flex flex-wrap items-center gap-2 border-t border-line pt-3">
                  <Button
                    variant="primary"
                    onClick={() => void saveCredentials()}
                    disabled={busy || !clientId.trim() || (!clientSecret.trim() && !status?.configured)}
                  >
                    {busy ? "Saving…" : "Save credentials"}
                  </Button>
                  {status?.credentialSource === "stored" ? (
                    <Button variant="quiet" onClick={() => void removeCredentials()} disabled={busy}>
                      Remove stored
                    </Button>
                  ) : null}
                </div>
                {status?.credentialSource === "environment" ? (
                  <Gutter>
                    These credentials come from the environment. Save a stored pair here to override them without a restart.
                  </Gutter>
                ) : null}
              </div>
            </Panel>

            <Panel>
              <PanelHead label="Credential checklist" action={<Badge tone="quiet">manual</Badge>} />
              <ol>
                <Step number="01" title="Create a Google Cloud project">
                  Enable the Gmail API, then create an OAuth client of type “Desktop app”.
                </Step>
                <Step number="02" title="Save the client ID and secret here">
                  The secret is encrypted on this machine. The equivalent environment names are{" "}
                  <code className="font-mono text-[10.5px] text-ink">GOOGLE_CLIENT_ID</code> and{" "}
                  <code className="font-mono text-[10.5px] text-ink">GOOGLE_CLIENT_SECRET</code>; stored credentials
                  take precedence and need no restart.
                </Step>
                <Step number="03" title="Connect Gmail">
                  Google returns to{" "}
                  <code className="font-mono text-[10.5px] text-ink">/integrations/gmail/callback</code> and the
                  read-only token is sealed on this machine.
                </Step>
              </ol>
              <div className="border-t border-line p-4">
                <Gutter>
                  Environment fallback: {status?.env.join(", ") ?? "GOOGLE_CLIENT_ID, GOOGLE_CLIENT_SECRET"}.
                </Gutter>
              </div>
            </Panel>
          </div>
        </Reveal>
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <WarningCircle size={13} className="text-ink-3" aria-hidden />
        <Gutter>
          Connect stores an encrypted read-only token. Reading is on demand, and nothing is sent or changed.
        </Gutter>
      </div>
    </div>
  );
}
