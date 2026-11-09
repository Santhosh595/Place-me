"use client";

import { useState } from "react";
import { api, describeError } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { Badge, Button, EmptyState, ErrorNote, Panel, PanelHead, Skeleton } from "@/components/ui/kit";
import { Field, FormError, Select, Textarea } from "@/components/ui/form";
import { DeleteButton } from "@/components/ui/delete-button";

const KINDS = [
  ["preference", "Preference"],
  ["fact", "Fact"],
  ["decision", "Decision"],
  ["focus", "Current focus"],
  ["follow_up", "Follow-up"],
] as const;

const KIND_LABELS: Record<string, string> = Object.fromEntries(
  KINDS.map(([value, label]) => [value, label]),
);

export function MemoryPanel() {
  const memories = useResource(() => api.memories());
  const [kind, setKind] = useState("preference");
  const [content, setContent] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function add(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const text = content.trim();
    if (!text || busy) return;
    setBusy(true);
    setError(null);
    try {
      await api.createMemory({ kind, content: text });
      setContent("");
      memories.reload();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setBusy(false);
    }
  }

  async function remove(id: string) {
    if (!window.confirm("Forget this memory? The agent will not see it again.")) return;
    setBusy(true);
    setError(null);
    try {
      await api.deleteMemory(id);
      memories.reload();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setBusy(false);
    }
  }

  const rows = memories.data ?? [];

  return (
    <Panel id="settings-memory">
      <PanelHead
        label="Agent memory"
        action={<Badge tone="line">{memories.loading ? "—" : rows.length}</Badge>}
      />
      <p className="border-b border-line px-4 py-3 text-[11.5px] leading-relaxed text-ink-3">
        Durable notes the Copilot reads at the start of a new task. It saves a short note
        when it learns a stable preference, fact, decision or focus, without waiting for a
        proposal. Credentials are refused. Delete anything you do not want it to use.
      </p>

      {memories.error ? (
        <ErrorNote
          title="Memory did not load"
          detail={describeError(memories.error)}
          action={<Button onClick={memories.reload}>Try again</Button>}
        />
      ) : memories.loading ? (
        <div className="p-4">
          <Skeleton className="h-24 w-full" />
        </div>
      ) : rows.length === 0 ? (
        <EmptyState
          title="No memories yet."
          body="The Copilot adds notes as it learns your preferences and decisions, or add one below. It carries them into future tasks."
        />
      ) : (
        <ul className="divide-y divide-line">
          {rows.map((memory) => (
            <li key={memory.id} className="flex items-start gap-3 px-4 py-3">
              <span className="mt-0.5 shrink-0 border border-line px-1.5 py-0.5 font-mono text-[8.5px] uppercase tracking-[0.12em] text-ink-3">
                {KIND_LABELS[memory.kind] ?? memory.kind}
              </span>
              <p className="min-w-0 flex-1 text-[12.5px] leading-relaxed text-ink-2">
                {memory.content}
              </p>
              <DeleteButton
                label="Forget this memory"
                onClick={() => void remove(memory.id)}
                disabled={busy}
              />
            </li>
          ))}
        </ul>
      )}

      <form onSubmit={add} className="flex flex-col gap-3 border-t border-line p-4">
        <Field label="Add a note">
          <Select value={kind} onChange={(event) => setKind(event.target.value)} disabled={busy}>
            {KINDS.map(([value, label]) => (
              <option key={value} value={value}>
                {label}
              </option>
            ))}
          </Select>
        </Field>
        <Textarea
          value={content}
          onChange={(event) => setContent(event.target.value)}
          maxLength={500}
          placeholder="Prefers remote roles and morning interviews."
          disabled={busy}
          aria-label="Memory content"
        />
        {error ? <FormError>{error}</FormError> : null}
        <div className="flex items-center justify-between gap-3">
          <span className="font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3">
            {content.trim().length}/500
          </span>
          <Button type="submit" variant="primary" disabled={busy || !content.trim()}>
            {busy ? "Saving…" : "Add memory"}
          </Button>
        </div>
      </form>
    </Panel>
  );
}
