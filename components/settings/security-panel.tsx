"use client";

import { useEffect, useState } from "react";
import { Copy, DeviceMobile, LockKey, SignOut } from "@phosphor-icons/react";
import { api, describeError, type RemoteAccess } from "@/lib/api";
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
  const [showTurnOff, setShowTurnOff] = useState(false);
  const [turnOffError, setTurnOffError] = useState<string | null>(null);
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
      setShowTurnOff(false);
      setNote("Lock disabled. The password file was removed.");
      status.reload();
    } catch (cause) {
      setTurnOffError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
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
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-line pb-3">
          <div>
            <p className="text-[12px] font-medium text-ink">App lock</p>
            <p className="mt-0.5 text-[11px] leading-relaxed text-ink-3">
              {enabled
                ? "On — a password is required to open Place Me."
                : "Off — anyone who can open this machine can read the app."}
            </p>
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={enabled}
            aria-label="App lock"
            disabled={busy || status.loading}
            onClick={() => {
              if (enabled) {
                setTurnOffError(null);
                setShowTurnOff((v) => !v);
                window.setTimeout(() => document.getElementById("turn-off-password")?.focus(), 60);
              } else {
                document.getElementById("enable-lock")?.scrollIntoView({ behavior: "smooth", block: "center" });
                document.getElementById("new-password")?.focus();
              }
            }}
            className={`relative h-7 w-12 shrink-0 rounded-full border transition-colors disabled:opacity-40 ${enabled ? "border-accent bg-accent" : "border-line-strong bg-canvas-2"}`}
          >
            <span
              aria-hidden
              className={`absolute top-1/2 h-5 w-5 -translate-y-1/2 rounded-full transition-all ${enabled ? "left-6 bg-accent-ink" : "left-1 bg-ink-3"}`}
            />
          </button>
        </div>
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

        <form id="enable-lock" onSubmit={save} className="flex flex-col gap-3 border-t border-line pt-3">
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
                id="new-password"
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

        {enabled && showTurnOff ? (
          <form id="turn-off-lock" onSubmit={disable} className="flex flex-col gap-3 border-t border-line pt-3">
            <Field label="Turn off the lock">
              <Input
                id="turn-off-password"
                type="password"
                value={disablePassword}
                onChange={(event) => setDisablePassword(event.target.value)}
                autoComplete="current-password"
                disabled={busy}
                placeholder="Current password"
              />
            </Field>
            {turnOffError ? <FormError>{turnOffError}</FormError> : null}
            <div className="flex flex-wrap gap-2">
              <Button type="submit" variant="quiet" disabled={busy || !disablePassword}>
                Turn off app lock
              </Button>
              <Button type="button" variant="quiet" disabled={busy} onClick={() => { setShowTurnOff(false); setTurnOffError(null); setDisablePassword(""); }}>
                Keep the lock on
              </Button>
            </div>
          </form>
        ) : null}
      </div>
    </Panel>
  );
}

/**
 * Phone access wizard: five detected steps from password to a phone-ready
 * address. Every tick is re-probed by the server (`GET /remote-access`);
 * this component only renders what the machine reports and offers the one
 * action each incomplete step needs. Polling follows the Updates-page
 * precedent (interval + cleanup), not `useResource` — that hook's contract
 * is single-fetch by design. Step 5 (the phone itself) cannot be detected
 * server-side, so "Ready" means steps 1-4 plus a live origin.
 */
