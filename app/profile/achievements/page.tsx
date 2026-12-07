"use client";

import { useState } from "react";
import Link from "next/link";
import { Trophy } from "@phosphor-icons/react";
import {
  api,
  describeError,
  type HackathonInput,
  type HackathonMode,
  type HackathonStatus,
} from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { Badge, Button, ButtonLink, EmptyState, ErrorNote, Gutter, Panel, PanelHead, Skeleton } from "@/components/ui/kit";
import { Field, FormError, FormNotice, Input, Select, Textarea } from "@/components/ui/form";
import { DeleteButton } from "@/components/ui/delete-button";

/**
 * Profile → Achievements: everything you built or won, added in one place.
 *
 * Three existing stores, one front door:
 *  - Hackathons (`/hackathons` API) — the full record form, copied from the
 *    Hackathons page so both surfaces write identical rows. "Add to resume"
 *    stays explicit, tone "quiet" until clicked.
 *  - Resume sections achievements/certificates/badges — listed with counts;
 *    entries are added in Resume → Edit (single editor, no second copy).
 *  - Growth proof kinds (brag, skill_evidence, case_study) — listed; added
 *    on the Growth page where their forms already live.
 */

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

function blank(): HackathonInput {
  return {
    name: "", status: "completed", mode: "virtual", location: "",
    startDate: "", endDate: "", role: "", projectName: "", repoUrl: "",
    demoUrl: "", techStack: "", team: "", outcome: "", summary: "", highlights: "",
  };
}

function trim(value: string | null | undefined): string | null {
  const next = (value ?? "").trim();
  return next.length > 0 ? next : null;
}

function payload(value: HackathonInput): HackathonInput {
  return {
    name: value.name.trim(), status: value.status, mode: value.mode,
    location: trim(value.location), startDate: trim(value.startDate), endDate: trim(value.endDate),
    role: trim(value.role), projectName: trim(value.projectName), repoUrl: trim(value.repoUrl),
    demoUrl: trim(value.demoUrl), techStack: trim(value.techStack), team: trim(value.team),
    outcome: trim(value.outcome), summary: trim(value.summary), highlights: trim(value.highlights),
  };
}

