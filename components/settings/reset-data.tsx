"use client";

import { useState } from "react";
import { WarningCircle } from "@phosphor-icons/react";
import { api, describeError } from "@/lib/api";
import { Button } from "@/components/ui/kit";
import { Field, FormError, FormNotice, Input } from "@/components/ui/form";
import { Panel, PanelHead } from "@/components/ui/kit";

const PHRASE = "RESET MY DATA";

/**
 * Settings → danger zone: return this install to its fresh state.
 *
 * A new user starts with no data (verified: fresh DBs are empty);
 * this is the way back for an install that accumulated synced feeds,
 * demo rows, or another person's data. Typed confirmation only —
 * the backend re-checks the exact phrase before deleting anything.
 * App-lock password, secret.key, and schema survive by design.
 */
export function ResetDataPanel() {
  const [typed, setTyped] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);

  async function reset() {
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      const result = await api.resetData(typed.trim());
      setNote(`Cleared ${result.deletedRows} rows. This install now looks like a fresh one — set up sources and your profile again.`);
      setTyped("");
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Panel id="settings-reset">
      <PanelHead label="Reset data" action={<WarningCircle size={16} aria-hidden />} />
      <div className="flex flex-col gap-3 p-4">
        <p className="text-[12px] leading-relaxed text-ink-2">
          Deletes all user data — opportunities, applications, sources, skills, hackathons,
          college records, documents, reminders, deliveries, agent history, and profile —
          returning this install to its fresh, empty state. Your app password and
          provider-key file stay. This cannot be undone; back up the database first
          if you might want it back.
        </p>
        <Field label={`Type ${PHRASE} to confirm`}>
          <Input
            value={typed}
            onChange={(event) => setTyped(event.target.value)}
            placeholder={PHRASE}
            aria-label={`Type ${PHRASE} to confirm reset`}
          />
        </Field>
        {error ? <FormError>{error}</FormError> : null}
        {note ? <FormNotice>{note}</FormNotice> : null}
        <div>
          <Button
            variant="primary"
            onClick={() => void reset()}
            disabled={busy || typed.trim() !== PHRASE}
          >
            {busy ? "Clearing…" : "Reset my data"}
          </Button>
        </div>
      </div>
    </Panel>
  );
}
