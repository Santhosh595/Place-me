"use client";

import { useState } from "react";
import Link from "next/link";
import {
  ArrowSquareOut,
  CalendarBlank,
  Code,
  GithubLogo,
  MapPin,
  PencilSimple,
  Plus,
  Trophy,
  Users,
} from "@phosphor-icons/react";
import {
  api,
  describeError,
  type Hackathon,
  type HackathonInput,
  type HackathonMode,
  type HackathonStatus,
} from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { Reveal, Stagger, StaggerItem } from "@/components/motion/primitives";
import { DeleteButton } from "@/components/ui/delete-button";
import { Field, FormError, FormNotice, Input, Select, Textarea } from "@/components/ui/form";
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
import { cn } from "@/lib/utils";

const STATUS_OPTIONS: { value: HackathonStatus; label: string }[] = [
  { value: "planned", label: "Planned" },
  { value: "participating", label: "Participating" },
  { value: "completed", label: "Completed" },
];

const MODE_OPTIONS: { value: HackathonMode; label: string }[] = [
  { value: "virtual", label: "Virtual / remote" },
  { value: "in-person", label: "In person" },
  { value: "hybrid", label: "Hybrid" },
];

type Filter = "all" | HackathonStatus;

function blank(): HackathonInput {
  return {
    name: "",
    status: "completed",
    mode: "virtual",
    location: "",
    startDate: "",
    endDate: "",
    role: "",
    projectName: "",
    repoUrl: "",
    demoUrl: "",
    techStack: "",
    team: "",
    outcome: "",
    summary: "",
    highlights: "",
  };
}

function fromRecord(record: Hackathon): HackathonInput {
  return {
    name: record.name,
    status: record.status,
    mode: record.mode,
    location: record.location ?? "",
    startDate: record.startDate ?? "",
    endDate: record.endDate ?? "",
    role: record.role ?? "",
    projectName: record.projectName ?? "",
    repoUrl: record.repoUrl ?? "",
    demoUrl: record.demoUrl ?? "",
    techStack: record.techStack ?? "",
    team: record.team ?? "",
    outcome: record.outcome ?? "",
    summary: record.summary ?? "",
    highlights: record.highlights ?? "",
  };
}

function trim(value: string | null | undefined): string | null {
  const next = (value ?? "").trim();
  return next.length > 0 ? next : null;
}

function payload(value: HackathonInput): HackathonInput {
  return {
    name: value.name.trim(),
    status: value.status,
    mode: value.mode,
    location: trim(value.location),
    startDate: trim(value.startDate),
    endDate: trim(value.endDate),
    role: trim(value.role),
    projectName: trim(value.projectName),
    repoUrl: trim(value.repoUrl),
    demoUrl: trim(value.demoUrl),
    techStack: trim(value.techStack),
    team: trim(value.team),
    outcome: trim(value.outcome),
    summary: trim(value.summary),
    highlights: trim(value.highlights),
  };
}

function statusTone(status: HackathonStatus): "solid" | "line" | "quiet" {
  if (status === "participating") return "solid";
  if (status === "completed") return "line";
  return "quiet";
}

