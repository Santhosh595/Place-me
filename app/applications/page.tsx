"use client";

import { useState } from "react";
import Link from "next/link";
import { ClockCounterClockwise, MagnifyingGlass, PencilSimple, Plus } from "@phosphor-icons/react";
import { DeleteButton } from "@/components/ui/delete-button";
import { api, describeError, type Application, type GrowthItem } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import {
  APPLICATION_COLUMNS,
  APPLICATION_STATUSES,
  applicationColumn,
  applicationStatusLabel,
} from "@/lib/status";
import { PageHeader } from "@/components/page-header";
import { Stagger, StaggerItem } from "@/components/motion/primitives";
import { ApplicationForm } from "@/components/applications/application-form";
import { ApplicationHistory } from "@/components/applications/history";
import { PageAssistant } from "@/components/agent/page-assistant";
import {
  Badge,
  Button,
  ButtonLink,
  ErrorNote,
  Gutter,
  Panel,
  Skeleton,
} from "@/components/ui/kit";
import { cn } from "@/lib/utils";

function Card({
  item,
  busy,
  variants,
  onStatus,
  onDelete,
  onEdit,
}: {
  item: Application;
  busy: boolean;
  variants: GrowthItem[];
  onStatus: (status: string) => void;
  onDelete: () => void;
  onEdit: (patch: {
    appliedAt?: string | null;
    source?: string | null;
    resumeVariantId?: string | null;
    nextStep?: string | null;
    nextStepAt?: string | null;
    notes?: string | null;
    links?: string[];
  }) => Promise<void>;
}) {
  const [editing, setEditing] = useState(false);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [appliedAt, setAppliedAt] = useState(item.appliedAt?.slice(0, 10) ?? "");
  const [source, setSource] = useState(item.source ?? "");
  const [resumeVariantId, setResumeVariantId] = useState(item.resumeVariantId ?? "");
  const [nextStep, setNextStep] = useState(item.nextStep ?? "");
  const [nextStepAt, setNextStepAt] = useState(item.nextStepAt?.slice(0, 10) ?? "");
  const [notes, setNotes] = useState(item.notes ?? "");
  const [links, setLinks] = useState(item.links.join("\n"));
  const [saving, setSaving] = useState(false);

  async function save(event: React.FormEvent) {
    event.preventDefault();
    setSaving(true);
    try {
      await onEdit({
        appliedAt: appliedAt || null,
        source: source.trim() || null,
        resumeVariantId: resumeVariantId || null,
        nextStep: nextStep.trim() || null,
        nextStepAt: nextStepAt || null,
        notes: notes.trim() || null,
        links: links.split("\n").map((line) => line.trim()).filter(Boolean),
      });
      setEditing(false);
    } finally {
      setSaving(false);
    }
  }
  const company = item.companyNameKnown ? item.companyName : item.company;
  const body = (
    <>
      <p className="text-[12.5px] leading-snug text-ink transition-colors group-hover:text-accent">
        {item.role}
      </p>
      <p className="mt-1 truncate font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
        {company}
      </p>
    </>
  );

  return (
    <div className="group border border-line bg-canvas/60 p-3 transition-colors hover:border-line-strong">
      {item.opportunityId ? (
        <Link href={`/opportunities/${item.opportunityId}`} className="block">
          {body}
        </Link>
      ) : (
        <div>{body}</div>
      )}

      <div className="mt-2 flex flex-wrap items-center gap-1.5">
        {item.forced ? <Badge tone="quiet">forced</Badge> : null}
        {item.nextStepAt && item.nextStepAt.slice(0, 10) < new Date().toISOString().slice(0, 10) ? (
          <Badge tone="quiet" className="border-accent text-accent">overdue</Badge>
        ) : null}
        {item.appliedAt ? (
          <span className="font-mono text-[9px] uppercase tracking-[0.08em] text-ink-3">
            applied {item.appliedAt.slice(0, 10)}
          </span>
        ) : null}
      </div>

      <div className="mt-3 flex items-center gap-1.5 border-t border-line pt-2">
        <label className="min-w-0 flex-1">
          <span className="sr-only">Status for {item.role}</span>
          <select
            value={item.status}
            disabled={busy}
            onChange={(event) => onStatus(event.target.value)}
            className="h-7 w-full border border-line bg-canvas px-1.5 font-mono text-[9.5px] uppercase tracking-[0.06em] text-ink-2 focus:border-accent focus:outline-none disabled:opacity-40"
          >
            {APPLICATION_STATUSES.map((status) => (
              <option key={status.value} value={status.value}>
                {status.label}
              </option>
            ))}
          </select>
        </label>
        <button
          type="button"
          onClick={() => setHistoryOpen((open) => !open)}
          disabled={busy}
          aria-label={`History for ${item.role}`}
          aria-expanded={historyOpen}
          className="grid h-7 w-7 shrink-0 place-items-center border border-line text-ink-3 transition-colors hover:border-line-strong hover:text-ink disabled:opacity-40"
        >
          <ClockCounterClockwise size={11} weight="bold" aria-hidden />
        </button>
        <button
          type="button"
          onClick={() => setEditing((open) => !open)}
          disabled={busy}
          aria-label={`Edit application for ${item.role}`}
          className="grid h-7 w-7 shrink-0 place-items-center border border-line text-ink-3 transition-colors hover:border-line-strong hover:text-ink disabled:opacity-40"
        >
          <PencilSimple size={11} weight="bold" aria-hidden />
        </button>
        <DeleteButton
          label={`Delete application for ${item.role}`}
          onClick={onDelete}
          disabled={busy}
        />
      </div>

      {editing ? (
        <form onSubmit={save} className="mt-3 flex flex-col gap-2 border-t border-line pt-2">
          <div className="grid grid-cols-2 gap-2">
            <label className="flex flex-col gap-1">
              <span className="font-mono text-[8.5px] uppercase tracking-[0.12em] text-ink-3">Source</span>
              <input
                value={source}
                onChange={(event) => setSource(event.target.value)}
                className="h-7 w-full border border-line bg-canvas px-1.5 text-[10.5px] text-ink focus:border-accent focus:outline-none"
                placeholder="Referral"
              />
            </label>
            <label className="flex flex-col gap-1">
              <span className="font-mono text-[8.5px] uppercase tracking-[0.12em] text-ink-3">Resume variant</span>
              <select
                value={resumeVariantId}
                onChange={(event) => setResumeVariantId(event.target.value)}
                className="h-7 w-full border border-line bg-canvas px-1 font-mono text-[9px] uppercase tracking-[0.06em] text-ink-2 focus:border-accent focus:outline-none"
              >
                <option value="">none</option>
                {variants.map((variant) => (
                  <option key={variant.id} value={variant.id}>{variant.title}</option>
                ))}
              </select>
            </label>
          </div>
          <label className="flex flex-col gap-1">
            <span className="font-mono text-[8.5px] uppercase tracking-[0.12em] text-ink-3">Next step</span>
            <input
              value={nextStep}
              onChange={(event) => setNextStep(event.target.value)}
              className="h-7 w-full border border-line bg-canvas px-1.5 text-[11px] text-ink focus:border-accent focus:outline-none"
              placeholder="Follow up with recruiter"
            />
          </label>
          <div className="grid grid-cols-2 gap-2">
            <label className="flex flex-col gap-1">
              <span className="font-mono text-[8.5px] uppercase tracking-[0.12em] text-ink-3">Applied</span>
              <input
                type="date"
                value={appliedAt}
                onChange={(event) => setAppliedAt(event.target.value)}
                className="h-7 w-full border border-line bg-canvas px-1 text-[10.5px] text-ink focus:border-accent focus:outline-none"
              />
            </label>
            <label className="flex flex-col gap-1">
              <span className="font-mono text-[8.5px] uppercase tracking-[0.12em] text-ink-3">Next step on</span>
              <input
                type="date"
                value={nextStepAt}
                onChange={(event) => setNextStepAt(event.target.value)}
                className="h-7 w-full border border-line bg-canvas px-1 text-[10.5px] text-ink focus:border-accent focus:outline-none"
              />
            </label>
          </div>
          <label className="flex flex-col gap-1">
            <span className="font-mono text-[8.5px] uppercase tracking-[0.12em] text-ink-3">Notes</span>
            <textarea
              value={notes}
              onChange={(event) => setNotes(event.target.value)}
              className="min-h-14 w-full resize-y border border-line bg-canvas px-1.5 py-1 text-[11px] leading-relaxed text-ink focus:border-accent focus:outline-none"
            />
          </label>
          <label className="flex flex-col gap-1">
            <span className="font-mono text-[8.5px] uppercase tracking-[0.12em] text-ink-3">Links</span>
            <textarea
              value={links}
              onChange={(event) => setLinks(event.target.value)}
              className="min-h-12 w-full resize-y border border-line bg-canvas px-1.5 py-1 font-mono text-[10px] leading-relaxed text-ink focus:border-accent focus:outline-none"
              placeholder="One URL per line"
            />
          </label>
          <div className="flex gap-1.5">
            <Button type="submit" variant="primary" disabled={saving}>{saving ? "Saving…" : "Save"}</Button>
            <Button variant="quiet" onClick={() => setEditing(false)}>Cancel</Button>
          </div>
        </form>
      ) : null}

      {item.nextStep ? (
        <p className="mt-2 text-[11px] leading-relaxed text-ink-2">
          {item.nextStep}
          {item.nextStepAt ? (
            <span className="mt-0.5 block font-mono text-[9px] uppercase tracking-[0.08em] text-ink-3">
              {item.nextStepAt.slice(0, 10)}
            </span>
          ) : null}
        </p>
      ) : null}

      {historyOpen ? (
        <ApplicationHistory applicationId={item.id} role={item.role} />
      ) : null}
    </div>
  );
}

