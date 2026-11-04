"use client";

import { useState } from "react";
import Link from "next/link";
import { ArrowUpRight, Check } from "@phosphor-icons/react";
import { api, describeError, type Opportunity } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { Reveal } from "@/components/motion/primitives";
import { Badge, Button, ButtonLink, EmptyState, ErrorNote, Gutter, Panel, PanelHead, Skeleton, Stat } from "@/components/ui/kit";
import { FormError } from "@/components/ui/form";

function Row({ item, onChanged }: { item: Opportunity; onChanged: () => void }) {
  const [date, setDate] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function save() {
    if (!date) {
      setError("Pick a date first.");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await api.patchOpportunity(item.id, { deadlineAt: date });
      onChanged();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  return (
    <li className="px-4 py-4">
      <div className="flex flex-wrap items-start gap-3">
        <div className="min-w-0 flex-1">
          <Link href={`/opportunities/${item.id}`} className="block truncate text-[13px] text-ink underline decoration-line-strong underline-offset-4 hover:decoration-accent">
            {item.title}
          </Link>
          <p className="mt-1 truncate font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">
            {item.companyName} · {item.source}
            {item.location ? ` · ${item.location}` : ""}
          </p>
          <a href={item.url} target="_blank" rel="noreferrer" className="mt-1 inline-flex items-center gap-1 text-[10.5px] text-ink-3 hover:text-ink">
            original posting <ArrowUpRight size={10} weight="bold" aria-hidden />
          </a>
        </div>
        <div className="flex shrink-0 flex-wrap items-center gap-2">
          <input
            type="date"
            value={date}
            onChange={(event) => setDate(event.target.value)}
            aria-label={`Closing date for ${item.title}`}
            className="h-8 border border-line bg-canvas px-2 text-[11.5px] text-ink focus:border-accent focus:outline-none"
          />
          <Button onClick={() => void save()} disabled={busy}>
            <Check size={11} weight="bold" aria-hidden />
            {busy ? "Saving…" : "Set date"}
          </Button>
        </div>
      </div>
      {error ? <div className="mt-2"><FormError>{error}</FormError></div> : null}
    </li>
  );
}

export default function ReviewPage() {
  const queue = useResource(() => api.needsDate());
  const count = useResource(() => api.needsDateCount());

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Find · review queue"
        title={
          <>
            Rows without
            <br />
            a closing date.
          </>
        }
        lede="A posting with no date is not deleted and not shown in the live feed. It waits here until a human supplies the date; the server refuses to move it back into the queue."
        aside={
          <div className="flex items-end gap-8 border-l border-line pl-6">
            <Stat value={count.data?.count ?? (queue.loading ? "—" : (queue.data ?? []).length)} label="need a date" hint="counted by the same query as the list" />
          </div>
        }
      />

      <div className="grid gap-4 lg:grid-cols-12">
        <div className="min-w-0 lg:col-span-8">
          <Reveal>
            <Panel>
              <PanelHead
                label="Queue"
                action={
                  <div className="flex items-center gap-2">
                    <Badge tone="quiet">{(queue.data ?? []).length} shown</Badge>
                    <Button variant="quiet" onClick={() => { queue.reload(); count.reload(); }}>Refresh</Button>
                  </div>
                }
              />
              {queue.error ? (
                <ErrorNote title="The queue did not load" detail={describeError(queue.error)} action={<Button onClick={queue.reload}>Try again</Button>} />
              ) : queue.loading ? (
                <div className="flex flex-col gap-3 p-4"><Skeleton className="h-16 w-full" /><Skeleton className="h-16 w-full" /></div>
              ) : (queue.data ?? []).length === 0 ? (
                <EmptyState
                  title="Nothing is waiting."
                  body="Every stored opportunity has a date. A date is never invented from a posting's text; imports lacking one stay here until resolved."
                  action={<ButtonLink href="/opportunities">Browse opportunities</ButtonLink>}
                />
              ) : (
                <ul className="divide-y divide-line">
                  {(queue.data ?? []).map((item) => (
                    <Row key={item.id} item={item} onChanged={() => { queue.reload(); count.reload(); }} />
                  ))}
                </ul>
              )}
            </Panel>
          </Reveal>
        </div>

        <div className="flex min-w-0 flex-col gap-4 lg:col-span-4">
          <Panel>
            <PanelHead label="Why this exists" />
            <div className="flex flex-col gap-3 p-4 text-[12px] leading-relaxed text-ink-2">
              <p>The live feed hides undated rows so a closing-soon list cannot contain a role with no closing date.</p>
              <p>A date entered here goes through the same deadline parser as an edit on the opportunity page.</p>
              <p>There is no “dismiss” action: dismissing would remove the item from the operator&apos;s view without fixing the data.</p>
            </div>
          </Panel>
          <div className="flex flex-col items-start gap-2">
            <Badge tone="quiet">human-supplied date</Badge>
            <Gutter>The queue is a work list, not a permanent archive. Resolve a row by giving it a date.</Gutter>
          </div>
        </div>
      </div>
    </div>
  );
}
