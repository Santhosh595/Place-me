"use client";

import { useState } from "react";
import { Bell } from "@phosphor-icons/react";
import { api, describeError } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { Badge, Button, Panel, PanelHead, Skeleton } from "@/components/ui/kit";
import { Checkbox, Field, FormError, FormNotice, Input, PasswordInput } from "@/components/ui/form";

/**
 * Settings → Notifications: one field per channel credential.
 *
 * Server rule: absent/blank = keep current (env or previously saved),
 * explicit empty-after-trim from Clear = remove. Values are write-only:
 * the API returns configured/empty state, never the stored values.
 * Saves apply immediately (effective_notify) and survive restarts
 * (sealed in user_preferences.notification_settings).
 */
const CHANNELS = [
  { id: "telegram", label: "Telegram bot", needs: ["telegramBotToken", "telegramChatId"] },
  { id: "discord", label: "Discord webhook", needs: ["discordWebhook"] },
  { id: "ntfy", label: "ntfy topic", needs: ["ntfyTopic"] },
  { id: "email", label: "Email (SMTP)", needs: ["smtpHost", "notifyEmail"] },
] as const;

export function NotificationsPanel() {
  const status = useResource(() => api.notificationStatus());
  const [enabled, setEnabled] = useState<boolean | null>(null);
  const [fields, setFields] = useState<Record<string, string>>({});
  const [cleared, setCleared] = useState<Set<string>>(new Set());
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [testing, setTesting] = useState<string | null>(null);

  const effectiveEnabled = enabled ?? status.data?.enabled ?? true;

  function setField(key: string, value: string) {
    setFields((prev) => ({ ...prev, [key]: value }));
    if (value.trim()) {
      setCleared((prev) => {
        const next = new Set(prev);
        next.delete(key);
        return next;
      });
    }
  }

  function clearField(key: string) {
    setFields((prev) => ({ ...prev, [key]: "" }));
    setCleared((prev) => new Set(prev).add(key));
  }

  function payloadValue(key: string): string | undefined {
    if (cleared.has(key)) return "";
    const v = fields[key]?.trim();
    return v ? v : undefined;
  }

  async function save(event: React.FormEvent) {
    event.preventDefault();
    if (busy) return;
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      const portRaw = fields.smtpPort?.trim();
      await api.setNotifications({
        enabled: effectiveEnabled,
        telegramBotToken: payloadValue("telegramBotToken"),
        telegramChatId: payloadValue("telegramChatId"),
        discordWebhook: payloadValue("discordWebhook"),
        ntfyUrl: payloadValue("ntfyUrl"),
        ntfyTopic: payloadValue("ntfyTopic"),
        smtpHost: payloadValue("smtpHost"),
        smtpPort: portRaw ? Number(portRaw) : undefined,
        smtpUsername: payloadValue("smtpUsername"),
        smtpPassword: payloadValue("smtpPassword"),
        smtpFrom: payloadValue("smtpFrom"),
        notifyEmail: payloadValue("notifyEmail"),
      });
      setFields({});
      setCleared(new Set());
      setNote("Saved. Values are stored sealed and apply immediately — use Send test to verify each channel.");
      status.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  async function test(channel: string) {
    setTesting(channel);
    setError(null);
    setNote(null);
    try {
      const result = await api.notifyTest(channel);
      setNote(
        result.delivered
          ? `${channel} test delivered.`
          : `${channel} test not delivered: ${result.detail}`,
      );
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setTesting(null);
    }
  }

  const textField = (
    key: string,
    label: string,
    opts: { password?: boolean; hint?: string; placeholder?: string; numeric?: boolean } = {},
  ) => (
    <div key={key} className="flex items-end gap-2">
      <div className="min-w-0 flex-1">
        {opts.password ? (
          <PasswordInput
            label={label}
            numeric={opts.numeric}
            value={fields[key] ?? ""}
            onChange={(event) => setField(key, event.target.value)}
            placeholder={opts.placeholder ?? "Leave blank to keep the saved value"}
            disabled={busy}
          />
        ) : (
          <Field label={label} hint={opts.hint}>
            <Input
              value={fields[key] ?? ""}
              onChange={(event) => setField(key, event.target.value)}
              placeholder={opts.placeholder ?? "Leave blank to keep the saved value"}
              disabled={busy}
            />
          </Field>
        )}
      </div>
      {cleared.has(key) ? (
        <span className="pb-2 font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3">cleared</span>
      ) : (
        <Button type="button" variant="quiet" disabled={busy} onClick={() => clearField(key)}>
          Clear
        </Button>
      )}
    </div>
  );

  return (
    <Panel id="settings-notifications">
      <PanelHead
        label="Notifications"
        action={<Bell size={16} aria-hidden />}
      />
      <form onSubmit={save} className="flex flex-col gap-4 p-4">
        <Checkbox
          label="Notifications enabled"
          checked={effectiveEnabled}
          disabled={busy || status.loading}
          onChange={(event) => setEnabled(event.target.checked)}
        />
        <p className="text-[11px] leading-relaxed text-ink-3">
          One field per credential. Leave blank to keep the saved (or environment) value;
          Clear removes it on save. Stored values are never shown back — only whether each
          channel is configured.
        </p>

        {status.loading ? (
          <Skeleton className="h-24 w-full" />
        ) : status.error ? (
          <FormError>{describeError(status.error)}</FormError>
        ) : (
          <div className="flex flex-col gap-5">
            {CHANNELS.map((channel) => {
              const configured = Boolean(status.data?.channels?.[channel.id]);
              return (
                <fieldset key={channel.id} className="flex flex-col gap-3 border border-line p-3">
                  <legend className="flex items-center gap-2 px-1">
                    <span className="text-[12px] font-medium text-ink">{channel.label}</span>
                    <Badge tone={configured ? "solid" : "quiet"}>{configured ? "configured" : "not set"}</Badge>
                  </legend>
                  {channel.id === "telegram" ? (
                    <>
                      {textField("telegramBotToken", "Bot token", { password: true, placeholder: "123456:AA…" })}
                      {textField("telegramChatId", "Chat ID", { placeholder: "e.g. 123456789" })}
                    </>
                  ) : null}
                  {channel.id === "discord" ? (
                    textField("discordWebhook", "Webhook URL", { password: true, placeholder: "https://discord.com/api/webhooks/…" })
                  ) : null}
                  {channel.id === "ntfy" ? (
                    <>
                      {textField("ntfyTopic", "Topic", { placeholder: "my-topic-name" })}
                      {textField("ntfyUrl", "Server URL (optional)", { placeholder: "Leave blank for ntfy.sh" })}
                    </>
                  ) : null}
                  {channel.id === "email" ? (
                    <>
                      {textField("smtpHost", "SMTP host", { placeholder: "smtp.example.com" })}
                      {textField("smtpPort", "SMTP port", { placeholder: "587", numeric: true })}
                      {textField("smtpUsername", "SMTP username")}
                      {textField("smtpPassword", "SMTP password", { password: true })}
                      {textField("smtpFrom", "From address", { placeholder: "alerts@example.com" })}
                      {textField("notifyEmail", "Notify email (recipient)", { placeholder: "you@example.com" })}
                    </>
                  ) : null}
                  <div>
                    <Button
                      type="button"
                      variant="quiet"
                      disabled={testing === channel.id || !configured}
                      onClick={() => void test(channel.id)}
                    >
                      {testing === channel.id ? "Sending…" : `Send ${channel.label} test`}
                    </Button>
                  </div>
                </fieldset>
              );
            })}
          </div>
        )}

        {error ? <FormError>{error}</FormError> : null}
        {note ? <FormNotice>{note}</FormNotice> : null}
        <div>
          <Button type="submit" variant="primary" disabled={busy}>
            {busy ? "Saving…" : "Save notification settings"}
          </Button>
        </div>
      </form>
    </Panel>
  );
}