export default function ApplicationsPage() {
  const applications = useResource(() => api.applications());
  const variants = useResource(() => api.growthItems("resume_variant"));
  const [adding, setAdding] = useState(false);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [focus, setFocus] = useState<"all" | "due" | "next">("all");

  const rows = applications.data ?? [];
  const active = rows.filter((item) => applicationColumn(item.status) !== "closed").length;
  const today = new Date().toISOString().slice(0, 10);
  const dueCount = rows.filter(
    (item) =>
      applicationColumn(item.status) !== "closed" &&
      item.nextStepAt !== null &&
      item.nextStepAt.slice(0, 10) <= today,
  ).length;
  const nextCount = rows.filter((item) => item.nextStepAt !== null).length;
  const term = query.trim().toLowerCase();
  const visibleRows = rows.filter((item) => {
    if (term) {
      const haystack = [
        item.company,
        item.companyName,
        item.role,
        item.source ?? "",
        item.notes ?? "",
        item.nextStep ?? "",
      ]
        .join(" ")
        .toLowerCase();
      if (!haystack.includes(term)) return false;
    }
    if (
      focus === "due" &&
      !(
        applicationColumn(item.status) !== "closed" &&
        item.nextStepAt &&
        item.nextStepAt.slice(0, 10) <= today
      )
    ) {
      return false;
    }
    if (focus === "next" && item.nextStepAt === null) return false;
    return true;
  });
  const filtering = term.length > 0 || focus !== "all";
  const assistantContext = [
    `${rows.length} applications tracked; ${active} open.`,
    ...rows.slice(0, 50).map((item) => {
      const company = item.companyNameKnown ? item.companyName : item.company;
      const due = item.nextStepAt ? ` on ${item.nextStepAt.slice(0, 10)}` : "";
      return `- ${item.role} at ${company}: ${applicationStatusLabel(item.status)}; next step: ${item.nextStep ?? "none"}${due}`;
    }),
    rows.length > 50 ? `Only the first 50 of ${rows.length} rows are included.` : "",
  ]
    .filter(Boolean)
    .join("\n")
    .slice(0, 12000);

  async function updateStatus(item: Application, status: string) {
    if (status === item.status) return;
    setBusyId(item.id);
    setActionError(null);
    setNote(null);
    try {
      await api.patchApplication(item.id, { status, force: true });
      applications.reload();
      setNote(`${item.role} moved to ${APPLICATION_STATUSES.find((s) => s.value === status)?.label ?? status}.`);
    } catch (cause) {
      setActionError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusyId(null);
    }
  }

  async function edit(item: Application, patch: {
    appliedAt?: string | null;
    source?: string | null;
    resumeVariantId?: string | null;
    nextStep?: string | null;
    nextStepAt?: string | null;
    notes?: string | null;
    links?: string[];
  }) {
    setBusyId(item.id);
    setActionError(null);
    try {
      await api.patchApplication(item.id, patch);
      applications.reload();
      setNote(`${item.role} updated.`);
    } catch (cause) {
      setActionError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
      throw cause;
    } finally {
      setBusyId(null);
    }
  }

  async function remove(item: Application) {
    if (!window.confirm(`Delete the application for “${item.role}” at ${item.companyNameKnown ? item.companyName : item.company}?`)) {
      return;
    }
    setBusyId(item.id);
    setActionError(null);
    setNote(null);
    try {
      await api.deleteApplication(item.id);
      applications.reload();
      setNote("Application deleted.");
    } catch (cause) {
      setActionError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusyId(null);
    }
  }

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Find · applications"
        title={
          <>
            A pipeline,
            <br />
            not a pile.
          </>
        }
        lede="Every role you are tracking, in the order it actually moves. Search the board, filter for next steps, or open a card's clock for its status and touchpoint history."
        aside={
          <div className="flex items-end gap-8 border-l border-line pl-6">
            <div>
              <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
                {applications.loading ? "—" : rows.length}
              </div>
              <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
                tracked
              </p>
            </div>
            <div className="hidden sm:block">
              <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
                {applications.loading ? "—" : active}
              </div>
              <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
                open
              </p>
            </div>
          </div>
        }
      />

      <div className="flex flex-wrap items-center justify-between gap-3">
        <p className="font-mono text-[10px] uppercase tracking-[0.12em] text-ink-3">
          {rows.length === 0
            ? "no applications yet"
            : filtering
              ? `${visibleRows.length} of ${rows.length} rows · filtered`
              : `${rows.length} rows · stored status is the source of truth`}
        </p>
        <div className="flex flex-wrap gap-2">
          <ButtonLink href="/opportunities" variant="quiet">
            Browse opportunities
          </ButtonLink>
          <ButtonLink href="/browser" variant="quiet">
            Browser apply
          </ButtonLink>
          <Button variant="primary" onClick={() => setAdding((open) => !open)}>
            <Plus size={12} weight="bold" aria-hidden />
            {adding ? "Close form" : "Track a role"}
          </Button>
        </div>
      </div>

      {rows.length > 0 ? (
        <div className="flex flex-col gap-3 border-y border-line py-3 lg:flex-row lg:items-center lg:justify-between">
          <label className="relative min-w-0 flex-1">
            <span className="sr-only">Search applications</span>
            <MagnifyingGlass
              size={13}
              weight="bold"
              aria-hidden
              className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-ink-3"
            />
            <input
              type="search"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              placeholder="Search company, role, source, note…"
              className="h-9 w-full border border-line bg-canvas pl-8 pr-8 text-[12px] text-ink placeholder:text-ink-3 focus:border-accent focus:outline-none"
            />
            {query ? (
              <button
                type="button"
                onClick={() => setQuery("")}
                aria-label="Clear search"
                className="absolute right-2 top-1/2 -translate-y-1/2 text-[15px] leading-none text-ink-3 hover:text-ink"
              >
                ×
              </button>
            ) : null}
          </label>
          <div className="flex flex-wrap gap-1.5" role="group" aria-label="Application filters">
            {([
              ["all", `All ${rows.length}`],
              ["due", `Needs action ${dueCount}`],
              ["next", `Has next step ${nextCount}`],
            ] as const).map(([value, label]) => (
              <button
                key={value}
                type="button"
                onClick={() => setFocus(value)}
                aria-pressed={focus === value}
                className={cn(
                  "h-8 border px-2.5 font-mono text-[10px] uppercase tracking-[0.1em] transition-colors",
                  focus === value
                    ? "border-ink bg-ink text-canvas"
                    : "border-line text-ink-2 hover:border-line-strong hover:text-ink",
                )}
              >
                {label}
              </button>
            ))}
          </div>
        </div>
      ) : null}

      {note ? (
        <p role="status" className="border border-line px-3 py-2 text-[11.5px] text-ink-2">
          {note}
        </p>
      ) : null}
      {actionError ? (
        <p role="alert" className="border border-line-strong px-3 py-2 text-[11.5px] text-ink-2">
          {actionError}
        </p>
      ) : null}

      {adding ? (
        <ApplicationForm
          onCancel={() => setAdding(false)}
          onCreated={() => {
            applications.reload();
            setAdding(false);
            setNote("Added to the pipeline.");
          }}
        />
      ) : null}

      {applications.error ? (
        <Panel>
          <ErrorNote
            title="Applications did not load"
            detail={describeError(applications.error)}
            action={<Button onClick={applications.reload}>Try again</Button>}
          />
        </Panel>
      ) : applications.loading ? (
        <div className="grid gap-3 md:grid-cols-3 xl:grid-cols-6">
          {APPLICATION_COLUMNS.map((column) => (
            <Skeleton key={column.id} className="h-40" />
          ))}
        </div>
      ) : rows.length === 0 ? (
        <Panel>
          <div className="flex flex-col gap-6 p-5 md:p-8">
            <div>
              <Badge>empty pipeline</Badge>
              <h2 className="mt-4 text-[22px] font-semibold tracking-[-0.03em] text-ink">
                Nothing tracked yet.
              </h2>
              <p className="mt-2 max-w-[54ch] text-[13px] leading-relaxed text-ink-2">
                Track a role from Opportunities and it appears in Wishlist. Moving it forward
                writes the same status the API stores — there is no separate copy of the
                pipeline on this page.
              </p>
            </div>
            <div className="grid gap-px bg-line md:grid-cols-3 xl:grid-cols-6" aria-hidden>
              {APPLICATION_COLUMNS.map((column) => (
                <div key={column.id} className="bg-canvas p-3">
                  <p className="gutter">{column.label}</p>
                  <div className="mt-4 flex flex-col gap-2">
                    {[0, 1].map((index) => (
                      <div
                        key={index}
                        className={cn(
                          "h-10 border border-dashed border-line",
                          index === 1 && "opacity-50",
                        )}
                      />
                    ))}
                  </div>
                </div>
              ))}
            </div>
            <div className="flex flex-wrap gap-2">
              <Button onClick={() => setAdding(true)}>Track a role</Button>
              <ButtonLink href="/opportunities">Find a role to track</ButtonLink>
            </div>
          </div>
        </Panel>
      ) : visibleRows.length === 0 ? (
        <Panel>
          <div className="flex flex-col gap-4 p-5 md:p-8">
            <div>
              <Badge>no matches</Badge>
              <h2 className="mt-4 text-[22px] font-semibold tracking-[-0.03em] text-ink">
                Nothing matches that filter.
              </h2>
              <p className="mt-2 max-w-[54ch] text-[13px] leading-relaxed text-ink-2">
                The rows are still here. Clear the search or switch back to All to see them
                again.
              </p>
            </div>
            <div>
              <Button
                onClick={() => {
                  setQuery("");
                  setFocus("all");
                }}
              >
                Clear filters
              </Button>
            </div>
          </div>
        </Panel>
      ) : (
        <Stagger className="grid gap-3 md:grid-cols-3 xl:grid-cols-6" step={0.04}>
          {APPLICATION_COLUMNS.map((column) => {
            const items = visibleRows.filter((item) => applicationColumn(item.status) === column.id);
            return (
              <StaggerItem key={column.id} className="min-w-0">
                <div className="flex h-full flex-col border border-line bg-surface/60">
                  <div className="flex items-baseline justify-between border-b border-line px-3 py-2.5">
                    <span className="gutter">{column.label}</span>
                    <span className="mono-num text-[11px] text-ink-3">{items.length}</span>
                  </div>
                  <div className="flex flex-col gap-2 p-2">
                    {items.length === 0 ? (
                      <p className="px-1 py-4 text-[11px] text-ink-3">—</p>
                    ) : (
                      items.map((item) => (
                        <Card
                          key={item.id}
                          item={item}
                          busy={busyId === item.id}
                          variants={variants.data ?? []}
                          onStatus={(status) => void updateStatus(item, status)}
                          onDelete={() => void remove(item)}
                          onEdit={(patch) => edit(item, patch)}
                        />
                      ))
                    )}
                  </div>
                </div>
              </StaggerItem>
            );
          })}
        </Stagger>
      )}

      <Gutter>
        Statuses are the API&apos;s seven values, grouped into six columns. Rejected and
        withdrawn share Closed. Choosing a status writes it immediately; skipping a step is
        recorded as forced rather than hidden. The clock on a card reads the same event log
        and can add a touchpoint, not another copy of the pipeline.
      </Gutter>

      <PageAssistant
        page="applications"
        label="Applications"
        context={assistantContext}
        suggestions={[
          "What needs action first?",
          "Which applications have gone quiet?",
          "Draft a short follow-up note.",
        ]}
      />
    </div>
  );
}
