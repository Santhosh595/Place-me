"use client";

import { useEffect, useState } from "react";
import { Flask, Plus } from "@phosphor-icons/react";
import {
  api,
  describeError,
  type AgentSettings,
  type Provider,
  type ProviderPreset,
  type ProviderTest,
} from "@/lib/api";
import { Badge, Button } from "@/components/ui/kit";
import { Checkbox, Field, FormError, FormNotice, Input, Select } from "@/components/ui/form";
import { DeleteButton } from "@/components/ui/delete-button";

function isLocal(provider: Provider): boolean {
  return Boolean(provider.is_local ?? provider.isLocal);
}

function keyHint(provider: Provider): string | null {
  return provider.key_hint ?? provider.keyHint ?? null;
}

function ProviderCard({
  provider,
  active,
  busy,
  onChanged,
}: {
  provider: Provider;
  active: boolean;
  busy: boolean;
  onChanged: () => void;
}) {
  const [editing, setEditing] = useState(false);
  const [label, setLabel] = useState(provider.label);
  const [baseUrl, setBaseUrl] = useState(provider.base_url ?? provider.baseUrl ?? "");
  const [model, setModel] = useState(provider.model);
  const [apiKey, setApiKey] = useState("");
  const [clearKey, setClearKey] = useState(false);
  const [enabled, setEnabled] = useState(provider.enabled ?? true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [models, setModels] = useState<string[] | null>(null);
  const [loadingModels, setLoadingModels] = useState(false);

  async function save(event: React.FormEvent) {
    event.preventDefault();
    if (!label.trim()) {
      setError("A label is required.");
      return;
    }
    if (apiKey.trim() && apiKey.trim().length < 4) {
      setError("That key looks too short to be useful.");
      return;
    }
    setSaving(true);
    setError(null);
    setNote(null);
    try {
      await api.updateProvider(provider.id, {
        label: label.trim(),
        baseUrl: baseUrl.trim(),
        model: model.trim(),
        ...(apiKey.trim() ? { apiKey: apiKey.trim() } : {}),
        ...(clearKey ? { clearKey: true } : {}),
        enabled,
      });
      setApiKey("");
      setClearKey(false);
      setEditing(false);
      setNote("Provider updated.");
      onChanged();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setSaving(false);
    }
  }

  async function remove() {
    if (!window.confirm(`Delete the provider “${provider.label}”? Its stored key is removed with it.`)) return;
    setSaving(true);
    setError(null);
    try {
      await api.deleteProvider(provider.id);
      onChanged();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
      setSaving(false);
    }
  }

  async function fetchModels() {
    setLoadingModels(true);
    setError(null);
    try {
      const result = await api.providerModels(provider.id);
      setModels(result.models);
      if (result.models.length === 0) setNote("The provider returned no models.");
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setLoadingModels(false);
    }
  }

  return (
    <li className="px-4 py-3">
      <div className="flex flex-wrap items-start gap-3">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <p className="truncate text-[13px] text-ink">{provider.label}</p>
            {active ? <Badge tone="solid">active</Badge> : null}
            {isLocal(provider) ? <Badge tone="quiet">local</Badge> : null}
            {provider.enabled === false ? <Badge tone="quiet">disabled</Badge> : null}
          </div>
          <p className="mt-1 truncate font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">
            {provider.model}
            {keyHint(provider) ? ` · key ····${keyHint(provider)}` : " · no key stored"}
          </p>
        </div>
        <div className="flex shrink-0 gap-1.5">
          <Button variant="quiet" onClick={() => setEditing((open) => !open)} disabled={busy || saving}>
            {editing ? "Close" : "Edit"}
          </Button>
          <DeleteButton
            label={`Delete ${provider.label}`}
            onClick={() => void remove()}
            disabled={busy || saving}
          />
        </div>
      </div>
      {note ? <p role="status" className="mt-2 text-[10.5px] text-ink-2">{note}</p> : null}
      {error ? <p role="alert" className="mt-2 text-[11px] text-ink-2">{error}</p> : null}
      {editing ? (
        <form onSubmit={save} className="mt-3 flex flex-col gap-3 border-t border-line pt-3">
          <div className="grid gap-3 sm:grid-cols-2">
            <Field label="Label">
              <Input value={label} onChange={(event) => setLabel(event.target.value)} />
            </Field>
            <Field label="Model">
              <Input value={model} onChange={(event) => setModel(event.target.value)} list={`models-${provider.id}`} />
              {models ? (
                <datalist id={`models-${provider.id}`}>
                  {models.map((item) => <option key={item} value={item} />)}
                </datalist>
              ) : null}
            </Field>
          </div>
          <Field label="Base URL">
            <Input value={baseUrl} onChange={(event) => setBaseUrl(event.target.value)} />
          </Field>
          <Field label="New API key" hint="Leave blank to keep the stored key. Selecting clear removes it.">
            <Input type="password" value={apiKey} onChange={(event) => { setApiKey(event.target.value); setClearKey(false); }} autoComplete="new-password" />
          </Field>
          <div className="flex flex-wrap items-center gap-4">
            <Checkbox label="Provider enabled" checked={enabled} onChange={(event) => setEnabled(event.target.checked)} />
            <Checkbox label="Clear the stored key" checked={clearKey} onChange={(event) => { setClearKey(event.target.checked); setApiKey(""); }} />
          </div>
          <div className="flex flex-wrap gap-2">
            <Button type="submit" variant="primary" disabled={saving}>{saving ? "Saving…" : "Save provider"}</Button>
            <Button type="button" onClick={() => void fetchModels()} disabled={loadingModels || saving}>
              <Flask size={11} weight="bold" aria-hidden />
              {loadingModels ? "Reading…" : "Fetch models"}
            </Button>
          </div>
        </form>
      ) : null}
    </li>
  );
}

export function ProviderSetup({
  providers,
  settings,
  presets,
  onChanged,
}: {
  providers: Provider[];
  settings: AgentSettings | null;
  presets: ProviderPreset[];
  onChanged: () => void;
}) {
  const [adding, setAdding] = useState(providers.length === 0);
  const [presetId, setPresetId] = useState(presets[0]?.id ?? "custom");
  const [label, setLabel] = useState(presets[0]?.label ?? "");
  const [baseUrl, setBaseUrl] = useState(presets[0]?.baseUrl ?? "");
  const [model, setModel] = useState(presets[0]?.defaultModel ?? "");
  const [apiKey, setApiKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [tests, setTests] = useState<Record<string, ProviderTest>>({});
  const [testing, setTesting] = useState<string | null>(null);

  const [activeId, setActiveId] = useState(settings?.activeProviderId ?? "");
  const [consent, setConsent] = useState(settings?.externalConsent ?? false);
  const [sharePersonal, setSharePersonal] = useState(
    settings?.sharePersonalDetails ?? false,
  );
  const [timeout, setTimeoutSecs] = useState(String(settings?.timeoutSecs ?? 60));
  const [cap, setCap] = useState(String(settings?.dailyCallCap ?? 200));
  const [saving, setSaving] = useState(false);
  const [settingsError, setSettingsError] = useState<string | null>(null);
  const [settingsNote, setSettingsNote] = useState<string | null>(null);

  useEffect(() => {
    setActiveId(settings?.activeProviderId ?? "");
    setConsent(settings?.externalConsent ?? false);
    setSharePersonal(settings?.sharePersonalDetails ?? false);
    setTimeoutSecs(String(settings?.timeoutSecs ?? 60));
    setCap(String(settings?.dailyCallCap ?? 200));
  }, [settings]);

  const preset = presets.find((item) => item.id === presetId);

  function choosePreset(id: string) {
    setPresetId(id);
    const next = presets.find((item) => item.id === id);
    if (!next) return;
    setLabel(next.label);
    setBaseUrl(next.baseUrl);
    setModel(next.defaultModel);
    setApiKey("");
  }

  async function addProvider(event: React.FormEvent) {
    event.preventDefault();
    if (busy) return;
    if (!label.trim()) {
      setError("A label is required.");
      return;
    }
    if (!baseUrl.trim()) {
      setError("This preset needs a base URL.");
      return;
    }
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const created = await api.createProvider({
        preset: presetId,
        label: label.trim(),
        baseUrl: baseUrl.trim() || undefined,
        model: model.trim() || undefined,
        apiKey: apiKey.trim() || undefined,
        isLocal: preset?.isLocal ?? false,
        enabled: true,
      });
      setNotice(`${created.label} added. Select it as active, then test it.`);
      setApiKey("");
      onChanged();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  async function test(provider: Provider) {
    setTesting(provider.id);
    setError(null);
    try {
      const outcome = await api.testProvider(provider.id);
      setTests((current) => ({ ...current, [provider.id]: outcome }));
      onChanged();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setTesting(null);
    }
  }

  async function saveSettings(event: React.FormEvent) {
    event.preventDefault();
    if (saving || !settings) return;
    const timeoutNumber = Number(timeout);
    const capNumber = Number(cap);
    if (!Number.isFinite(timeoutNumber) || timeoutNumber < 1) {
      setSettingsError("Timeout must be a positive number of seconds.");
      return;
    }
    if (!Number.isFinite(capNumber) || capNumber < 1) {
      setSettingsError("Daily cap must be at least one call.");
      return;
    }
    setSaving(true);
    setSettingsError(null);
    setSettingsNote(null);
    try {
      await api.saveAgentSettings({
        activeProviderId: activeId || null,
        externalConsent: consent,
        sharePersonalDetails: sharePersonal,
        timeoutSecs: timeoutNumber,
        dailyCallCap: capNumber,
      });
      setSettingsNote("Agent settings saved.");
      onChanged();
    } catch (cause) {
      setSettingsError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="flex flex-col">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-4 py-2.5">
        <span className="gutter">Configured</span>
        <Button variant="quiet" onClick={() => setAdding((open) => !open)}>
          <Plus size={11} weight="bold" aria-hidden />
          {adding ? "Close" : "Add provider"}
        </Button>
      </div>

      {providers.length === 0 ? (
        <p className="px-4 py-4 text-[12.5px] leading-relaxed text-ink-2">
          No provider is configured. The copilot will refuse a run with 409 rather than
          pretend to answer. Add a local endpoint or a hosted key below.
        </p>
      ) : (
        <ul className="divide-y divide-line">
          {providers.map((provider) => {
            const outcome = tests[provider.id];
            const isActive = provider.id === settings?.activeProviderId;
            return (
              <div key={provider.id}>
                <ProviderCard provider={provider} active={isActive} busy={busy} onChanged={onChanged} />
                <div className="flex flex-wrap items-center gap-2 px-4 pb-3">
                  <Button onClick={() => void test(provider)} disabled={testing === provider.id || busy}>
                    <Flask size={11} weight="bold" aria-hidden />
                    {testing === provider.id ? "Testing…" : "Test connection"}
                  </Button>
                  {outcome ? (
                    <p role="status" className="font-mono text-[10px] leading-relaxed text-ink-2">
                      {outcome.ok
                        ? `reachable · ${outcome.latencyMs}ms${outcome.model ? ` · ${outcome.model}` : ""}`
                        : `failed · ${outcome.error ?? "the provider did not answer"}`}
                    </p>
                  ) : null}
                </div>
              </div>
            );
          })}
        </ul>
      )}

      {adding ? (
        <form onSubmit={addProvider} className="flex flex-col gap-3 border-t border-line p-4">
          <div className="grid gap-3 sm:grid-cols-2">
            <Field label="Preset">
              <Select value={presetId} onChange={(event) => choosePreset(event.target.value)}>
                {presets.map((item) => (
                  <option key={item.id} value={item.id}>
                    {item.label}
                  </option>
                ))}
              </Select>
            </Field>
            <Field label="Label">
              <Input value={label} onChange={(event) => setLabel(event.target.value)} required />
            </Field>
          </div>
          {preset?.note ? <p className="text-[11px] leading-relaxed text-ink-3">{preset.note}</p> : null}
          <div className="grid gap-3 sm:grid-cols-2">
            <Field label="Base URL" hint={preset?.baseUrl ? "Prefilled from the preset; edit only if you run a proxy." : "Required for this preset."}>
              <Input value={baseUrl} onChange={(event) => setBaseUrl(event.target.value)} placeholder="https://…/v1" />
            </Field>
            <Field label="Model">
              <Input value={model} onChange={(event) => setModel(event.target.value)} placeholder="model-name" />
            </Field>
          </div>
          <Field
            label="API key"
            hint="Stored locally. Only the last four characters are ever returned; leave blank for a local endpoint."
          >
            <Input
              type="password"
              value={apiKey}
              onChange={(event) => setApiKey(event.target.value)}
              placeholder="sk-…"
              autoComplete="off"
            />
          </Field>
          {error ? <FormError>{error}</FormError> : null}
          <div className="flex flex-wrap items-center gap-2">
            <Button type="submit" variant="primary" disabled={busy}>
              {busy ? "Adding…" : "Add provider"}
            </Button>
            <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
              the key is never shown again
            </span>
          </div>
        </form>
      ) : null}

      {notice ? (
        <div className="border-t border-line px-4 py-3">
          <FormNotice>{notice}</FormNotice>
        </div>
      ) : null}

      <form onSubmit={saveSettings} className="flex flex-col gap-3 border-t border-line p-4">
        <div className="flex items-baseline justify-between gap-3">
          <span className="gutter">Agent settings</span>
          {!settings ? <span className="text-[11px] text-ink-3">not loaded</span> : null}
        </div>
        <div className="grid gap-3 sm:grid-cols-3">
          <Field label="Active provider">
            <Select value={activeId} onChange={(event) => setActiveId(event.target.value)} disabled={!settings}>
              <option value="">none</option>
              {providers.map((provider) => (
                <option key={provider.id} value={provider.id}>
                  {provider.label}
                </option>
              ))}
            </Select>
          </Field>
          <Field label="Timeout (seconds)">
            <Input
              type="number"
              min={1}
              value={timeout}
              onChange={(event) => setTimeoutSecs(event.target.value)}
              disabled={!settings}
            />
          </Field>
          <Field label="Daily call cap">
            <Input
              type="number"
              min={1}
              value={cap}
              onChange={(event) => setCap(event.target.value)}
              disabled={!settings}
            />
          </Field>
        </div>
        <Checkbox
          checked={consent}
          onChange={(event) => setConsent(event.target.checked)}
          disabled={!settings}
          label="Allow calls to an external provider. A local provider does not need this; consent is checked before every remote run."
        />
        <Checkbox
          checked={sharePersonal}
          onChange={(event) => setSharePersonal(event.target.checked)}
          disabled={!settings}
          label="Let the agent see personal details (name, college, contact details, raw resume text). Off by default; skills, goals and counts are still shared."
        />
        {settingsError ? <FormError>{settingsError}</FormError> : null}
        {settingsNote ? <FormNotice>{settingsNote}</FormNotice> : null}
        <div className="flex flex-wrap items-center gap-2">
          <Button type="submit" variant="primary" disabled={saving || !settings}>
            {saving ? "Saving…" : "Save agent settings"}
          </Button>
          <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
            writes only the settings row
          </span>
        </div>
      </form>
    </div>
  );
}
