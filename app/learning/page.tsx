"use client";

import { useState } from "react";
import { Plus } from "@phosphor-icons/react";
import { DeleteButton } from "@/components/ui/delete-button";
import { api, describeError, type Skill } from "@/lib/api";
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

const GROUPS: { id: string; label: string; match: string[] }[] = [
  { id: "learning", label: "Learning now", match: ["learning", "in-progress"] },
  { id: "planned", label: "Planned", match: ["to-learn", "planned", "todo"] },
  { id: "done", label: "Done", match: ["completed", "done"] },
];

function groupOf(skill: Skill): string {
  const key = skill.status.toLowerCase().replace(/[_\s]+/g, "-");
  return GROUPS.find((group) => group.match.includes(key))?.id ?? "planned";
}

function Level({ level }: { level: number }) {
  const filled = Math.max(0, Math.min(5, Math.round(level)));
  return (
    <span className="flex items-center gap-1" aria-label={`Level ${filled} of 5`}>
      {Array.from({ length: 5 }).map((_, index) => (
        <span
          key={index}
          className={cn(
            "h-1.5 w-3",
            index < filled ? "bg-accent" : "bg-line",
          )}
        />
      ))}
    </span>
  );
}

function SkillForm({ onCreated, onCancel }: { onCreated: () => void; onCancel: () => void }) {
  const [name, setName] = useState("");
  const [category, setCategory] = useState("");
  const [status, setStatus] = useState("to-learn");
  const [level, setLevel] = useState("0");
  const [targetDate, setTargetDate] = useState("");
  const [notes, setNotes] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function submit(event: React.FormEvent) {
    event.preventDefault();
    if (busy) return;
    if (!name.trim()) {
      setError("A skill needs a name.");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await api.createSkill({
        name: name.trim(),
        category: category.trim(),
        status,
        level: Number(level),
        targetDate: targetDate || null,
        notes: notes.trim() || null,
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
      <PanelHead label="Add a skill" action={<Button variant="quiet" onClick={onCancel}>Close</Button>} />
      <form onSubmit={submit} className="flex flex-col gap-4 p-4 md:p-5">
        <div className="grid gap-3 sm:grid-cols-3">
          <Field label="Name">
            <Input value={name} onChange={(event) => setName(event.target.value)} placeholder="Rust" required />
          </Field>
          <Field label="Category" hint="Blank lets the taxonomy decide.">
            <Input value={category} onChange={(event) => setCategory(event.target.value)} placeholder="languages" />
          </Field>
          <Field label="Status">
            <Select value={status} onChange={(event) => setStatus(event.target.value)}>
              <option value="to-learn">To learn</option>
              <option value="learning">Learning</option>
              <option value="done">Done</option>
            </Select>
          </Field>
        </div>
        <div className="grid gap-3 sm:grid-cols-3">
          <Field label="Level">
            <Select value={level} onChange={(event) => setLevel(event.target.value)}>
              {[0, 1, 2, 3, 4, 5].map((value) => (
                <option key={value} value={value}>{value}</option>
              ))}
            </Select>
          </Field>
          <Field label="Target date">
            <Input type="date" value={targetDate} onChange={(event) => setTargetDate(event.target.value)} />
          </Field>
        </div>
        <Field label="Notes">
          <Textarea value={notes} onChange={(event) => setNotes(event.target.value)} placeholder="What done looks like." />
        </Field>
        {error ? <FormError>{error}</FormError> : null}
        <div className="flex flex-wrap items-center gap-2">
          <Button type="submit" variant="primary" disabled={busy}>
            {busy ? "Adding…" : "Add skill"}
          </Button>
          <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
            one skill row; no course is invented
          </span>
        </div>
      </form>
    </Panel>
  );
}

export default function LearningPage() {
  const skills = useResource(() => api.skills());
  const gap = useResource(() => api.skillGap());

  const rows = skills.data ?? [];
  const learning = rows.filter((skill) => groupOf(skill) === "learning").length;
  const gaps = gap.data ?? [];
  const maxDemand = Math.max(1, ...gaps.map((item) => item.demand));
  const [adding, setAdding] = useState(false);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);

  async function update(skill: Skill, patch: { status?: string; level?: number }) {
    setBusyId(skill.id);
    setActionError(null);
    setNote(null);
    try {
      await api.patchSkill(skill.id, patch);
      skills.reload();
      setNote(`${skill.name} updated.`);
    } catch (cause) {
      setActionError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusyId(null);
    }
  }

  async function remove(skill: Skill) {
    if (!window.confirm(`Delete “${skill.name}” from tracked skills?`)) return;
    setBusyId(skill.id);
    setActionError(null);
    setNote(null);
    try {
      await api.deleteSkill(skill.id);
      skills.reload();
      gap.reload();
      setNote("Skill deleted.");
    } catch (cause) {
      setActionError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusyId(null);
    }
  }

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Grow · learning"
        title={
          <>
            What you know,
            <br />
            and what is missing.
          </>
        }
        lede="Skills you track, grouped by where they actually are. The gap list is computed from the skills the feed asks for, minus the ones you already own."
        aside={
          <div className="flex items-end gap-8 border-l border-line pl-6">
            <div>
              <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
                {skills.loading ? "—" : rows.length}
              </div>
              <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
                tracked
              </p>
            </div>
            <div className="hidden sm:block">
              <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
                {skills.loading ? "—" : learning}
              </div>
              <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
                learning
              </p>
            </div>
          </div>
        }
      />

      {note ? (
        <p role="status" className="border border-line px-3 py-2 text-[11.5px] text-ink-2">{note}</p>
      ) : null}
      {actionError ? (
        <p role="alert" className="border border-line-strong px-3 py-2 text-[11.5px] text-ink-2">{actionError}</p>
      ) : null}

      {adding ? (
        <SkillForm
          onCancel={() => setAdding(false)}
          onCreated={() => {
            setAdding(false);
            setNote("Skill added to Planned.");
            skills.reload();
            gap.reload();
          }}
        />
      ) : null}

      <div className="grid gap-4 lg:grid-cols-12">
        <div className="min-w-0 lg:col-span-7">
          <Panel>
            <PanelHead
              label="Your skills"
              action={
                <div className="flex items-center gap-2">
                  <span className="mono-num text-[10px] text-ink-3">
                    {rows.length} total
                  </span>
                  <Button variant="quiet" onClick={() => setAdding((open) => !open)}>
                    <Plus size={11} weight="bold" aria-hidden />
                    {adding ? "Close" : "Add skill"}
                  </Button>
                </div>
              }
            />
            {skills.error ? (
              <ErrorNote
                title="Skills did not load"
                detail={describeError(skills.error)}
                action={<Button onClick={skills.reload}>Try again</Button>}
              />
            ) : skills.loading ? (
              <div className="flex flex-col gap-px bg-line">
                {[0, 1, 2, 3].map((index) => (
                  <Skeleton key={index} className="h-14" />
                ))}
              </div>
            ) : rows.length === 0 ? (
              <EmptyState
                title="No skills tracked."
                body="Add a skill and it lands in Planned. Moving it to Learning is what makes it show up in the copilot's context."
                action={<Button onClick={() => setAdding(true)}>Add a skill</Button>}
              />
            ) : (
              GROUPS.map((group) => {
                const items = rows.filter((skill) => groupOf(skill) === group.id);
                if (items.length === 0) return null;
                return (
                  <div key={group.id}>
                    <div className="flex items-baseline justify-between border-y border-line bg-canvas/40 px-4 py-2 first:border-t-0">
                      <span className="gutter">{group.label}</span>
                      <span className="mono-num text-[10px] text-ink-3">{items.length}</span>
                    </div>
                    <Stagger className="divide-y divide-line" step={0.03}>
                      {items.map((skill) => (
                        <StaggerItem key={skill.id} y={6}>
                          <div className="flex flex-wrap items-center gap-3 px-4 py-3 transition-colors hover:bg-raise/50">
                            <div className="min-w-0 flex-1">
                              <p className="truncate text-[13.5px] text-ink">{skill.name}</p>
                              <p className="mt-0.5 font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
                                {titleCase(skill.category)} · {skill.source}
                              </p>
                            </div>
                            <Level level={skill.level} />
                            <select
                              value={skill.status}
                              disabled={busyId === skill.id}
                              onChange={(event) => void update(skill, { status: event.target.value })}
                              aria-label={`Status for ${skill.name}`}
                              className="h-7 border border-line bg-canvas px-1.5 font-mono text-[9.5px] uppercase tracking-[0.06em] text-ink-2 focus:border-accent focus:outline-none disabled:opacity-40"
                            >
                              <option value="to-learn">To learn</option>
                              <option value="learning">Learning</option>
                              <option value="done">Done</option>
                            </select>
                            <select
                              value={skill.level}
                              disabled={busyId === skill.id}
                              onChange={(event) => void update(skill, { level: Number(event.target.value) })}
                              aria-label={`Level for ${skill.name}`}
                              className="h-7 w-11 border border-line bg-canvas px-1 font-mono text-[9.5px] text-ink-2 focus:border-accent focus:outline-none disabled:opacity-40"
                            >
                              {[0, 1, 2, 3, 4, 5].map((value) => (
                                <option key={value} value={value}>{value}</option>
                              ))}
                            </select>
                            <DeleteButton
                              label={`Delete ${skill.name}`}
                              onClick={() => void remove(skill)}
                              disabled={busyId === skill.id}
                            />
                          </div>
                        </StaggerItem>
                      ))}
                    </Stagger>
                  </div>
                );
              })
            )}
          </Panel>
        </div>

        <div className="min-w-0 lg:col-span-5">
          <Reveal delay={0.06}>
            <Panel className="h-full">
              <PanelHead
                label="Gap, by demand"
                action={<Badge tone="quiet">from the feed</Badge>}
              />
              {gap.error ? (
                <ErrorNote
                  title="The gap list did not load"
                  detail={describeError(gap.error)}
                  action={<Button onClick={gap.reload}>Try again</Button>}
                />
              ) : gap.loading ? (
                <div className="flex flex-col gap-3 p-4">
                  {[0, 1, 2, 3, 4].map((index) => (
                    <Skeleton key={index} className="h-8" />
                  ))}
                </div>
              ) : gaps.length === 0 ? (
                <EmptyState
                  title="No gap to report."
                  body="Either every skill in the feed is already tracked, or the feed has not reported any skills."
                />
              ) : (
                <ol className="divide-y divide-line">
                  {gaps.slice(0, 8).map((item, index) => (
                    <li key={item.name} className="px-4 py-3">
                      <div className="flex items-baseline justify-between gap-3">
                        <span className="flex min-w-0 items-baseline gap-2">
                          <span className="mono-num text-[10px] text-ink-3">
                            {String(index + 1).padStart(2, "0")}
                          </span>
                          <span className="truncate text-[12.5px] text-ink-2">{item.name}</span>
                        </span>
                        <span className="mono-num shrink-0 text-[11px] text-ink-3">
                          {item.demand}
                        </span>
                      </div>
                      <div className="mt-2 h-px w-full bg-line">
                        <div
                          className={cn(
                            "h-px transition-[width] duration-700",
                            item.owned ? "bg-ink-3" : "bg-accent",
                          )}
                          style={{ width: `${Math.max(2, Math.round((item.demand / maxDemand) * 100))}%` }}
                        />
                      </div>
                    </li>
                  ))}
                </ol>
              )}
              <div className="border-t border-line px-4 py-3">
                <p className="font-mono text-[10px] uppercase tracking-[0.12em] text-ink-3">
                  Demand counts postings, not prestige
                </p>
              </div>
            </Panel>
          </Reveal>
        </div>
      </div>

      <Gutter>
        Levels run 0–5 and are the stored value; the bars are a reading of it, not a
        second score.
      </Gutter>
    </div>
  );
}
