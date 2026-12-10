"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import {
  ArrowClockwise,
  CloudArrowDown,
  CloudArrowUp,
  DownloadSimple,
  GoogleLogo,
  WarningCircle,
} from "@phosphor-icons/react";
import { api, describeError } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { Badge, Button, Panel, PanelHead, Skeleton } from "@/components/ui/kit";
import { Field, FormError, FormNotice, Input, PasswordInput, Select } from "@/components/ui/form";

/**
 * Settings → Backup: encrypted backups in the user's own Google Drive.
 *
 * Values are write-only, exactly like Notifications: the client ID and
 * secret can be replaced or cleared, never read back. The passphrase
 * encrypts each bundle and is never stored — automatic cadence
 * therefore means "the panel shows when a backup is due", and the
 * actual upload happens here, where the passphrase is typed.
 *
 * Restore is two steps on purpose: staging decrypts and verifies a
 * bundle without touching the running app; applying (typed
 * confirmation) stops the stack, swaps the files, and restarts.
 */
const CADENCES = [
  { value: "weekly", label: "Weekly (recommended)" },
  { value: "monthly", label: "Monthly" },
  { value: "manual", label: "Manual only" },
] as const;

const SETUP_STEPS = [
  "Open console.cloud.google.com and create (or pick) a project.",
  "APIs & Services → Library → enable “Google Drive API”.",
  "APIs & Services → OAuth consent screen → External → add your email as a test user.",
  "Credentials → Create credentials → OAuth client ID → type “Desktop app”.",
  "Copy the Client ID and Client Secret into the fields below and save.",
  "Click “Connect Google Drive” and sign in. Place Me stores only an appData-folder grant.",
];

