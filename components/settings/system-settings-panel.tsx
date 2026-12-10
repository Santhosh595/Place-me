"use client";

import { ArrowUpRight, CheckCircle, WarningCircle } from "@phosphor-icons/react";
import { api, describeError } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { Reveal } from "@/components/motion/primitives";
import { ThemeToggle } from "@/components/shell/theme-toggle";
import { ProviderSetup } from "@/components/settings/provider-setup";
import { AppearancePanel } from "@/components/settings/appearance-panel";
import { MemoryPanel } from "@/components/settings/memory-panel";
import { SecurityPanel } from "@/components/settings/security-panel";
import { NotepadSettings } from "@/components/settings/notepad-settings";
import { ResetDataPanel } from "@/components/settings/reset-data";
import { NotificationsPanel } from "@/components/settings/notifications-panel";
import { BackupPanel } from "@/components/settings/backup-panel";
import { McpPanel } from "@/components/settings/mcp-panel";
import {
  Badge,
  Button,
  ErrorNote,
  Gutter,
  Panel,
  PanelHead,
  Skeleton,
} from "@/components/ui/kit";
import { cn } from "@/lib/utils";

const COUNT_LABELS: Record<string, string> = {
  opportunities: "Roles collected",
  active: "Still open",
  skills: "Skills tracked",
  resources: "Resources",
  sources: "Sources",
  needsDate: "Missing a date",
};

