"use client";

import { useState } from "react";
import Link from "next/link";
import { api, describeError } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { Badge, Button, EmptyState, ErrorNote, Gutter, Panel, PanelHead, Skeleton } from "@/components/ui/kit";
import { Field, FormError, FormNotice, Input, Select } from "@/components/ui/form";
import { DeleteButton } from "@/components/ui/delete-button";

/**
 * Profile → Skills: add a skill and its proof in one form.
 *
 * Writes the same rows as Learning (`POST /skills`) and Evidence
 * (`skill_evidence` growth items) — proof saved here shows in the ledger
 * and feeds the gap map immediately. Level stays your words; nothing is
 * inferred.
 */
const STATUSES = ["to-learn", "learning", "done"] as const;

export default function ProfileSkillsPage() {
  const skills = useResource(() => api.skills());
  const [name, setName] = useState("");
  const [category, setCategory] = useState("");
  const [status, setStatus] = useState<string>("learning");
  const [level, setLevel] = useState("0");
  const [targetDate, setTargetDate] = useState("");
  const [notes, setNotes] = useState("");
  const [proof, setProof] = useState("");
  const [evidenceUrl, setEvidenceUrl] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);

  async function submit(event: React.FormEvent) {
    event.preventDefault();
    if (busy) return;
    if (!name.trim()) {
      setError("A skill needs a name.");
      return;
    }
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      await api.createSkill({
        name: name.trim(),
        category: category.trim() || undefined,
        status,
        level: Number(level) || 0,
        targetDate: targetDate.trim() || null,
        notes: notes.trim() || null,
      });
      if (proof.trim()) {
        await api.createGrowthItem({
          kind: "skill_evidence",
          title: name.trim(),
          status: "done",
          url: evidenceUrl.trim() || null,
          data: { level: notes.trim(), proof: proof.trim(), evidenceUrl: evidenceUrl.trim() },
        });
      }
      setNote(proof.trim() ? "Skill and proof saved. The gap map can point at both now." : "Skill saved. Add proof below any time — a claim without proof stays visible as unsupported.");
      setName(""); setCategory(""); setLevel("0"); setTargetDate(""); setNotes(""); setProof(""); setEvidenceUrl("");
      skills.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  async function remove(id: string, label: string) {
    if (!window.confirm(`Delete skill “${label}”?`)) return;
    try {
      await api.deleteSkill(id);
      skills.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    }
  }

  const list = skills.data ?? [];

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Profile · skills"
        title={
          <>
            What you know,
            <br />
            with proof.
          </>
        }
        lede="Add the skill, then the proof that backs it — project, certificate, or link. Proof is what turns a claim into evidence the gap map and resume can use."
        aside={
          <div className="border-l border-line pl-6">
            <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
              {skills.loading ? "—" : list.length}
            </div>
            <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">skills tracked</p>
          </div>
        }
      />

      <Panel>
        <PanelHead label="Add a skill" />
        <form onSubmit={submit} className="flex flex-col gap-4 p-4 md:p-5">
          <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
            <Field label="Name">
              <Input value={name} onChange={(event) => setName(event.target.value)} placeholder="Rust, SQL, React…" required />
            </Field>
            <Field label="Category" hint="Blank lets the taxonomy decide.">
              <Input value={category} onChange={(event) => setCategory(event.target.value)} placeholder="Backend" />
            </Field>
            <Field label="Status">
              <Select value={status} onChange={(event) => setStatus(event.target.value)}>
                {STATUSES.map((s) => <option key={s} value={s}>{s.replace("-", " ")}</option>)}
              </Select>
            </Field>
            <Field label="Level (0–5)">
              <Input type="number" min={0} max={5} value={level} onChange={(event) => setLevel(event.target.value)} />
            </Field>
          </div>
          <div className="grid gap-3 sm:grid-cols-2">
            <Field label="Target date">
              <Input type="date" value={targetDate} onChange={(event) => setTargetDate(event.target.value)} />
            </Field>
            <Field label="Notes">
              <Input value={notes} onChange={(event) => setNotes(event.target.value)} placeholder="Where it stands, what is next" />
            </Field>
          </div>
          <div className="border-t border-line pt-4">
            <p className="gutter mb-3">Proof — optional, but decisive</p>
            <div className="grid gap-3 sm:grid-cols-2">
              <Field label="Proof" hint="Project, metric, certificate — what someone could check.">
                <Input value={proof} onChange={(event) => setProof(event.target.value)} placeholder="Shipped the API used by 3 teams" />
              </Field>
              <Field label="Evidence link">
                <Input value={evidenceUrl} onChange={(event) => setEvidenceUrl(event.target.value)} placeholder="https://…" inputMode="url" />
              </Field>
            </div>
          </div>
          {error ? <FormError>{error}</FormError> : null}
          {note ? <FormNotice>{note}</FormNotice> : null}
          <div>
            <Button type="submit" variant="primary" disabled={busy}>
              {busy ? "Saving…" : "Add skill"}
            </Button>
          </div>
        </form>
      </Panel>

      {skills.loading ? (
        <Skeleton className="h-32 w-full" />
      ) : skills.error ? (
        <ErrorNote title="Skills did not load" detail={describeError(skills.error)} action={<Button onClick={skills.reload}>Try again</Button>} />
      ) : list.length === 0 ? (
        <EmptyState title="No skills yet" body="Add your first skill above. The gap list on Learning is computed from the feed's demand minus what you own here." />
      ) : (
        <Panel>
          <PanelHead label="Your skills" action={<Badge tone="quiet">{list.length}</Badge>} />
          <div className="divide-y divide-line">
            {list.map((skill) => (
              <div key={skill.id} className="flex flex-wrap items-center gap-2 px-4 py-3">
                <div className="min-w-0 flex-1">
                  <p className="truncate text-[12.5px] text-ink">{skill.name}</p>
                  <p className="mt-0.5 truncate font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
                    {[skill.category, skill.status, `level ${skill.level}`, skill.targetDate].filter(Boolean).join(" · ")}
                  </p>
                </div>
                <DeleteButton label={`Delete ${skill.name}`} onClick={() => void remove(skill.id, skill.name)} />
              </div>
            ))}
          </div>
        </Panel>
      )}

      <Gutter>
        Full taxonomy, gap list, and claim coverage live on{" "}
        <Link href="/learning" className="text-accent hover:underline">Learning</Link> and{" "}
        <Link href="/evidence" className="text-accent hover:underline">Evidence</Link>. Next:{" "}
        <Link href="/profile/experience" className="text-accent hover:underline">Experience &amp; projects</Link>.
      </Gutter>
    </div>
  );
}
