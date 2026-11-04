"use client";

import { useCallback, useEffect, useState } from "react";
import { ArrowClockwise, PaperPlaneTilt } from "@phosphor-icons/react";
import { api, describeError, type ApplicationHistoryEntry } from "@/lib/api";
import { Button } from "@/components/ui/kit";
import { cn } from "@/lib/utils";

function when(value: string): string {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  return date.toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

function kindLabel(kind: string): string {
  return kind === "application_note" ? "Touchpoint" : "Status";
}

export function ApplicationHistory({
  applicationId,
  role,
}: {
  applicationId: string;
  role: string;
}) {
  const [events, setEvents] = useState<ApplicationHistoryEntry[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState("");
  const [saving, setSaving] = useState(false);

  const load = useCallback(async () => {
    setError(null);
    try {
      setEvents(await api.applicationHistory(applicationId));
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    }
  }, [applicationId]);

  useEffect(() => {
    void load();
  }, [load]);

  async function log(event: React.FormEvent) {
    event.preventDefault();
    const text = note.trim();
    if (!text || saving) return;
    setSaving(true);
    setError(null);
    try {
      await api.logApplicationTouchpoint(applicationId, text);
      setNote("");
      await load();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="mt-3 border-t border-line pt-3">
      <div className="flex items-center justify-between gap-2">
        <span className="gutter">Timeline</span>
        <button
          type="button"
          onClick={() => void load()}
          aria-label={`Refresh history for ${role}`}
          className="grid h-6 w-6 place-items-center text-ink-3 transition-colors hover:text-ink"
        >
          <ArrowClockwise size={11} weight="bold" aria-hidden />
        </button>
      </div>

      {error ? (
        <p role="alert" className="mt-2 text-[10.5px] leading-relaxed text-ink-2">
          {error}
        </p>
      ) : events === null ? (
        <p className="mt-2 text-[10.5px] text-ink-3">Loading history…</p>
      ) : events.length === 0 ? (
        <p className="mt-2 text-[10.5px] leading-relaxed text-ink-3">
          No history yet. A status move or a note appears here.
        </p>
      ) : (
        <ol className="mt-2 flex flex-col gap-2.5">
          {events.map((event) => (
            <li key={event.id} className="relative border-l border-line pl-3">
              <span
                aria-hidden
                className={cn(
                  "absolute -left-[3px] top-1.5 h-1.5 w-1.5 rounded-full",
                  event.kind === "application_note" ? "bg-accent" : "bg-ink-3",
                )}
              />
              <div className="flex items-baseline justify-between gap-2">
                <span className="font-mono text-[8.5px] uppercase tracking-[0.12em] text-ink-3">
                  {kindLabel(event.kind)}
                </span>
                <time
                  dateTime={event.happenedAt}
                  className="shrink-0 font-mono text-[8.5px] text-ink-3"
                >
                  {when(event.happenedAt)}
                </time>
              </div>
              <p className="mt-0.5 break-words text-[10.5px] leading-relaxed text-ink-2">
                {event.summary}
              </p>
            </li>
          ))}
        </ol>
      )}

      <form onSubmit={log} className="mt-3 flex items-end gap-1.5">
        <label className="min-w-0 flex-1">
          <span className="sr-only">New touchpoint for {role}</span>
          <input
            value={note}
            onChange={(event) => setNote(event.target.value)}
            maxLength={500}
            placeholder="Log a call, email or next step…"
            className="h-7 w-full border border-line bg-canvas px-1.5 text-[10.5px] text-ink placeholder:text-ink-3 focus:border-accent focus:outline-none"
          />
        </label>
        <Button
          type="submit"
          variant="quiet"
          disabled={saving || note.trim().length === 0}
          className="h-7 px-2"
          aria-label="Add touchpoint"
        >
          <PaperPlaneTilt size={11} weight="bold" aria-hidden />
          {saving ? "Saving…" : "Add"}
        </Button>
      </form>
    </div>
  );
}