export default function ProfileAchievementsPage() {
  const hackathons = useResource(() => api.hackathons());
  const resume = useResource(() => api.resumeProfile());
  const growth = useResource(() => api.growthItems());
  const [value, setValue] = useState<HackathonInput>(blank());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [resumeBusy, setResumeBusy] = useState<string | null>(null);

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
    setNote(null);
    try {
      await api.createHackathon(payload(value));
      setNote("Hackathon saved. Add it to your resume below — or later, from the Hackathons page.");
      setValue(blank());
      hackathons.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  async function addToResume(id: string) {
    setResumeBusy(id);
    try {
      await api.addHackathonToResume(id);
      hackathons.reload();
      setNote("Added to your resume document. Edit the wording in Resume → Edit.");
    } catch (cause) {
      setNote(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setResumeBusy(null);
    }
  }

  async function remove(id: string, name: string) {
    if (!window.confirm(`Delete “${name}”? This cannot be undone.`)) return;
    try {
      await api.deleteHackathon(id);
      hackathons.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    }
  }

  const items = hackathons.data?.items ?? [];
  const sections = resume.data?.sections ?? {};
  const certCount = (sections.certificates?.length ?? 0) + (sections.badges?.length ?? 0) + (sections.achievements?.length ?? 0);
  const bragCount = (growth.data ?? []).filter((g) => g.kind === "brag" || g.kind === "skill_evidence" || g.kind === "case_study").length;

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Profile · achievements"
        title={
          <>
            What you built,
            <br />
            what you won.
          </>
        }
        lede="Hackathons in full, certificates and badges on the resume, wins and proof from Growth — add them here, in one place. Nothing reaches your resume until you explicitly add it."
        aside={
          <div className="border-l border-line pl-6">
            <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
              {hackathons.loading ? "—" : items.length}
            </div>
            <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">hackathons logged</p>
          </div>
        }
      />

      {note ? <FormNotice>{note}</FormNotice> : null}

      <Panel>
        <PanelHead label="Add a hackathon" action={<Trophy size={16} aria-hidden />} />
        <form onSubmit={submit} className="flex flex-col gap-5 p-4 md:p-5">
          <div className="grid gap-4 sm:grid-cols-2">
            <Field label="Hackathon name" className="sm:col-span-2">
              <Input value={value.name} onChange={(event) => set("name", event.target.value)} placeholder="Campus Hacks 2026" required />
            </Field>
            <Field label="Status">
              <Select value={value.status} onChange={(event) => set("status", event.target.value as HackathonStatus)}>
                {STATUS_OPTIONS.map((o) => <option key={o.value} value={o.value}>{o.label}</option>)}
              </Select>
            </Field>
            <Field label="Format">
              <Select value={value.mode} onChange={(event) => set("mode", event.target.value as HackathonMode)}>
                {MODE_OPTIONS.map((o) => <option key={o.value} value={o.value}>{o.label}</option>)}
              </Select>
            </Field>
            <Field label="Place" hint="City, venue or “Remote”. Optional.">
              <Input value={value.location ?? ""} onChange={(event) => set("location", event.target.value)} placeholder="Bengaluru, India" />
            </Field>
            <div className="grid grid-cols-2 gap-3">
              <Field label="From"><Input type="date" value={value.startDate ?? ""} onChange={(event) => set("startDate", event.target.value)} /></Field>
              <Field label="To"><Input type="date" value={value.endDate ?? ""} onChange={(event) => set("endDate", event.target.value)} /></Field>
            </div>
          </div>

          <div className="border-t border-line pt-4">
            <p className="gutter mb-3">Project</p>
            <div className="grid gap-4 sm:grid-cols-2">
              <Field label="Project name"><Input value={value.projectName ?? ""} onChange={(event) => set("projectName", event.target.value)} placeholder="Signal" /></Field>
              <Field label="Your role"><Input value={value.role ?? ""} onChange={(event) => set("role", event.target.value)} placeholder="Backend and API" /></Field>
              <Field label="Repository" hint="GitHub, GitLab or any http(s) repo link."><Input value={value.repoUrl ?? ""} onChange={(event) => set("repoUrl", event.target.value)} placeholder="https://github.com/you/project" inputMode="url" /></Field>
              <Field label="Live demo"><Input value={value.demoUrl ?? ""} onChange={(event) => set("demoUrl", event.target.value)} placeholder="https://project.example.com" inputMode="url" /></Field>
              <Field label="Tech stack"><Input value={value.techStack ?? ""} onChange={(event) => set("techStack", event.target.value)} placeholder="Rust, Next.js, SQLite" /></Field>
              <Field label="Team" hint="Names and what each person did. Optional."><Input value={value.team ?? ""} onChange={(event) => set("team", event.target.value)} placeholder="Ari — API · Sam — design" /></Field>
            </div>
          </div>

          <div className="border-t border-line pt-4">
            <p className="gutter mb-3">Result and story</p>
            <div className="flex flex-col gap-4">
              <Field label="Outcome" hint="Winner, finalist, judge's pick, or what you actually got.">
                <Input value={value.outcome ?? ""} onChange={(event) => set("outcome", event.target.value)} placeholder="Finalist · top 8 of 120" />
              </Field>
              <Field label="What happened" hint="2–4 resume-ready lines: the problem, what you built, what happened.">
                <Textarea value={value.summary ?? ""} onChange={(event) => set("summary", event.target.value)} placeholder="Built a trust layer for student opportunities in 36 hours…" />
              </Field>
              <Field label="Resume highlights" hint="One achievement per line. This is what “Add to resume” copies; leave it blank to use the story above.">
                <Textarea value={value.highlights ?? ""} onChange={(event) => set("highlights", event.target.value)} placeholder={"Shipped a working API in 36 hours.\nCut scam listings by 38% on a labelled sample."} className="min-h-28" />
              </Field>
            </div>
          </div>

          {error ? <FormError>{error}</FormError> : null}
          <div className="flex flex-wrap items-center gap-3">
            <Button type="submit" variant="primary" disabled={busy}>
              {busy ? "Saving…" : "Save hackathon"}
            </Button>
            <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
              stored locally · nothing reaches the resume until you ask
            </span>
          </div>
        </form>
      </Panel>

      {hackathons.loading ? (
        <Skeleton className="h-32 w-full" />
      ) : hackathons.error ? (
        <ErrorNote title="Hackathons did not load" detail={describeError(hackathons.error)} action={<Button onClick={hackathons.reload}>Try again</Button>} />
      ) : items.length === 0 ? (
        <EmptyState title="No hackathons yet" body="Add your first above — name, dates, what you built, outcome. The story fields are what make it resume-ready later." />
      ) : (
        <Panel>
          <PanelHead label="Logged hackathons" action={<Badge tone="quiet">{items.length}</Badge>} />
          <div className="divide-y divide-line">
            {items.map((record) => (
              <div key={record.id} className="flex flex-wrap items-center gap-2 px-4 py-3">
                <div className="min-w-0 flex-1">
                  <p className="truncate text-[12.5px] text-ink">{record.name}</p>
                  <p className="mt-0.5 truncate font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
                    {[record.projectName, record.outcome, record.resumeEntryId ? "on resume" : null].filter(Boolean).join(" · ") || record.status}
                  </p>
                </div>
                {!record.resumeEntryId ? (
                  <Button variant="quiet" disabled={resumeBusy === record.id} onClick={() => void addToResume(record.id)}>
                    {resumeBusy === record.id ? "Adding…" : "Add to resume"}
                  </Button>
                ) : (
                  <Badge tone="solid">on resume</Badge>
                )}
                <DeleteButton label={`Delete ${record.name}`} onClick={() => void remove(record.id, record.name)} />
              </div>
            ))}
          </div>
        </Panel>
      )}

      <div className="grid gap-4 sm:grid-cols-2">
        <Panel>
          <PanelHead label="Certificates, badges & achievements" action={<Badge tone="quiet">{certCount}</Badge>} />
          <div className="space-y-3 p-4">
            <p className="text-[12px] leading-relaxed text-ink-2">
              These live as resume sections (title, issuer under subtitle, date, optional proof file) so one editor owns them.
            </p>
            <div className="flex flex-wrap gap-2">
              <ButtonLink href="/resume/edit" variant="outline">Add in Resume → Edit</ButtonLink>
              <ButtonLink href="/hackathons" variant="quiet">Full hackathon records</ButtonLink>
            </div>
          </div>
        </Panel>
        <Panel>
          <PanelHead label="Wins & proof" action={<Badge tone="quiet">{bragCount}</Badge>} />
          <div className="space-y-3 p-4">
            <p className="text-[12px] leading-relaxed text-ink-2">
              Brag entries, case studies, and skill evidence from Growth — capture the win while the numbers are fresh.
            </p>
            <div className="flex flex-wrap gap-2">
              <ButtonLink href="/growth" variant="outline">Add a win in Growth</ButtonLink>
              <ButtonLink href="/evidence" variant="quiet">Evidence ledger</ButtonLink>
            </div>
          </div>
        </Panel>
      </div>

      <Gutter>
        Next: <Link href="/profile/skills" className="text-accent hover:underline">Skills</Link> — what you know, with proof.
      </Gutter>
    </div>
  );
}