function RecordForm({
  initial,
  editing,
  onSaved,
  onCancel,
}: {
  initial: HackathonInput;
  editing: Hackathon | null;
  onSaved: (message: string) => void;
  onCancel: () => void;
}) {
  const [value, setValue] = useState<HackathonInput>(initial);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  function set<K extends keyof HackathonInput>(key: K, next: HackathonInput[K]) {
    setValue((current) => ({ ...current, [key]: next }));
  }

  async function submit(event: React.FormEvent) {
    event.preventDefault();
    if (busy) return;
    if (!value.name.trim()) {
      setError("A hackathon needs a name.");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      if (editing) {
        await api.updateHackathon(editing.id, payload(value));
        onSaved("Hackathon updated.");
      } else {
        await api.createHackathon(payload(value));
        onSaved("Hackathon saved.");
      }
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Panel>
      <PanelHead
        label={editing ? `Editing · ${editing.name}` : "New hackathon"}
        action={
          <Button variant="quiet" onClick={onCancel}>
            Close
          </Button>
        }
      />
      <form onSubmit={submit} className="flex flex-col gap-5 p-4 md:p-5">
        <div className="grid gap-4 sm:grid-cols-2">
          <Field label="Hackathon name" className="sm:col-span-2">
            <Input
              value={value.name}
              onChange={(event) => set("name", event.target.value)}
              placeholder="Campus Hacks 2026"
              autoFocus
              required
            />
          </Field>
          <Field label="Status">
            <Select
              value={value.status}
              onChange={(event) => set("status", event.target.value as HackathonStatus)}
            >
              {STATUS_OPTIONS.map((option) => (
                <option key={option.value} value={option.value}>
                  {option.label}
                </option>
              ))}
            </Select>
          </Field>
          <Field label="Format">
            <Select
              value={value.mode}
              onChange={(event) => set("mode", event.target.value as HackathonMode)}
            >
              {MODE_OPTIONS.map((option) => (
                <option key={option.value} value={option.value}>
                  {option.label}
                </option>
              ))}
            </Select>
          </Field>
          <Field label="Place" hint="City, venue or “Remote”. Optional.">
            <Input
              value={value.location ?? ""}
              onChange={(event) => set("location", event.target.value)}
              placeholder="Bengaluru, India"
            />
          </Field>
          <div className="grid grid-cols-2 gap-3">
            <Field label="From">
              <Input
                type="date"
                value={value.startDate ?? ""}
                onChange={(event) => set("startDate", event.target.value)}
              />
            </Field>
            <Field label="To">
              <Input
                type="date"
                value={value.endDate ?? ""}
                onChange={(event) => set("endDate", event.target.value)}
              />
            </Field>
          </div>
        </div>

        <div className="border-t border-line pt-4">
          <p className="gutter mb-3">Project</p>
          <div className="grid gap-4 sm:grid-cols-2">
            <Field label="Project name">
              <Input
                value={value.projectName ?? ""}
                onChange={(event) => set("projectName", event.target.value)}
                placeholder="Signal"
              />
            </Field>
            <Field label="Your role">
              <Input
                value={value.role ?? ""}
                onChange={(event) => set("role", event.target.value)}
                placeholder="Backend and API"
              />
            </Field>
            <Field label="Repository" hint="GitHub, GitLab or any http(s) repo link.">
              <Input
                value={value.repoUrl ?? ""}
                onChange={(event) => set("repoUrl", event.target.value)}
                placeholder="https://github.com/you/project"
                inputMode="url"
              />
            </Field>
            <Field label="Live demo">
              <Input
                value={value.demoUrl ?? ""}
                onChange={(event) => set("demoUrl", event.target.value)}
                placeholder="https://project.example.com"
                inputMode="url"
              />
            </Field>
            <Field label="Tech stack">
              <Input
                value={value.techStack ?? ""}
                onChange={(event) => set("techStack", event.target.value)}
                placeholder="Rust, Next.js, SQLite"
              />
            </Field>
            <Field label="Team" hint="Names and what each person did. Optional.">
              <Input
                value={value.team ?? ""}
                onChange={(event) => set("team", event.target.value)}
                placeholder="Ari — API · Sam — design"
              />
            </Field>
          </div>
        </div>

        <div className="border-t border-line pt-4">
          <p className="gutter mb-3">Result and story</p>
          <div className="flex flex-col gap-4">
            <Field label="Outcome" hint="Winner, finalist, judge's pick, or what you actually got.">
              <Input
                value={value.outcome ?? ""}
                onChange={(event) => set("outcome", event.target.value)}
                placeholder="Finalist · top 8 of 120"
              />
            </Field>
            <Field label="What happened" hint="2–4 resume-ready lines: the problem, what you built, what happened.">
              <Textarea
                value={value.summary ?? ""}
                onChange={(event) => set("summary", event.target.value)}
                placeholder="Built a trust layer for student opportunities in 36 hours…"
              />
            </Field>
            <Field
              label="Resume highlights"
              hint="One achievement per line. This is what “Add to resume” copies; leave it blank to use the story above."
            >
              <Textarea
                value={value.highlights ?? ""}
                onChange={(event) => set("highlights", event.target.value)}
                placeholder={"Shipped a working API in 36 hours.\nCut scam listings by 38% on a labelled sample."}
                className="min-h-28"
              />
            </Field>
          </div>
        </div>

        {error ? <FormError>{error}</FormError> : null}
        <div className="flex flex-wrap items-center gap-3">
          <Button type="submit" variant="primary" disabled={busy}>
            <Trophy size={12} weight="bold" aria-hidden />
            {busy ? "Saving…" : editing ? "Save changes" : "Save hackathon"}
          </Button>
          <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
            stored locally · nothing is added to the resume until you ask
          </span>
        </div>
      </form>
    </Panel>
  );
}

function RecordCard({
  record,
  busy,
  onEdit,
  onResume,
  onDelete,
}: {
  record: Hackathon;
  busy: boolean;
  onEdit: () => void;
  onResume: () => void;
  onDelete: () => void;
}) {
  const facts = [
    record.location ? { icon: MapPin, text: record.location } : null,
    record.techStack ? { icon: Code, text: record.techStack } : null,
    record.team ? { icon: Users, text: record.team } : null,
  ].filter(Boolean) as { icon: typeof MapPin; text: string }[];

  return (
    <Panel className="overflow-hidden">
      <div className="flex flex-wrap items-center gap-2 border-b border-line px-4 py-3">
        <Badge tone={statusTone(record.status)}>{record.statusLabel}</Badge>
        <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
          {record.dateLabel || "no dates"}
        </span>
        <span className="text-[9.5px] text-ink-3">·</span>
        <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
          {record.modeLabel}
        </span>
        {record.outcome ? (
          <span className="ml-auto inline-flex items-center gap-1.5 text-[11px] text-ink-2">
            <Trophy size={11} weight="bold" aria-hidden />
            {record.outcome}
          </span>
        ) : null}
      </div>

      <div className="p-4 md:p-5">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div className="min-w-0">
            <h2 className="text-[18px] font-medium tracking-[-0.02em] text-ink">
              {record.projectName || record.name}
            </h2>
            <p className="mt-1 text-[11.5px] text-ink-2">
              {record.projectName ? record.name : "Hackathon"}
              {record.role ? ` · ${record.role}` : ""}
            </p>
          </div>
          {record.resumeAdded ? <Badge tone="quiet">on resume</Badge> : null}
        </div>

        {record.summary ? (
          <p className="mt-4 max-w-[72ch] text-[12.5px] leading-relaxed text-ink-2">
            {record.summary}
          </p>
        ) : null}

        {record.highlights ? (
          <div className="mt-4 border-l border-accent pl-3">
            <p className="gutter mb-1.5">Resume copy</p>
            <p className="whitespace-pre-line text-[11.5px] leading-relaxed text-ink">
              {record.highlights}
            </p>
          </div>
        ) : null}

        {facts.length > 0 ? (
          <ul className="mt-4 flex flex-wrap gap-x-4 gap-y-1.5">
            {facts.map((fact) => {
              const Icon = fact.icon;
              return (
                <li key={fact.text} className="flex min-w-0 items-center gap-1.5 text-[10.5px] text-ink-3">
                  <Icon size={11} aria-hidden />
                  <span className="truncate">{fact.text}</span>
                </li>
              );
            })}
          </ul>
        ) : null}

        <div className="mt-5 flex flex-wrap items-center gap-2 border-t border-line pt-4">
          {record.repoUrl ? (
            <a
              href={record.repoUrl}
              target="_blank"
              rel="noreferrer"
              className="inline-flex items-center gap-1.5 border border-line px-2.5 py-1.5 text-[10.5px] text-ink-2 transition-colors hover:border-accent hover:text-ink"
            >
              <GithubLogo size={12} aria-hidden />
              Repository
              <ArrowSquareOut size={10} aria-hidden />
            </a>
          ) : null}
          {record.demoUrl ? (
            <a
              href={record.demoUrl}
              target="_blank"
              rel="noreferrer"
              className="inline-flex items-center gap-1.5 border border-line px-2.5 py-1.5 text-[10.5px] text-ink-2 transition-colors hover:border-accent hover:text-ink"
            >
              <CalendarBlank size={12} aria-hidden />
              Live demo
              <ArrowSquareOut size={10} aria-hidden />
            </a>
          ) : null}
          <div className="ml-auto flex flex-wrap items-center gap-2">
            <Button variant="quiet" onClick={onEdit} disabled={busy}>
              <PencilSimple size={11} weight="bold" aria-hidden />
              Edit
            </Button>
            <Button onClick={onResume} disabled={busy}>
              {record.resumeAdded ? "Update resume" : "Add to resume"}
            </Button>
            <DeleteButton
              label={`Delete ${record.name}`}
              onClick={onDelete}
              disabled={busy}
            />
          </div>
        </div>
      </div>
    </Panel>
  );
}

export default function HackathonsPage() {
  const records = useResource(() => api.hackathons());
  const [adding, setAdding] = useState(false);
  const [editing, setEditing] = useState<Hackathon | null>(null);
  const [filter, setFilter] = useState<Filter>("all");
  const [busyId, setBusyId] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);

  const all = records.data?.items ?? [];
  const counts = records.data?.counts;
  const visible = filter === "all" ? all : all.filter((record) => record.status === filter);

  function openAdd() {
    setEditing(null);
    setAdding(true);
    setNote(null);
    window.scrollTo({ top: 0, behavior: "smooth" });
  }

  function openEdit(record: Hackathon) {
    setAdding(false);
    setEditing(record);
    setNote(null);
    window.scrollTo({ top: 0, behavior: "smooth" });
  }

  function closeForm() {
    setAdding(false);
    setEditing(null);
  }

  function saved(message: string) {
    closeForm();
    setNote(message);
    records.reload();
  }

  async function addToResume(record: Hackathon) {
    setBusyId(record.id);
    setActionError(null);
    setNote(null);
    try {
      await api.addHackathonToResume(record.id);
      setNote(
        record.resumeAdded
          ? `${record.name} updated in the resume’s Hackathons section.`
          : `${record.name} added to the resume’s Hackathons section.`,
      );
      records.reload();
    } catch (cause) {
      setActionError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusyId(null);
    }
  }

  async function remove(record: Hackathon) {
    if (
      !window.confirm(
        `Delete “${record.name}”? A resume copy you already added stays where it is.`,
      )
    ) {
      return;
    }
    setBusyId(record.id);
    setActionError(null);
    setNote(null);
    try {
      await api.deleteHackathon(record.id);
      setNote("Hackathon deleted. The resume copy was left alone.");
      records.reload();
    } catch (cause) {
      setActionError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusyId(null);
    }
  }

  const open = adding || editing !== null;

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Make · hackathons"
        title={
          <>
            The weekends
            <br />
            that shipped.
          </>
        }
        lede="Keep the whole record: where it happened, what you built, where the code lives and the story worth telling. A hackathon reaches the resume only when you explicitly add it."
        aside={
          <div className="border-l border-line pl-6">
            <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
              {records.loading ? "—" : counts?.total ?? 0}
            </div>
            <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
              saved
            </p>
          </div>
        }
      />

      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-1.5" aria-label="Filter by status">
          {(["all", "participating", "completed", "planned"] as const).map((value) => {
            const label =
              value === "all"
                ? "All"
                : STATUS_OPTIONS.find((option) => option.value === value)?.label ?? value;
            const count =
              value === "all"
                ? counts?.total ?? 0
                : value === "participating"
                  ? counts?.participating ?? 0
                  : value === "completed"
                    ? counts?.completed ?? 0
                    : counts?.planned ?? 0;
            return (
              <button
                key={value}
                type="button"
                onClick={() => setFilter(value)}
                aria-pressed={filter === value}
                className={cn(
                  "border px-2.5 py-1.5 font-mono text-[9.5px] uppercase tracking-[0.12em] transition-colors",
                  filter === value
                    ? "border-accent bg-accent text-accent-ink"
                    : "border-line text-ink-3 hover:border-line-strong hover:text-ink",
                )}
              >
                {label} <span className="mono-num">{count}</span>
              </button>
            );
          })}
        </div>
        <Button variant="primary" onClick={openAdd}>
          <Plus size={12} weight="bold" aria-hidden />
          Add hackathon
        </Button>
      </div>

      {note ? <FormNotice>{note}</FormNotice> : null}
      {actionError ? <FormError>{actionError}</FormError> : null}

      {open ? (
        <RecordForm
          key={editing?.id ?? "new"}
          initial={editing ? fromRecord(editing) : blank()}
          editing={editing}
          onSaved={saved}
          onCancel={closeForm}
        />
      ) : null}

      {records.error ? (
        <Panel>
          <ErrorNote
            title="Hackathons did not load"
            detail={describeError(records.error)}
            action={<Button onClick={records.reload}>Try again</Button>}
          />
        </Panel>
      ) : records.loading ? (
        <div className="flex flex-col gap-4">
          <Skeleton className="h-40 w-full" />
          <Skeleton className="h-40 w-full" />
        </div>
      ) : visible.length === 0 ? (
        <Panel>
          <EmptyState
            title={all.length === 0 ? "No hackathons saved yet." : "Nothing in this filter."}
            body={
              all.length === 0
                ? "Add the first one. Name, dates and format are enough to start; repo, result and story can come later."
                : "Switch back to All, or add a record with this status."
            }
            action={
              all.length === 0 ? (
                <Button variant="primary" onClick={openAdd}>
                  <Plus size={12} weight="bold" aria-hidden />
                  Add your first hackathon
                </Button>
              ) : null
            }
          />
        </Panel>
      ) : (
        <Stagger className="flex flex-col gap-4">
          {visible.map((record) => (
            <StaggerItem key={record.id}>
              <RecordCard
                record={record}
                busy={busyId === record.id}
                onEdit={() => openEdit(record)}
                onResume={() => void addToResume(record)}
                onDelete={() => void remove(record)}
              />
            </StaggerItem>
          ))}
        </Stagger>
      )}

      <Reveal>
        <div className="grid gap-4 border border-line bg-surface/50 p-4 md:grid-cols-3">
          <div>
            <p className="gutter">Resume</p>
            <p className="mt-2 text-[11.5px] leading-relaxed text-ink-2">
              “Add to resume” copies the project, dates, result and highlights into the
              Hackathons section. Pressing it again updates that same entry.
            </p>
            <Link
              href="/resume/edit"
              className="mt-2 inline-flex items-center gap-1 text-[11px] text-ink underline decoration-line-strong underline-offset-4 hover:decoration-accent"
            >
              Open the resume source
              <ArrowSquareOut size={10} aria-hidden />
            </Link>
          </div>
          <div>
            <p className="gutter">Proof</p>
            <p className="mt-2 text-[11.5px] leading-relaxed text-ink-2">
              The repo and demo links are stored as typed. Nothing is fetched, starred or
              claimed on your behalf.
            </p>
          </div>
          <div>
            <p className="gutter">History</p>
            <p className="mt-2 text-[11.5px] leading-relaxed text-ink-2">
              Deleting a record removes the history row. A resume entry you already added is
              a snapshot and stays put.
            </p>
          </div>
        </div>
      </Reveal>

      <Gutter>
        Dates are optional. If a range is supplied, the end cannot come before the start.
      </Gutter>
    </div>
  );
}