export function SystemSettingsPanel() {
  const providers = useResource(() => api.providers());
  const settings = useResource(() => api.settings());
  const presets = useResource(() => api.providerPresets());
  const usage = useResource(() => api.usage());
  const preferences = useResource(() => api.preferences());
  const verify = useResource(() => api.verify());

  const active = (providers.data ?? []).find(
    (provider) => provider.id === settings.data?.activeProviderId,
  );

  return (
    <section aria-label="System settings" className="flex flex-col gap-8">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div className="min-w-0">
          <p className="gutter">System · settings</p>
          <h2 className="mt-2 text-[22px] font-semibold leading-[1.05] tracking-[-0.03em] text-ink">
            How this install is wired
          </h2>
          <p className="mt-2 max-w-[62ch] text-[12px] leading-relaxed text-ink-2">
            Runtime facts, the model provider, data health and the exports. Provider keys stay on this machine, and every control below writes through the same API the rest of the app reads.
          </p>
        </div>
        <div className="border-l border-line pl-6">
          <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
            {providers.loading ? "—" : (providers.data ?? []).length}
          </div>
          <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
            providers
          </p>
        </div>
      </div>

      <nav className="flex flex-wrap gap-2" aria-label="Settings sections">
        {[
          ["provider", "Provider"],
          ["health", "Data health"],
          ["theme", "Theme"],
          ["appearance", "Appearance"],
          ["memory", "Memory"],
          ["security", "Security"],
          ["notifications", "Notifications"],
          ["backup", "Backup"],
          ["mcp", "MCP"],
          ["runtime", "Runtime"],
          ["exports", "Exports"],
        ].map(([id, label]) => (
          <a
            key={id}
            href={`#settings-${id}`}
            className="inline-flex min-h-11 sm:min-h-0 items-center border border-line px-3 py-1.5 font-mono text-[10px] uppercase tracking-[0.12em] text-ink-2 hover:border-line-strong hover:text-ink"
          >
            {label}
          </a>
        ))}
      </nav>

      <div className="flex flex-col gap-4">
        <div className="flex min-w-0 flex-col gap-4">
          <Reveal>
            <Panel id="settings-provider">
              <PanelHead
                label="Model provider"
                action={
                  <Badge tone={active ? "solid" : "line"}>
                    {active ? "active" : "none"}
                  </Badge>
                }
              />
              {providers.error || presets.error ? (
                <ErrorNote
                  title="Providers did not load"
                  detail={describeError(providers.error ?? presets.error!)}
                  action={
                    <Button
                      onClick={() => {
                        providers.reload();
                        presets.reload();
                      }}
                    >
                      Try again
                    </Button>
                  }
                />
              ) : providers.loading || presets.loading ? (
                <div className="flex flex-col gap-2 p-4">
                  <Skeleton className="h-12 w-full" />
                  <Skeleton className="h-24 w-full" />
                </div>
              ) : (
                <ProviderSetup
                  providers={providers.data ?? []}
                  presets={presets.data ?? []}
                  settings={settings.data}
                  onChanged={() => {
                    providers.reload();
                    settings.reload();
                    usage.reload();
                  }}
                />
              )}
              <div className="border-t border-line p-4">
                <div className="flex items-baseline justify-between">
                  <span className="font-mono text-[10px] uppercase tracking-[0.14em] text-ink-3">
                    Calls today
                  </span>
                  <span className="mono-num text-[11px] text-ink-2">
                    {usage.data ? `${usage.data.calls}/${usage.data.cap}` : "—"}
                  </span>
                </div>
                {usage.data ? (
                  <div className="mt-2 h-1 w-full bg-line">
                    <div
                      className="h-full bg-accent transition-[width] duration-700"
                      style={{
                        width: `${Math.min(100, Math.round((usage.data.calls / Math.max(1, usage.data.cap)) * 100))}%`,
                      }}
                    />
                  </div>
                ) : null}
                {active && settings.data ? (
                  <p className="mt-3 font-mono text-[10px] uppercase tracking-[0.12em] text-ink-3">
                    timeout {settings.data.timeoutSecs}s ·{" "}
                    {active.isLocal || settings.data.externalConsent
                      ? "authorised"
                      : "consent missing"}
                  </p>
                ) : null}
              </div>
            </Panel>
          </Reveal>

          <Reveal delay={0.05}>
            <Panel id="settings-health">
              <PanelHead
                label="Data health"
                action={
                  verify.data ? (
                    <Badge tone={verify.data.ok ? "solid" : "line"}>
                      {verify.data.ok ? "consistent" : "needs attention"}
                    </Badge>
                  ) : null
                }
              />
              {verify.error ? (
                <ErrorNote
                  title="The verification report did not load"
                  detail={describeError(verify.error)}
                />
              ) : verify.loading ? (
                <div className="p-4">
                  <Skeleton className="h-12 w-full" />
                </div>
              ) : verify.data ? (
                <>
                  <div className="grid grid-cols-2 gap-px bg-line sm:grid-cols-3">
                    {Object.entries(verify.data.counts)
                      .slice(0, 6)
                      .map(([key, value]) => (
                        <div key={key} className="bg-surface px-4 py-3">
                          <p className="mono-num text-[18px] text-ink">{value}</p>
                          <p className="mt-1 font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">
                            {COUNT_LABELS[key] ?? key}
                          </p>
                        </div>
                      ))}
                  </div>
                  {verify.data.problems.length > 0 ? (
                    <ul className="divide-y divide-line border-t border-line">
                      {verify.data.problems.map((problem) => (
                        <li key={problem} className="flex items-start gap-2 px-4 py-2.5">
                          <WarningCircle size={12} className="mt-0.5 shrink-0 text-ink-3" aria-hidden />
                          <span className="text-[11.5px] leading-relaxed text-ink-2">
                            {problem}
                          </span>
                        </li>
                      ))}
                    </ul>
                  ) : (
                    <div className="flex items-center gap-2 border-t border-line px-4 py-3">
                      <CheckCircle size={13} className="text-ink-3" aria-hidden />
                      <span className="text-[11.5px] text-ink-3">No problems reported.</span>
                    </div>
                  )}
                </>
              ) : null}
            </Panel>
          </Reveal>
        </div>

        <div className="flex min-w-0 flex-col gap-4">
          <Reveal delay={0.04}>
            <Panel id="settings-theme">
              <PanelHead label="Theme" />
              <div className="flex items-center justify-between gap-4 p-4">
                <div>
                  <p className="text-[13px] text-ink">Dark or light</p>
                  <p className="mt-1 max-w-[30ch] text-[11.5px] leading-relaxed text-ink-3">
                    The palette below has a dark and light value. This chooses which one the studio applies.
                  </p>
                </div>
                <ThemeToggle />
              </div>
            </Panel>
          </Reveal>

          <Reveal delay={0.06}>
            <AppearancePanel />
          </Reveal>

          <Reveal delay={0.07}>
            <MemoryPanel />
          </Reveal>

          <Reveal delay={0.075}>
            <NotepadSettings />
            <ResetDataPanel />
            <SecurityPanel />
            <NotificationsPanel />
            <BackupPanel />
            <McpPanel />
          </Reveal>

          <Reveal delay={0.08}>
            <Panel id="settings-runtime">
              <PanelHead label="Runtime" />
              {preferences.error ? (
                <ErrorNote title="Runtime facts did not load" detail={describeError(preferences.error)} />
              ) : preferences.loading ? (
                <div className="p-4">
                  <Skeleton className="h-24 w-full" />
                </div>
              ) : (
                <dl className="divide-y divide-line">
                  {[
                    ["Timezone", preferences.data?.timezone ?? "—"],
                    ["Today", preferences.data?.today ?? "—"],
                    ["Template", preferences.data?.template ?? "—"],
                    ["Schema", `v${preferences.data?.schemaVersion ?? "—"}`],
                  ].map(([label, value]) => (
                    <div key={label} className="flex items-baseline justify-between gap-4 px-4 py-3">
                      <dt className="text-[12px] text-ink-3">{label}</dt>
                      <dd className="mono-num truncate text-right text-[11.5px] text-ink-2">
                        {value}
                      </dd>
                    </div>
                  ))}
                </dl>
              )}
            </Panel>
          </Reveal>

          <Reveal delay={0.12}>
            <Panel id="settings-exports">
              <PanelHead label="Exports" />
              <ul className="divide-y divide-line">
                {[
                  ["/api/export", "Database, as JSON"],
                  ["/api/export.csv", "Opportunities, as CSV"],
                  ["/api/calendar.ics", "Deadlines, as iCalendar"],
                  ["/api/audit", "Audit log"],
                ].map(([href, label]) => (
                  <li key={href}>
                    <a
                      href={href}
                      className="flex items-center justify-between gap-3 px-4 py-3 text-[12px] text-ink-2 transition-colors hover:bg-raise/60 hover:text-ink"
                    >
                      {label}
                      <ArrowUpRight size={11} weight="bold" aria-hidden />
                    </a>
                  </li>
                ))}
              </ul>
            </Panel>
          </Reveal>

          <div className={cn("flex flex-wrap items-center gap-2")}>
            <Gutter>
              Provider credentials are written here and never echoed back. Exports are
              reads; they do not change the database.
            </Gutter>
          </div>
        </div>
      </div>
    </section>
  );
}