function PhoneAccess({ enabled }: { enabled: boolean }) {
  const remote = useResource(() => api.remoteAccess());
  const progress = useResource(() => api.phoneAccessProgress());
  const [copied, setCopied] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [notifyState, setNotifyState] = useState<string | null>(null);
  const data: RemoteAccess | null = remote.data;
  const steps = data?.steps ?? null;
  const origin = data?.publicOrigin ?? null;
  const ready = Boolean(
    steps?.password && steps?.tailscaleInstalled && steps?.tailscaleSignedIn && steps?.servePublished && origin,
  );

  const setupRunning = progress.data?.state === "running";

  // Poll while setup is incomplete; stop the moment it is Ready.
  useEffect(() => {
    if (ready) return;
    const timer = window.setInterval(() => {
      remote.reload();
      progress.reload();
    }, 3000);
    return () => window.clearInterval(timer);
    // remote.reload identity is stable in useResource; ready gates polling.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ready]);

  async function act(kind: "install" | "login" | "publish" | "unpublish" | "allow-operator") {
    if (busy) return;
    if (kind === "unpublish" && !window.confirm(
      "Turn off phone access? The public address stops working immediately, on this device and your phone.",
    )) return;
    setBusy(kind);
    setError(null);
    setNote(null);
    try {
      if (kind === "install") {
        const r = await api.installPhoneAccess();
        setNote(r.message);
      } else if (kind === "login") {
        const r = await api.loginPhoneAccess();
        setNote(r.message);
        if (steps?.loginUrl) window.open(steps.loginUrl, "_blank", "noopener");
      } else if (kind === "allow-operator") {
        const r = await api.allowPhoneOperator();
        setNote(r.message);
      } else if (kind === "publish") {
        await api.publishPhoneAccess();
        setNote("Published. Open the address below on your phone.");
      } else {
        await api.unpublishPhoneAccess();
        setNote("Phone access is off. This install is reachable only from this machine again.");
      }
      remote.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(null);
    }
  }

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

  async function askNotifications() {
    if (!("Notification" in window)) {
      setNotifyState("This browser does not support notifications.");
      return;
    }
    try {
      const result = await Notification.requestPermission();
      setNotifyState(
        result === "granted"
          ? "Notifications allowed on this device. Message delivery arrives in a later version — permission is stored only by this browser."
          : result === "denied"
            ? "Notifications are blocked for this device. You can allow them again in the browser's site settings."
            : "Permission was dismissed. Nothing was stored; ask again any time from the phone itself.",
      );
    } catch {
      setNotifyState("The browser refused the permission prompt.");
    }
  }

  const badge = remote.loading && !data ? "…" : ready ? "Ready" : "Not configured";
  const unknownLabels: Record<string, string> = {
    installed: "whether Tailscale is installed",
    status: "your Tailscale sign-in",
    serve: "what is published",
    operator: "whether this user may publish",
    frontend_port: "which port the frontend is on",
  };

  return (
    <div className="flex flex-col gap-3 border-t border-line pt-3">
      <div className="flex items-center gap-2">
        <span className="text-accent">
          <DeviceMobile size={15} weight="bold" aria-hidden />
        </span>
        <p className="font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
          Phone access
        </p>
        <Badge tone={ready ? "solid" : "quiet"}>{badge}</Badge>
      </div>

      {remote.loading && !data ? (
        <Skeleton className="h-9 w-full" />
      ) : (
        <>
          <p className="text-[11.5px] leading-relaxed text-ink-3">
            Use Place Me from your phone, from anywhere, without exposing it to
            the internet: a private Tailscale address that only devices
            signed into <span className="text-ink">your</span> account can
            open. Your laptop stays the server.
          </p>

          <ol className="flex flex-col gap-1.5">
            <StepRow
              done={Boolean(steps?.password)}
              title="1 · Password or API key"
              why="Required first — the server refuses a public address without authentication."
              action={
                steps?.password ? null : (
                  <span className="text-[11px] text-ink-3">Set it in the form above.</span>
                )
              }
            />
            <StepRow
              done={Boolean(steps?.tailscaleInstalled)}
              title="2 · Tailscale on this computer"
              why={
                setupRunning && progress.data?.phase === "installing"
                  ? progress.data.message || "Installing Tailscale…"
                  : "Free, private network from Tailscale. Installing will ask your computer for permission."
              }
              action={
                steps?.tailscaleInstalled ? null : (
                  <Button variant="outline" disabled={busy !== null || setupRunning} onClick={() => void act("install")}>
                    {busy === "install" || setupRunning ? "Installing…" : "Install"}
                  </Button>
                )
              }
            />
            <StepRow
              done={Boolean(steps?.tailscaleSignedIn)}
              title="3 · Sign in to Tailscale"
              why="Your own free account. Place Me never sees the password; sign-in happens on Tailscale's page."
              action={
                steps?.tailscaleSignedIn ? null : steps?.loginUrl ? (
                  <Button
                    variant="outline"
                    disabled={busy !== null}
                    onClick={() => window.open(steps.loginUrl!, "_blank", "noopener")}
                  >
                    Sign in
                  </Button>
                ) : (
                  <Button
                    variant="outline"
                    disabled={busy !== null || !steps?.tailscaleInstalled}
                    onClick={() => void act("login")}
                  >
                    {busy === "login" ? "Starting…" : "Get sign-in link"}
                  </Button>
                )
              }
            />
            <StepRow
              done={Boolean(steps?.operator)}
              title="4 · Allow publishing permission"
              why="Tailscale requires this OS user to be an operator before Place Me can publish. This asks your computer for permission once."
              action={
                steps?.operator ? null : (
                  <Button
                    variant="outline"
                    disabled={busy !== null || !steps?.tailscaleInstalled}
                    onClick={() => void act("allow-operator")}
                  >
                    {busy === "allow-operator" ? "Waiting…" : "Allow permission"}
                  </Button>
                )
              }
            />
            <StepRow
              done={Boolean(steps?.servePublished)}
              title="5 · Publish this install"
              why={
                steps?.frontendPort
                  ? `One click: publishes port ${steps.frontendPort} at your private address.`
                  : "One click once the frontend port is known (start via run.sh / run.ps1)."
              }
              action={
                steps?.servePublished ? null : (
                  <Button
                    variant="primary"
                    disabled={
                      busy !== null ||
                      !steps?.password ||
                      !steps?.tailscaleInstalled ||
                      !steps?.tailscaleSignedIn ||
                      !steps?.operator
                    }
                    onClick={() => void act("publish")}
                  >
                    {busy === "publish" ? "Publishing…" : "Publish"}
                  </Button>
                )
              }
            />
            <StepRow
              done={ready}
              title="6 · On your phone"
              why="Install the Tailscale app, sign in with the same account, keep its VPN on, then open the address. The server cannot detect the phone — this step is yours to confirm by opening it."
              action={null}
            />
          </ol>

          {error ? <FormError>{error}</FormError> : null}
          {note ? <FormNotice>{note}</FormNotice> : null}
          {progress.data?.state === "failed" ? (
            <FormError>
              {progress.data.message || "The last setup action failed."}
              {progress.data.error ? ` ${progress.data.error}` : ""}
            </FormError>
          ) : null}

          {steps && steps.unknown.length > 0 ? (
            <p className="text-[11.5px] leading-relaxed text-ink-3">
              Couldn&rsquo;t check {steps.unknown.map((u) => unknownLabels[u] ?? u).join(", ")}.
              {steps.tailscaleInstalled ? "" : " Is Tailscale installed and running?"}
            </p>
          ) : null}

          {steps?.originSource === "environment" ? (
            <p className="text-[11.5px] leading-relaxed text-ink-3">
              The address is managed by <code className="font-mono text-ink">PLACE_ME_PUBLIC_ORIGIN</code> in your
              environment, so Publish applies it live but does not write it to disk.
            </p>
          ) : null}

          {origin ? (
            <>
              <div className="flex items-stretch gap-2">
                <code className="min-w-0 flex-1 truncate border border-line bg-canvas px-2.5 py-2 font-mono text-[12px] text-ink">
                  {origin}
                </code>
                <Button variant="outline" onClick={() => void copyOrigin()}>
                  <Copy size={12} weight="bold" aria-hidden />
                  {copied ? "Copied" : "Copy"}
                </Button>
              </div>
              <p className="text-[11.5px] leading-relaxed text-ink-3">
                Then use your browser&rsquo;s Share / menu →{" "}
                <span className="text-ink">Add to Home Screen</span> (or Install app) to keep Place Me on your home
                screen. Your laptop must stay on and running.
              </p>
              <div className="flex flex-wrap items-center gap-2">
                <Button variant="outline" onClick={() => void askNotifications()}>
                  Ask for notifications
                </Button>
                <Button variant="quiet" disabled={busy !== null} onClick={() => void act("unpublish")}>
                  {busy === "unpublish" ? "Turning off…" : "Turn off phone access"}
                </Button>
              </div>
              {notifyState ? (
                <p className="text-[11.5px] leading-relaxed text-ink-3">{notifyState}</p>
              ) : null}
            </>
          ) : null}

          {origin && !enabled && !data?.authenticatedRequired ? (
            <p className="border border-line-strong px-3 py-2 text-[11.5px] leading-relaxed text-ink">
              Warning: a public origin is configured but no password or API key
              protects it. The server refuses to start in this state — set a
              password above before exposing this install.
            </p>
          ) : null}
        </>
      )}
    </div>
  );
}

function StepRow({
  done,
  title,
  why,
  action,
}: {
  done: boolean;
  title: string;
  why: string;
  action: React.ReactNode;
}) {
  return (
    <li className="flex items-start justify-between gap-3 border border-line px-3 py-2">
      <div className="min-w-0">
        <p className="text-[12px] text-ink">
          <span aria-hidden className="mr-1.5 font-mono text-[10px] text-accent">
            {done ? "✓" : "○"}
          </span>
          {title}
        </p>
        <p className="mt-0.5 text-[11px] leading-relaxed text-ink-3">{why}</p>
      </div>
      {action ? <div className="shrink-0">{action}</div> : null}
    </li>
  );
}