export function BackupPanel() {
  const status = useResource(() => api.backupStatus());
  const [clientId, setClientId] = useState("");
  const [clientSecret, setClientSecret] = useState("");
  const [cadence, setCadence] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [passphrase, setPassphrase] = useState("");
  const [confirmPassphrase, setConfirmPassphrase] = useState("");
  const [restorePassphrase, setRestorePassphrase] = useState("");
  const [restoreConfirm, setRestoreConfirm] = useState("");
  const [selectedFile, setSelectedFile] = useState<string>("");
  const fileInputRef = useRef<HTMLInputElement>(null);

  const files = useResource(() => api.backupList());
  const data = status.data;
  const effectiveCadence = cadence ?? data?.cadence ?? "weekly";
  const pending = data?.pendingRestore ?? null;

  const reloadAll = useCallback(() => {
    status.reload();
    files.reload();
  }, [status, files]);

  // After Google redirects back to the app, the status query would be
  // stale; refresh once on mount is already the useResource default,
  // and this keeps the list in step after connect/backup/restore.
  useEffect(() => {
    if (data?.connected) files.reload();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [data?.connected]);

  function fail(cause: unknown) {
    setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
  }

  async function saveCredentials(event: React.FormEvent) {
    event.preventDefault();
    setBusy("save");
    setError(null);
    setNote(null);
    try {
      const input: Parameters<typeof api.saveBackupSettings>[0] = { cadence: effectiveCadence };
      if (clientId.trim()) input.googleClientId = clientId.trim();
      if (clientSecret.trim()) input.googleClientSecret = clientSecret.trim();
      await api.saveBackupSettings(input);
      setClientId("");
      setClientSecret("");
      setNote("Saved. The secret is stored sealed on this machine and never shown back.");
      reloadAll();
    } catch (cause) {
      fail(cause);
    } finally {
      setBusy(null);
    }
  }

  async function connect() {
    setBusy("connect");
    setError(null);
    setNote(null);
    try {
      const { url } = await api.backupConnectUrl();
      window.open(url, "_blank", "noopener,noreferrer");
      setNote("Google sign-in opened in a new tab. Finish there, then come back — this panel refreshes itself.");
      window.setTimeout(() => status.reload(), 3000);
    } catch (cause) {
      fail(cause);
    } finally {
      setBusy(null);
    }
  }

  async function disconnect() {
    setBusy("disconnect");
    setError(null);
    setNote(null);
    try {
      await api.backupDisconnect();
      setNote("Disconnected. This install forgot the Google connection; revoke the app in your Google account too if you want the grant gone entirely.");
      reloadAll();
    } catch (cause) {
      fail(cause);
    } finally {
      setBusy(null);
    }
  }

  async function backupNow() {
    if (passphrase !== confirmPassphrase) {
      setError("The two passphrases do not match.");
      return;
    }
    setBusy("now");
    setError(null);
    setNote(null);
    try {
      const result = await api.backupNow(passphrase);
      setPassphrase("");
      setConfirmPassphrase("");
      setNote(`Backed up to Drive as ${result.file} (${formatBytes(result.bytes)}). Keep the passphrase somewhere safe — without it this backup cannot be restored.`);
      reloadAll();
    } catch (cause) {
      fail(cause);
    } finally {
      setBusy(null);
    }
  }

  async function stageFromDrive() {
    const fileId = selectedFile || files.data?.files[0]?.id;
    if (!fileId) {
      setError("No Drive backup is selected.");
      return;
    }
    setBusy("restore");
    setError(null);
    setNote(null);
    try {
      const staged = await api.stageBackupRestore(fileId, restorePassphrase);
      setRestorePassphrase("");
      setNote(`Backup from ${staged.createdAt} (app ${staged.appVersion}) verified and staged. Applying it will restart Place Me — type RESTORE MY DATA below when ready.`);
      reloadAll();
    } catch (cause) {
      fail(cause);
    } finally {
      setBusy(null);
    }
  }

  async function stageFromFile(file: File) {
    setBusy("restore-file");
    setError(null);
    setNote(null);
    try {
      const staged = await api.stageBackupRestoreFile(file, restorePassphrase);
      setRestorePassphrase("");
      setNote(`Backup file verified (created ${staged.createdAt}, app ${staged.appVersion}) and staged. Apply below to restart with it.`);
      reloadAll();
    } catch (cause) {
      fail(cause);
    } finally {
      setBusy(null);
    }
  }

  async function applyRestore() {
    setBusy("apply");
    setError(null);
    setNote(null);
    try {
      await api.applyBackupRestore(restoreConfirm);
      setRestoreConfirm("");
      setNote("Restore started. Place Me is restarting with the restored data — this page will reconnect in a few seconds. Your previous database was kept as a .pre-restore backup.");
    } catch (cause) {
      fail(cause);
    } finally {
      setBusy(null);
    }
  }

  const connected = Boolean(data?.connected);
  const hasCredentials = Boolean(data?.hasCredentials);

  return (
    <Panel id="settings-backup">
      <PanelHead
        label="Backup (Google Drive)"
        action={
          <Badge tone={connected ? "solid" : "quiet"}>
            {connected ? (data?.accountEmail ?? "connected") : hasCredentials ? "not signed in" : "not set up"}
          </Badge>
        }
      />
      <div className="flex flex-col gap-5 p-4">
        <p className="text-[11px] leading-relaxed text-ink-3">
          Backups are encrypted with a passphrase only you know, then stored in a
          “Place Me Backups” folder in your Drive that only this app can see. If this
          laptop dies, install Place Me on the new machine, connect Drive, pick the
          newest backup, and restore. The current database is backed up beside it
          before any restore swaps files.
        </p>

        {status.loading ? (
          <Skeleton className="h-24 w-full" />
        ) : status.error ? (
          <FormError>{describeError(status.error)}</FormError>
        ) : (
          <>
            <form onSubmit={saveCredentials} className="flex flex-col gap-3">
              <Field
                label="Google client ID"
                hint={hasCredentials ? "Saved. Paste a new one only to replace it." : "From Google Cloud Console → Credentials (Desktop app)."}
              >
                <Input
                  value={clientId}
                  onChange={(event) => setClientId(event.target.value)}
                  placeholder={hasCredentials ? "Leave blank to keep the saved value" : "…apps.googleusercontent.com"}
                  disabled={busy !== null}
                  autoComplete="off"
                />
              </Field>
              <Field label="Google client secret" hint="Stored sealed on this machine; never shown back.">
                <PasswordInput
                  label=""
                  value={clientSecret}
                  onChange={(event) => setClientSecret(event.target.value)}
                  placeholder={hasCredentials ? "Leave blank to keep the saved value" : "GOCSPX-…"}
                  disabled={busy !== null}
                />
              </Field>
              <Field label="Automatic backups" hint="Weekly is the default: at most a week of work is ever at risk. A due backup waits for your passphrase below.">
                <Select
                  value={effectiveCadence}
                  onChange={(event) => setCadence(event.target.value)}
                  disabled={busy !== null}
                >
                  {CADENCES.map((option) => (
                    <option key={option.value} value={option.value}>
                      {option.label}
                    </option>
                  ))}
                </Select>
              </Field>
              <div>
                <Button type="submit" variant="primary" disabled={busy !== null}>
                  {busy === "save" ? "Saving…" : "Save backup settings"}
                </Button>
              </div>
            </form>

            <details className="border border-line p-3">
              <summary className="cursor-pointer text-[12px] font-medium text-ink">
                One-time Google setup (about 3 minutes, free)
              </summary>
              <ol className="mt-2 list-decimal space-y-1 pl-5 text-[11.5px] leading-relaxed text-ink-2">
                {SETUP_STEPS.map((step) => (
                  <li key={step}>{step}</li>
                ))}
              </ol>
              <p className="mt-2 text-[11px] leading-relaxed text-ink-3">
                Google requires every app to register its own client; there is no
                generic sign-in a local app can borrow. Only the ID and secret are
                pasted here — your Google password never touches this machine.
              </p>
            </details>

            <div className="flex flex-wrap items-center gap-2">
              {!connected ? (
                <Button type="button" disabled={!hasCredentials || busy !== null} onClick={() => void connect()}>
                  <GoogleLogo size={14} aria-hidden /> {busy === "connect" ? "Opening…" : "Connect Google Drive"}
                </Button>
              ) : (
                <Button type="button" variant="quiet" disabled={busy !== null} onClick={() => void disconnect()}>
                  {busy === "disconnect" ? "Disconnecting…" : "Disconnect Drive"}
                </Button>
              )}
              {data?.lastBackupAt ? (
                <span className="font-mono text-[10px] uppercase tracking-[0.12em] text-ink-3">
                  last backup {data.lastBackupAt}
                  {data.lastBackupFile ? ` · ${data.lastBackupFile}` : ""}
                </span>
              ) : (
                <span className="font-mono text-[10px] uppercase tracking-[0.12em] text-ink-3">no backup yet</span>
              )}
            </div>

            {data?.lastError ? (
              <div className="flex items-start gap-2 border border-line p-3">
                <WarningCircle size={13} className="mt-0.5 shrink-0 text-ink-3" aria-hidden />
                <span className="text-[11.5px] leading-relaxed text-ink-2">Last attempt: {data.lastError}</span>
              </div>
            ) : null}

            {pending ? (
              <div className="border border-line p-3">
                <p className="text-[12px] font-medium text-ink">A restore is staged and ready to apply</p>
                <p className="mt-1 text-[11.5px] leading-relaxed text-ink-2">
                  Backup created {pending.createdAt} (app {pending.appVersion}), staged {pending.stagedAt}.
                  Applying stops Place Me, keeps a copy of the current database, swaps in the staged
                  one, and restarts.
                </p>
                <div className="mt-3 flex items-end gap-2">
                  <div className="min-w-0 flex-1">
                    <Field label="Type RESTORE MY DATA to apply" hint="Exactly, in capitals.">
                      <Input
                        value={restoreConfirm}
                        onChange={(event) => setRestoreConfirm(event.target.value)}
                        placeholder="RESTORE MY DATA"
                        disabled={busy !== null}
                        autoComplete="off"
                      />
                    </Field>
                  </div>
                  <Button
                    type="button"
                    variant="primary"
                    disabled={busy !== null || restoreConfirm.trim() !== "RESTORE MY DATA"}
                    onClick={() => void applyRestore()}
                  >
                    <ArrowClockwise size={13} aria-hidden /> {busy === "apply" ? "Restoring…" : "Apply restore"}
                  </Button>
                </div>
              </div>
            ) : null}

            {connected ? (
              <fieldset className="flex flex-col gap-3 border border-line p-3">
                <legend className="flex items-center gap-2 px-1">
                  <CloudArrowUp size={13} aria-hidden />
                  <span className="text-[12px] font-medium text-ink">Back up now</span>
                </legend>
                <p className="text-[11.5px] leading-relaxed text-ink-2">
                  Choose a passphrase you will remember (or store in a password
                  manager). It encrypts the bundle and is never saved — without it,
                  nobody, including you, can restore this backup. At least 8
                  characters.
                </p>
                <div className="flex flex-wrap items-end gap-2">
                  <div className="min-w-0 flex-1">
                    <PasswordInput
                      label="Backup passphrase"
                      value={passphrase}
                      onChange={(event) => setPassphrase(event.target.value)}
                      placeholder="A passphrase you will remember"
                      disabled={busy !== null}
                    />
                  </div>
                  <div className="min-w-0 flex-1">
                    <PasswordInput
                      label="Repeat passphrase"
                      value={confirmPassphrase}
                      onChange={(event) => setConfirmPassphrase(event.target.value)}
                      placeholder="Same passphrase again"
                      disabled={busy !== null}
                    />
                  </div>
                </div>
                <div>
                  <Button
                    type="button"
                    variant="primary"
                    disabled={busy !== null || passphrase.length < 8 || passphrase !== confirmPassphrase}
                    onClick={() => void backupNow()}
                  >
                    {busy === "now" ? "Backing up…" : "Back up to Drive now"}
                  </Button>
                </div>
              </fieldset>
            ) : null}

            {connected ? (
              <fieldset className="flex flex-col gap-3 border border-line p-3">
                <legend className="flex items-center gap-2 px-1">
                  <CloudArrowDown size={13} aria-hidden />
                  <span className="text-[12px] font-medium text-ink">Restore from Drive</span>
                </legend>
                {files.loading ? (
                  <Skeleton className="h-16 w-full" />
                ) : files.error ? (
                  <FormError>{describeError(files.error)}</FormError>
                ) : (files.data?.files ?? []).length === 0 ? (
                  <p className="text-[11.5px] text-ink-3">No backups in Drive yet. Take one above first.</p>
                ) : (
                  <div className="flex flex-wrap items-end gap-2">
                    <div className="min-w-0 flex-1">
                      <Field label="Backup file">
                        <Select
                          value={selectedFile || (files.data?.files[0]?.id ?? "")}
                          onChange={(event) => setSelectedFile(event.target.value)}
                          disabled={busy !== null}
                        >
                          {(files.data?.files ?? []).map((file) => (
                            <option key={file.id} value={file.id}>
                              {file.name}
                              {file.createdAt ? ` · ${file.createdAt}` : ""}
                              {file.size ? ` · ${formatBytes(file.size)}` : ""}
                            </option>
                          ))}
                        </Select>
                      </Field>
                    </div>
                    <a
                      className="inline-flex min-h-11 items-center gap-1.5 border border-line px-3 py-1.5 font-mono text-[10px] uppercase tracking-[0.12em] text-ink-2 hover:border-line-strong hover:text-ink sm:min-h-0"
                      href={api.backupDownloadUrl(selectedFile || (files.data?.files[0]?.id ?? ""))}
                    >
                      <DownloadSimple size={12} aria-hidden /> Download file
                    </a>
                  </div>
                )}
                <div className="flex flex-wrap items-end gap-2">
                  <div className="min-w-0 flex-1">
                    <PasswordInput
                      label="Restore passphrase"
                      value={restorePassphrase}
                      onChange={(event) => setRestorePassphrase(event.target.value)}
                      placeholder="The passphrase this backup was made with"
                      disabled={busy !== null}
                    />
                  </div>
                  <Button
                    type="button"
                    disabled={busy !== null || restorePassphrase.length < 8 || (files.data?.files ?? []).length === 0}
                    onClick={() => void stageFromDrive()}
                  >
                    {busy === "restore" ? "Verifying…" : "Verify & stage restore"}
                  </Button>
                </div>
                <div>
                  <input
                    ref={fileInputRef}
                    type="file"
                    accept=".pmbak,application/octet-stream"
                    className="hidden"
                    onChange={(event) => {
                      const file = event.target.files?.[0];
                      if (file) void stageFromFile(file);
                      event.target.value = "";
                    }}
                  />
                  <Button
                    type="button"
                    variant="quiet"
                    disabled={busy !== null || restorePassphrase.length < 8}
                    onClick={() => fileInputRef.current?.click()}
                  >
                    …or restore from a .pmbak file on this computer
                  </Button>
                </div>
              </fieldset>
            ) : null}
          </>
        )}

        {error ? <FormError>{error}</FormError> : null}
        {note ? <FormNotice>{note}</FormNotice> : null}
      </div>
    </Panel>
  );
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}
