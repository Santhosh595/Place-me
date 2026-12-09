"use client";

import { useEffect, useState } from "react";
import { Panel, PanelHead } from "@/components/ui/kit";
import { Checkbox, Field, Input, Select } from "@/components/ui/form";
import { DEFAULT_VOICE, loadVoice } from "@/components/notepad/notepad-panel";

const SETTINGS_KEY = "placeme-notepad-settings:v1";

export function NotepadSettings() {
  const [enabled, setEnabled] = useState(true);
  const [overlay, setOverlay] = useState(false);
  const [autoHide, setAutoHide] = useState(false);
  const [voice, setVoice] = useState(DEFAULT_VOICE);
  const [apiKey, setApiKey] = useState("");

  useEffect(() => {
    setVoice(loadVoice());
    try {
      if ((localStorage.getItem("placeme-notepad-enabled") ?? localStorage.getItem("career-notepad-enabled")) !== null)
        setEnabled((localStorage.getItem("placeme-notepad-enabled") ?? localStorage.getItem("career-notepad-enabled")) === "1");
      if ((localStorage.getItem("placeme-notepad-overlay") ?? localStorage.getItem("career-notepad-overlay")) !== null)
        setOverlay((localStorage.getItem("placeme-notepad-overlay") ?? localStorage.getItem("career-notepad-overlay")) === "1");
      if ((localStorage.getItem("placeme-notepad-autohide") ?? localStorage.getItem("career-notepad-autohide")) !== null)
        setAutoHide((localStorage.getItem("placeme-notepad-autohide") ?? localStorage.getItem("career-notepad-autohide")) === "1");
    } catch { /* ignore */ }
  }, []);

  useEffect(() => {
    try {
      localStorage.setItem("placeme-notepad-enabled", enabled ? "1" : "0");
      localStorage.setItem("placeme-notepad-overlay", overlay ? "1" : "0");
      localStorage.setItem("placeme-notepad-autohide", autoHide ? "1" : "0");
      localStorage.setItem(SETTINGS_KEY, JSON.stringify({
        ...voice,
        apiKeyHint: voice.apiKeyHint ?? (apiKey.trim() ? `····${apiKey.trim().slice(-4)}` : null),
      }));
      window.dispatchEvent(new Event("career-notepad-settings"));
    } catch { /* ignore */ }
  }, [enabled, overlay, autoHide, voice, apiKey]);

  return (
    <Panel>
      <PanelHead label="Quick notepad" />
      <div className="flex flex-col gap-3 p-4">
        <Checkbox label="Enabled — Win+N opens it" checked={enabled} onChange={e => setEnabled(e.target.checked)} />
        <Checkbox label="Auto-hide when clicking outside the notepad" checked={autoHide} onChange={e => setAutoHide(e.target.checked)} />
        <Checkbox label="Display over other apps (offset below header; OS-level always-on-top needs a desktop wrapper)" checked={overlay} onChange={e => setOverlay(e.target.checked)} />
        <p className="text-[11px] leading-relaxed text-ink-3">
          Double-click the notepad to reset its position/size. Drag the header to move it anywhere; drag the top edge or bottom-right corner to resize. Position and size are remembered.
        </p>
        <Checkbox label="Voice agent enabled" checked={voice.enabled} onChange={e => setVoice(v => ({ ...v, enabled: e.target.checked }))} />
        {voice.enabled && (
          <>
            <div className="grid gap-3 sm:grid-cols-2">
              <Field label="Voice provider">
                <Select value={voice.provider} onChange={e => setVoice(v => ({ ...v, provider: e.target.value as "local" | "api" }))}>
                  <option value="local">Local model (e.g. whisper via localhost / browser STT)</option>
                  <option value="api">Hosted API (key required)</option>
                </Select>
              </Field>
              <Field label="Model">
                <Input value={voice.model} onChange={e => setVoice(v => ({ ...v, model: e.target.value }))} placeholder="small-local" />
              </Field>
            </div>
            <Field label="Base URL">
              <Input value={voice.baseUrl} onChange={e => setVoice(v => ({ ...v, baseUrl: e.target.value }))} placeholder="http://127.0.0.1:8080/v1" />
            </Field>
            {voice.provider === "api" && (
              <Field label="API key" hint={voice.apiKeyHint ? `Stored hint ${voice.apiKeyHint}. Leave blank to keep.` : "Only the last four are kept locally; never sent to Career OS API."}>
                <Input type="password" value={apiKey} onChange={e => setApiKey(e.target.value)} autoComplete="new-password" placeholder="sk-…" />
              </Field>
            )}
            <p className="text-[11px] leading-relaxed text-ink-3">
              Voice input uses your browser microphone when available. No audio is sent to the Career OS backend.
            </p>
          </>
        )}
      </div>
    </Panel>
  );
}
