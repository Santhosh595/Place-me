"use client";

import { useState } from "react";
import { Check, Circle, Copy, Plus } from "@phosphor-icons/react";
import { DeleteButton } from "@/components/ui/delete-button";
import { api, describeError, type Milestone } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { Reveal, Stagger, StaggerItem } from "@/components/motion/primitives";
import {
  Badge,
  Button,
  EmptyState,
  ErrorNote,
  Gutter,
  Panel,
  PanelHead,
  Skeleton,
} from "@/components/ui/kit";
import { Field, FormError, Input, Select, Textarea } from "@/components/ui/form";
import { cn, titleCase } from "@/lib/utils";

const TAGS = [
  { value: "foundation", label: "Foundation" },
  { value: "practice", label: "Practice" },
  { value: "portfolio", label: "Portfolio" },
  { value: "job-search", label: "Job search" },
];

function MilestoneForm({
  onCreated,
  onCancel,
}: {
  onCreated: () => void;
  onCancel: () => void;
}) {
  const [title, setTitle] = useState("");
  const [description, setDescription] = useState("");
  const [tag, setTag] = useState("foundation");
  const [weekStart, setWeekStart] = useState("");
  const [weekEnd, setWeekEnd] = useState("");
  const [definition, setDefinition] = useState("");
  const [evidence, setEvidence] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function submit(event: React.FormEvent) {
    event.preventDefault();
    if (busy) return;
    if (!title.trim() || !description.trim() || !definition.trim()) {
      setError("Title, description and definition of done are all required.");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await api.createMilestone({
        title: title.trim(),
        description: description.trim(),
        tag,
        weekStart: weekStart ? Number(weekStart) : null,
        weekEnd: weekEnd ? Number(weekEnd) : null,
        definitionOfDone: definition.trim(),
        evidenceUrl: evidence.trim() || null,
      });
      onCreated();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Panel>
      <PanelHead label="New milestone" action={<Button variant="quiet" onClick={onCancel}>Close</Button>} />
      <form onSubmit={submit} className="flex flex-col gap-4 p-4 md:p-5">
        <Field label="Title">
          <Input value={title} onChange={(event) => setTitle(event.target.value)} placeholder="Ship a portfolio case study" required />
        </Field>
        <Field label="Description">
          <Textarea value={description} onChange={(event) => setDescription(event.target.value)} placeholder="One line on what this step is." />
        </Field>
        <div className="grid gap-3 sm:grid-cols-3">
          <Field label="Tag">
            <Select value={tag} onChange={(event) => setTag(event.target.value)}>
              {TAGS.map((item) => (
                <option key={item.value} value={item.value}>{item.label}</option>
              ))}
            </Select>
          </Field>
          <Field label="Start week">
            <Input type="number" min={1} value={weekStart} onChange={(event) => setWeekStart(event.target.value)} placeholder="1" />
          </Field>
          <Field label="End week">
            <Input type="number" min={1} value={weekEnd} onChange={(event) => setWeekEnd(event.target.value)} placeholder="2" />
          </Field>
        </div>
        <Field label="Definition of done" hint="A milestone you cannot check you finished is a wish.">
          <Textarea value={definition} onChange={(event) => setDefinition(event.target.value)} placeholder="Published, linked from the resume, and reviewed once by a peer." />
        </Field>
        <Field label="Evidence URL">
          <Input value={evidence} onChange={(event) => setEvidence(event.target.value)} placeholder="https://…" inputMode="url" />
        </Field>
        {error ? <FormError>{error}</FormError> : null}
        <div className="flex flex-wrap items-center gap-2">
          <Button type="submit" variant="primary" disabled={busy}>
            {busy ? "Creating…" : "Create milestone"}
          </Button>
          <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
            appends one row; nothing is seeded
          </span>
        </div>
      </form>
    </Panel>
  );
}

export default function RoadmapPage() {
  const roadmap = useResource(() => api.roadmap());
  const templates = useResource(() => api.roadmapTemplates());
  const milestones = roadmap.data?.milestones ?? [];
  const completed = roadmap.data?.completed ?? 0;
  const total = roadmap.data?.total ?? 0;
  const ratio = total > 0 ? completed / total : 0;
  const current = roadmap.data?.current ?? null;
  const next = roadmap.data?.next ?? null;
  const counts = roadmap.data?.counts;
  const [adding, setAdding] = useState(false);
  const [showTemplates, setShowTemplates] = useState(false);
  const [copying, setCopying] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);

  async function copyTemplate(id: string, name: string) {
    setCopying(id);
    setActionError(null);
    setNote(null);
    try {
      await api.copyRoadmapTemplate(id);
      setNote(`${name} copied. Milestones were appended, not replaced.`);
      roadmap.reload();
    } catch (cause) {
      setActionError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setCopying(null);
    }
  }

  async function changeStatus(milestone: Milestone, status: string) {
    if (status === milestone.status) return;
    setBusyId(milestone.id);
    setActionError(null);
    setNote(null);
    try {
      await api.patchMilestone(milestone.id, { status });
      roadmap.reload();
      setNote(`${milestone.title} marked ${status.replace("-", " ")}.`);
    } catch (cause) {
      setActionError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusyId(null);
    }
  }

  async function remove(milestone: Milestone) {
    if (!window.confirm(`Delete “${milestone.title}”? The remaining positions are renumbered.`)) return;
    setBusyId(milestone.id);
    setActionError(null);
    setNote(null);
    try {
      await api.deleteMilestone(milestone.id);
      roadmap.reload();
      setNote("Milestone deleted.");
    } catch (cause) {
      setActionError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusyId(null);
    }
  }

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Grow · roadmap"
        title={
          <>
            The order
            <br />
            things happen.
          </>
        }
        lede="Milestones in the sequence you chose. A milestone moves when its definition of done is met, not when a checkbox feels optimistic."
        aside={
          <div className="border-l border-line pl-6">
            <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
              {roadmap.loading ? "—" : `${completed}/${total}`}
            </div>
            <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
              complete
            </p>
          </div>
        }
      />

      <div className="flex flex-wrap items-center justify-between gap-3">
        <p className="font-mono text-[10px] uppercase tracking-[0.12em] text-ink-3">
          {total === 0 ? "no milestones yet" : `${completed} of ${total} complete`}
        </p>
        <div className="flex flex-wrap gap-2">
          <Button onClick={() => setShowTemplates((open) => !open)}>
            <Copy size={12} weight="bold" aria-hidden />
            {showTemplates ? "Hide templates" : "Templates"}
          </Button>
          <Button variant="primary" onClick={() => setAdding((open) => !open)}>
            <Plus size={12} weight="bold" aria-hidden />
            {adding ? "Close form" : "Add milestone"}
          </Button>
        </div>
      </div>

      {note ? (
        <p role="status" className="border border-line px-3 py-2 text-[11.5px] text-ink-2">{note}</p>
      ) : null}
      {actionError ? (
        <p role="alert" className="border border-line-strong px-3 py-2 text-[11.5px] text-ink-2">{actionError}</p>
      ) : null}

      {adding ? (
        <MilestoneForm
          onCancel={() => setAdding(false)}
          onCreated={() => {
            setAdding(false);
            setNote("Milestone created.");
            roadmap.reload();
          }}
        />
      ) : null}

      {showTemplates ? (
        <Panel>
          <PanelHead label="Starter templates" action={<Badge tone="quiet">data, not rows</Badge>} />
          {templates.error ? (
            <ErrorNote
              title="Templates did not load"
              detail={describeError(templates.error)}
              action={<Button onClick={templates.reload}>Try again</Button>}
            />
          ) : templates.loading ? (
            <div className="p-4"><Skeleton className="h-20 w-full" /></div>
          ) : (templates.data ?? []).length === 0 ? (
            <EmptyState title="No templates." body="This build returned no starter paths." />
          ) : (
            <ul className="divide-y divide-line">
              {(templates.data ?? []).map((template) => (
                <li key={template.id} className="flex flex-col gap-3 p-4 sm:flex-row sm:items-start">
                  <div className="min-w-0 flex-1">
                    <p className="text-[13px] text-ink">{template.name}</p>
                    <p className="mt-1 text-[11.5px] leading-relaxed text-ink-2">{template.summary}</p>
                    <p className="mt-1 font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">
                      {template.milestones.length} milestones
                    </p>
                  </div>
                  <Button
                    onClick={() => void copyTemplate(template.id, template.name)}
                    disabled={copying === template.id}
                  >
                    <Copy size={11} weight="bold" aria-hidden />
                    {copying === template.id ? "Copying…" : "Append"}
                  </Button>
                </li>
              ))}
            </ul>
          )}
        </Panel>
      ) : null}

      <Reveal>
        <div className="border border-line bg-surface/60 p-4">
          <div className="flex items-baseline justify-between gap-4">
            <span className="gutter">Progress</span>
            <span className="mono-num text-[11px] text-ink-2">
              {total > 0 ? `${Math.round(ratio * 100)}%` : "no milestones"}
            </span>
          </div>
          <div className="mt-3 h-1 w-full bg-line">
            <div
              className="h-full bg-accent transition-[width] duration-700 ease-out"
              style={{ width: `${Math.round(ratio * 100)}%` }}
            />
          </div>
          {roadmap.data && !roadmap.data.empty ? (
            <div className="mt-4 grid gap-px border border-line bg-line sm:grid-cols-3">
              <div className="bg-canvas p-3">
                <p className="gutter">Now</p>
                <p className="mt-1.5 truncate text-[12.5px] text-ink">
                  {current ? current.title : "Everything is done"}
                </p>
                <p className="mt-1 font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">
                  {current
                    ? `${current.weekLabel} · ${titleCase(current.status)}`
                    : "no open milestone"}
                </p>
              </div>
              <div className="bg-canvas p-3">
                <p className="gutter">Next</p>
                <p className="mt-1.5 truncate text-[12.5px] text-ink">
                  {next ? next.title : "Nothing queued"}
                </p>
                <p className="mt-1 font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">
                  {next ? `${next.weekLabel} · ${titleCase(next.status)}` : "end of the current list"}
                </p>
              </div>
              <div className="bg-canvas p-3">
                <p className="gutter">Status mix</p>
                <p className="mt-1.5 text-[12.5px] text-ink">
                  {counts ? `${counts.done} done · ${counts.inProgress} active · ${counts.todo} todo` : "—"}
                </p>
                <p className="mt-1 font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">
                  derived from the same rows below
                </p>
              </div>
            </div>
          ) : null}
        </div>
      </Reveal>

      {roadmap.error ? (
        <Panel>
          <ErrorNote
            title="The roadmap did not load"
            detail={describeError(roadmap.error)}
            action={<Button onClick={roadmap.reload}>Try again</Button>}
          />
        </Panel>
      ) : roadmap.loading ? (
        <div className="flex flex-col gap-3">
          <Skeleton className="h-24" />
          <Skeleton className="h-24" />
          <Skeleton className="h-24" />
        </div>
      ) : milestones.length === 0 ? (
        <Panel>
          <EmptyState
            title="No milestones yet."
            body="The roadmap is empty, so there is no order to show. Milestones are created against a skill or a goal; nothing is generated here on your behalf."
            action={<Badge>waiting for first milestone</Badge>}
          />
          <div className="border-t border-line p-5" aria-hidden>
            <div className="flex flex-col gap-4">
              {[0, 1, 2].map((index) => (
                <div key={index} className="flex items-center gap-4 opacity-40">
                  <span className="h-2 w-2 border border-line-strong" />
                  <span className="h-px flex-1 bg-line" />
                  <span className="h-3 w-16 bg-line" />
                </div>
              ))}
            </div>
          </div>
        </Panel>
      ) : (
        <Stagger className="relative flex flex-col" step={0.06}>
          <div className="absolute bottom-4 left-[13px] top-4 w-px bg-line" aria-hidden />
          {milestones.map((milestone, index) => {
            const done = Boolean(milestone.completedAt);
            return (
              <StaggerItem key={milestone.id}>
                <div className="relative grid grid-cols-[28px_minmax(0,1fr)] gap-4 pb-3">
                  <div className="relative z-10 flex justify-center pt-4">
                    <span
                      className={cn(
                        "grid h-7 w-7 place-items-center border bg-canvas",
                        done ? "border-accent text-ink" : "border-line-strong text-ink-3",
                      )}
                    >
                      {done ? (
                        <Check size={12} weight="bold" aria-hidden />
                      ) : (
                        <Circle size={10} weight="fill" aria-hidden />
                      )}
                    </span>
                  </div>

                  <Panel className="transition-colors hover:border-line-strong">
                    <div className="flex flex-wrap items-baseline justify-between gap-3 border-b border-line px-4 py-2.5">
                      <div className="flex items-center gap-3">
                        <span className="mono-num text-[10px] text-ink-3">
                          {String(milestone.position || index + 1).padStart(2, "0")}
                        </span>
                        <span className="text-[12px] text-ink">{milestone.weekLabel}</span>
                      </div>
                      <div className="flex flex-wrap items-center gap-2">
                        <Badge tone="quiet">{titleCase(milestone.tag)}</Badge>
                        <Badge tone={done ? "solid" : "line"}>
                          {done ? "done" : titleCase(milestone.status)}
                        </Badge>
                        <label>
                          <span className="sr-only">Status for {milestone.title}</span>
                          <select
                            value={milestone.status}
                            disabled={busyId === milestone.id}
                            onChange={(event) => void changeStatus(milestone, event.target.value)}
                            className="h-7 border border-line bg-canvas px-1.5 font-mono text-[9.5px] uppercase tracking-[0.06em] text-ink-2 focus:border-accent focus:outline-none disabled:opacity-40"
                          >
                            <option value="todo">Todo</option>
                            <option value="in-progress">In progress</option>
                            <option value="done">Done</option>
                          </select>
                        </label>
                        <DeleteButton
                          label={`Delete ${milestone.title}`}
                          onClick={() => void remove(milestone)}
                          disabled={busyId === milestone.id}
                        />
                      </div>
                    </div>
                    <div className="p-4">
                      <h2 className="text-[16px] font-medium tracking-[-0.02em] text-ink">
                        {milestone.title}
                      </h2>
                      {milestone.description ? (
                        <p className="mt-1.5 text-[13px] leading-relaxed text-ink-2">
                          {milestone.description}
                        </p>
                      ) : null}
                      {milestone.definitionOfDone ? (
                        <p className="mt-3 border-t border-line pt-3 font-mono text-[10.5px] leading-relaxed tracking-[0.04em] text-ink-3">
                          DONE WHEN · {milestone.definitionOfDone}
                        </p>
                      ) : null}
                    </div>
                  </Panel>
                </div>
              </StaggerItem>
            );
          })}
        </Stagger>
      )}

      <Gutter>
        The week label is rendered by the server, so this page cannot disagree with
        the stored schedule.
      </Gutter>
    </div>
  );
}
