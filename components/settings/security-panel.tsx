"use client";

import { useState } from "react";
import { Copy, DeviceMobile, LockKey, SignOut } from "@phosphor-icons/react";
import { api, describeError } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { Badge, Button, Panel, PanelHead, Skeleton } from "@/components/ui/kit";
import { Field, FormError, FormNotice, Input } from "@/components/ui/form";

/**
 * Enables, changes or removes the optional whole-app password.
 *
 * This is a single shared password for one machine, not an account system. The
 * file lives in the data directory with mode 600 and the browser only holds an
 * HttpOnly session cookie.
 */
export function SecurityPanel() {
  const status = useResource(() => api.authStatus());
  const enabled = status.data?.enabled ?? false;

  const [current, setCurrent] = useState("");
  const [next, setNext] = useState("");
  const [confirm, setConfirm] = useState("");
  const [disablePassword, setDisablePassword] = useState("");
  const [revokePassword, setRevokePassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);

  async function save(event: React.FormEvent) {
    event.preventDefault();
    if (busy) return;
    if (next !== confirm) {
      setError("The two new passwords do not match.");
      return;
    }
    if (next.length < 12) {
      setError("Use at least twelve characters — the server requires it.");
      return;
    }
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      await api.setPassword({
        ...(enabled && current ? { currentPassword: current } : {}),
        newPassword: next,
      });
      setCurrent("");
      setNext("");
      setConfirm("");
      setNote(enabled ? "Password changed." : "Lock enabled. Reload the app to see the gate.");
      status.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  async function disable(event: React.FormEvent) {
    event.preventDefault();
    if (busy || !disablePassword) return;
    if (!window.confirm("Turn off the app password? Anyone who can open this machine can then read the app.")) {
      return;
    }
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      await api.disableLock(disablePassword);
      setDisablePassword("");
      setNote("Lock disabled. The password file was removed.");
      status.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  async function revokeAll(event: React.FormEvent) {
    event.preventDefault();
    if (busy || !revokePassword) return;
    if (
      !window.confirm(
        "Sign out every other browser and device? This browser stays signed in; all others must enter the password again.",
      )
    ) {
      return;
    }
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      await api.logoutAll(revokePassword);
      setRevokePassword("");
      setNote("Every other session was ended. Lost a phone? Also remove it from your Tailscale devices.");
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Panel id="settings-security">
      <PanelHead
        label="App lock"
        action={
          status.loading ? (
            <Skeleton className="h-4 w-16" />
          ) : (
            <Badge tone={enabled ? "solid" : "quiet"}>{enabled ? "on" : "off"}</Badge>
          )
        }
      />
      <div className="flex flex-col gap-4 p-4">
        <div className="flex items-start gap-3">
          <span className="mt-0.5 text-accent">
            <LockKey size={16} weight="bold" aria-hidden />
          </span>
          <p className="text-[11.5px] leading-relaxed text-ink-3">
            One password for this install. It is stored as a PBKDF2 hash in the data
            directory, never sent anywhere, and there is no account, email or reset
            flow. Sessions end after 45 minutes idle (twelve hours at the absolute
            maximum), and repeated wrong passwords lock login temporarily.
          </p>
        </div>

        <form onSubmit={save} className="flex flex-col gap-3 border-t border-line pt-3">
          <div className="grid gap-3 sm:grid-cols-2">
            {enabled ? (
              <Field label="Current password">
                <Input
                  type="password"
                  value={current}
                  onChange={(event) => setCurrent(event.target.value)}
                  autoComplete="current-password"
                  disabled={busy}
                />
              </Field>
            ) : null}
            <Field label={enabled ? "New password" : "Password"}>
              <Input
                type="password"
                value={next}
                onChange={(event) => setNext(event.target.value)}
                autoComplete="new-password"
                disabled={busy}
              />
            </Field>
            <Field label="Confirm">
              <Input
                type="password"
                value={confirm}
                onChange={(event) => setConfirm(event.target.value)}
                autoComplete="new-password"
                disabled={busy}
              />
            </Field>
          </div>
          {error ? <FormError>{error}</FormError> : null}
          {note ? <FormNotice>{note}</FormNotice> : null}
          <div className="flex flex-wrap items-center gap-2">
            <Button type="submit" variant="primary" disabled={busy || !next || !confirm}>
              {enabled ? "Change password" : "Enable lock"}
            </Button>
            {enabled ? (
              <Button
                variant="quiet"
                disabled={busy}
                onClick={async () => {
                  try {
                    await api.logout();
                    window.location.reload();
                  } catch (cause) {
                    setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
                  }
                }}
              >
                <SignOut size={11} aria-hidden />
                Lock now
              </Button>
            ) : null}
          </div>
        </form>

        {enabled ? (
          <form onSubmit={revokeAll} className="flex flex-col gap-3 border-t border-line pt-3">
            <Field
              label="Sign out everywhere"
              hint="Ends every session on every device. This browser stays signed in."
            >
              <Input
                type="password"
                value={revokePassword}
                onChange={(event) => setRevokePassword(event.target.value)}
                autoComplete="current-password"
                disabled={busy}
                placeholder="Current password"
              />
            </Field>
            {error ? <FormError>{error}</FormError> : null}
            {note ? <FormNotice>{note}</FormNotice> : null}
            <Button type="submit" variant="quiet" disabled={busy || !revokePassword}>
              Sign out everywhere
            </Button>
          </form>
        ) : null}

        <PhoneAccess enabled={enabled} />

        {enabled ? (
          <form onSubmit={disable} className="flex flex-col gap-3 border-t border-line pt-3">
            <Field label="Turn off the lock">
              <Input
                type="password"
                value={disablePassword}
                onChange={(event) => setDisablePassword(event.target.value)}
                autoComplete="current-password"
                disabled={busy}
                placeholder="Current password"
              />
            </Field>
            <Button type="submit" variant="quiet" disabled={busy || !disablePassword}>
              Remove password
            </Button>
          </form>
        ) : null}
      </div>
    </Panel>
  );
}

/**
 * Phone access status: the configured public origin (Tailscale Serve URL)
 * a phone should open, or an honest "local only" when none is configured.
 *
 * The URL comes from server config (`GET /remote-access`), never from the
 * current page's address — on the laptop that would show a loopback URL,
 * which is useless on a phone, and behind a proxy it could be spoofed.
 */
function PhoneAccess({ enabled }: { enabled: boolean }) {
  const remote = useResource(() => api.remoteAccess());
  const [copied, setCopied] = useState(false);
  const origin = remote.data?.publicOrigin ?? null;

  async function copyOrigin() {
    if (!origin) return;
    try {
      await navigator.clipboard.writeText(origin);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 2000);
    } catch {
      /* clipboard can be unavailable; the URL is visible to copy by hand */
    }
  }

  return (
    <div className="flex flex-col gap-3 border-t border-line pt-3">
      <div className="flex items-center gap-2">
        <span className="text-accent">
          <DeviceMobile size={15} weight="bold" aria-hidden />
        </span>
        <p className="font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
          Phone access
        </p>
        <Badge tone={remote.data?.enabled ? "solid" : "quiet"}>
          {remote.loading ? "…" : remote.data?.enabled ? "on" : "off"}
        </Badge>
      </div>

      {remote.loading ? (
        <Skeleton className="h-9 w-full" />
      ) : origin ? (
        <>
          <p className="text-[11.5px] leading-relaxed text-ink-3">
            Open this on your phone (Tailscale on, signed in as you). Then use
            your browser&rsquo;s Share / menu →{" "}
            <span className="text-ink">Add to Home Screen</span> to install
            Place Me like an app. Your laptop must stay on and running.
          </p>
          <div className="flex items-stretch gap-2">
            <code className="min-w-0 flex-1 truncate border border-line bg-canvas px-2.5 py-2 font-mono text-[12px] text-ink">
              {origin}
            </code>
            <Button variant="outline" onClick={() => void copyOrigin()}>
              <Copy size={12} weight="bold" aria-hidden />
              {copied ? "Copied" : "Copy"}
            </Button>
          </div>
        </>
      ) : (
        <p className="text-[11.5px] leading-relaxed text-ink-3">
          This install is reachable only from this machine. To use it from
          your phone: set an app-lock password above, install Tailscale on
          this computer and your phone, then run{" "}
          <code className="font-mono text-ink">place-me remote on</code> — see{" "}
          <code className="font-mono text-ink">docs/REMOTE_ACCESS.md</code>.
        </p>
      )}

      {origin && !enabled && !remote.data?.authenticatedRequired ? (
        <p className="border border-line-strong px-3 py-2 text-[11.5px] leading-relaxed text-ink">
          Warning: a public origin is configured but no password or API key
          protects it. The server refuses to start in this state — set a
          password above before exposing this install.
        </p>
      ) : null}
    </div>
  );
}
