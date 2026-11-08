"use client";

import { useMemo, useState } from "react";
import Link from "next/link";
import { Certificate, LinkSimple, Trash } from "@phosphor-icons/react";
import {
  api,
  describeError,
  type EvidenceItem,
  type EvidenceLedger,
  type EvidenceState,
  type EvidenceStrength,
} from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { Reveal } from "@/components/motion/primitives";
import {
  Badge,
  Button,
  EmptyState,
  ErrorNote,
  Gutter,
  Panel,
  PanelHead,
  Skeleton,
  SkeletonRows,
  Stat,
} from "@/components/ui/kit";
import { Field, FormError, FormNotice, Input, Textarea } from "@/components/ui/form";
import { cn } from "@/lib/utils";

const KIND_LABELS: Record<string, string> = {
  skill_evidence: "Skill evidence",
  case_study: "Case study",
  github_audit: "GitHub audit",
  brag: "Brag entry",
  public_profile: "Public profile",
  offer: "Offer",
  resource: "Learning resource",
};

const STRENGTH_LABELS: Record<EvidenceStrength, string> = {
  strong: "Strong",
  medium: "Medium",
  light: "Light",
  learning: "Learning",
  none: "None",
};

const STATE_LABELS: Record<EvidenceState, string> = {
  demonstrated: "Demonstrated",
  unsupported: "Unsupported",
  learning: "Learning",
  untracked: "Untracked",
};

const FILTERS = ["all", "strong", "medium", "light", "learning"] as const;
type Filter = (typeof FILTERS)[number];

function strengthTone(strength: EvidenceStrength): "solid" | "line" | "quiet" {
  if (strength === "strong") return "solid";
  if (strength === "medium" || strength === "light") return "line";
  return "quiet";
}

function stateTone(state: EvidenceState): "solid" | "line" | "quiet" {
  if (state === "unsupported") return "solid";
  if (state === "demonstrated") return "line";
  return "quiet";
}

function when(value: string | null): string {
  if (!value) return "never";
  return value.slice(0, 10);
}

function LedgerRow({
  item,
  busy,
  onDelete,
}: {
  item: EvidenceItem;
  busy: boolean;
  onDelete: () => void;
}) {
  const growthId = item.id.startsWith("growth:") ? item.id.slice("growth:".length) : null;
  return (
    <li className="flex flex-col gap-3 px-4 py-4 md:flex-row md:items-start">
      <div className="min-w-0 flex-1">
        <div className="flex flex-wrap items-center gap-2">
          <Badge tone={strengthTone(item.strength)}>{STRENGTH_LABELS[item.strength]}</Badge>
          <span className="font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3">
            {KIND_LABELS[item.kind] ?? item.kind}
          </span>
          <span className="font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3">
            {when(item.occurredAt)}
          </span>
        </div>
        <p className="mt-2 text-[13.5px] leading-snug text-ink">{item.title}</p>
        {item.detail ? (
          <p className="mt-1.5 max-w-[70ch] text-[11.5px] leading-relaxed text-ink-2">
            {item.detail}
          </p>
        ) : null}
        {item.skills.length > 0 ? (
          <div className="mt-2 flex flex-wrap gap-1.5">
            {item.skills.map((skill) => (
              <span key={skill} className="border border-line px-1.5 py-0.5 text-[10.5px] text-ink-3">
                {skill}
              </span>
            ))}
          </div>
        ) : (
          <p className="mt-2 text-[10.5px] text-ink-3">
            No skill named, so this proof is not counted against a claim.
          </p>
        )}
      </div>
      <div className="flex shrink-0 items-center gap-2">
        {item.url ? (
          <a
            href={item.url}
            target="_blank"
            rel="noreferrer"
            className="inline-flex h-8 items-center gap-1.5 border border-line px-2.5 text-[11px] text-ink-2 transition-colors hover:border-line-strong hover:text-ink"
          >
            <LinkSimple size={12} weight="bold" aria-hidden />
            Open
          </a>
        ) : null}
        {growthId ? (
          <Button variant="quiet" onClick={onDelete} disabled={busy} aria-label={`Delete ${item.title}`}>
            <Trash size={12} weight="bold" aria-hidden />
          </Button>
        ) : (
          <Link
            href="/resources"
            className="font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3 hover:text-ink"
          >
            manage
          </Link>
        )}
      </div>
    </li>
  );
}

export default function EvidencePage() {
  const ledger = useResource(() => api.evidenceLedger());
  const [filter, setFilter] = useState<Filter>("all");
  const [busyId, setBusyId] = useState<string | null>(null);
  const [listError, setListError] = useState<string | null>(null);

  const [skill, setSkill] = useState("");
  const [proof, setProof] = useState("");
  const [evidenceUrl, setEvidenceUrl] = useState("");
  const [level, setLevel] = useState("");
  const [saving, setSaving] = useState(false);
  const [formError, setFormError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const data: EvidenceLedger | null = ledger.data;
  const items = useMemo(() => {
    const all = data?.items ?? [];
    return filter === "all" ? all : all.filter((item) => item.strength === filter);
  }, [data?.items, filter]);

  async function add(event: React.FormEvent) {
    event.preventDefault();
    if (saving) return;
    if (!skill.trim() || !proof.trim()) {
      setFormError("Name the skill and the proof. A skill with no proof is a claim, not evidence.");
      return;
    }
    setSaving(true);
    setFormError(null);
    setNotice(null);
    try {
      await api.createGrowthItem({
        kind: "skill_evidence",
        title: skill.trim(),
        status: "done",
        url: evidenceUrl.trim() || null,
        data: {
          level: level.trim(),
          proof: proof.trim(),
          evidenceUrl: evidenceUrl.trim(),
        },
      });
      setSkill("");
      setProof("");
      setEvidenceUrl("");
      setLevel("");
      setNotice("Proof saved. The ledger and the claim behind it now agree.");
      ledger.reload();
    } catch (cause) {
      setFormError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setSaving(false);
    }
  }

  async function remove(item: EvidenceItem) {
    const growthId = item.id.slice("growth:".length);
    if (!window.confirm(`Delete “${item.title}” from the ledger?`)) return;
    setBusyId(item.id);
    setListError(null);
    try {
      await api.deleteGrowthItem(growthId);
      ledger.reload();
    } catch (cause) {
      setListError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusyId(null);
    }
  }

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Grow · evidence"
        title={
          <>
            The proof
            <br />
            behind the claim.
          </>
        }
        lede="Every artifact you can point at, grouped by the skill it supports. A skill marked done without linked proof stays visible as unsupported."
        aside={
          <div className="flex items-end gap-8 border-l border-line pl-6">
            <div>
              <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
                {ledger.loading ? "—" : data?.totals.evidence ?? 0}
              </div>
              <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
                proof items
              </p>
            </div>
            <div className="hidden sm:block">
              <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
                {ledger.loading ? "—" : `${data?.totals.evidencePercent ?? 0}%`}
              </div>
              <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
                demonstrated
              </p>
            </div>
          </div>
        }
      />

      <Reveal>
        <div className="grid border-l border-t border-line sm:grid-cols-2 lg:grid-cols-4">
          {([
            ["demonstrated", data?.totals.demonstrated ?? 0, "done + proof"],
            ["unsupported", data?.totals.unsupported ?? 0, "done, no proof"],
            ["learning", data?.totals.learning ?? 0, "tracked, not done"],
            ["untracked", data?.totals.untrackedSkills ?? 0, "proof, no skill row"],
          ] as [string, number, string][]).map(([label, value, hint]) => (
            <div key={label} className="border-b border-r border-line bg-canvas px-4 py-5">
              <Stat value={value} label={label} hint={hint} />
            </div>
          ))}
        </div>
      </Reveal>

      <div className="grid gap-4 lg:grid-cols-12">
        <Reveal className="min-w-0 lg:col-span-7">
          <Panel>
            <PanelHead
              label="Proof ledger"
              action={
                <span className="mono-num text-[10px] text-ink-3">
                  {items.length} shown
                </span>
              }
            />
            <div className="flex flex-wrap gap-1.5 border-b border-line p-3">
              {FILTERS.map((option) => (
                <button
                  key={option}
                  type="button"
                  onClick={() => setFilter(option)}
                  className={cn(
                    "border px-2 py-1 font-mono text-[9px] uppercase tracking-[0.12em] transition-colors",
                    filter === option
                      ? "border-ink bg-ink text-canvas"
                      : "border-line text-ink-3 hover:border-line-strong hover:text-ink-2",
                  )}
                >
                  {option}
                </button>
              ))}
            </div>
            {listError ? (
              <p role="alert" className="border-b border-line px-4 py-2.5 text-[11.5px] text-ink-2">
                {listError}
              </p>
            ) : null}
            {ledger.error ? (
              <ErrorNote
                title="The ledger did not load"
                detail={describeError(ledger.error)}
                action={<Button onClick={ledger.reload}>Try again</Button>}
              />
            ) : ledger.loading ? (
              <SkeletonRows rows={4} />
            ) : items.length === 0 ? (
              <EmptyState
                title={filter === "all" ? "No proof recorded yet." : `No ${filter} proof.`}
                body="Save a project, case study, GitHub audit or skill evidence. The ledger only counts what you can point at."
                action={<Badge tone="quiet">nothing invented</Badge>}
              />
            ) : (
              <ul className="divide-y divide-line">
                {items.map((item) => (
                  <LedgerRow
                    key={item.id}
                    item={item}
                    busy={busyId === item.id}
                    onDelete={() => void remove(item)}
                  />
                ))}
              </ul>
            )}
          </Panel>
        </Reveal>

        <Reveal delay={0.06} className="min-w-0 lg:col-span-5">
          <Panel className="h-full">
            <PanelHead label="Claims coverage" action={<Badge tone="quiet">not a score</Badge>} />
            {ledger.loading ? (
              <div className="flex flex-col gap-2 p-4">
                {[0, 1, 2, 3, 4].map((index) => (
                  <Skeleton key={index} className="h-10" />
                ))}
              </div>
            ) : (data?.skills ?? []).length === 0 ? (
              <EmptyState
                title="No skills tracked."
                body="Add a skill in Learning, then attach proof here. The ledger will show which claims have something behind them."
                action={<Link href="/learning" className="text-[12px] text-accent hover:underline">Open Learning</Link>}
              />
            ) : (
              <ul className="divide-y divide-line">
                {(data?.skills ?? []).map((row) => (
                  <li key={`${row.state}-${row.skill}`} className="flex items-start gap-3 px-4 py-3">
                    <div className="min-w-0 flex-1">
                      <p className="truncate text-[12.5px] text-ink-2">{row.skill}</p>
                      <p className="mt-0.5 font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3">
                        {row.evidenceCount} proof · {STRENGTH_LABELS[row.strength]} · last {when(row.lastEvidenceAt)}
                      </p>
                    </div>
                    <Badge tone={stateTone(row.state)}>{STATE_LABELS[row.state]}</Badge>
                  </li>
                ))}
              </ul>
            )}
            <div className="border-t border-line px-4 py-3">
              <p className="text-[10.5px] leading-relaxed text-ink-3">
                {data?.totals.demonstrated ?? 0} of {data?.totals.skillsTracked ?? 0} tracked skills have
                at least one proof item. The formula is demonstrated ÷ tracked skills, never a
                readiness score.
              </p>
            </div>
          </Panel>
        </Reveal>
      </div>

      <Reveal delay={0.1}>
        <Panel>
          <PanelHead
            label="Add skill evidence"
            action={<Certificate size={14} className="text-ink-3" aria-hidden />}
          />
          <form onSubmit={add} className="grid gap-4 p-4 md:grid-cols-2 md:p-5">
            <Field label="Skill" hint="The exact skill name you want this proof to support.">
              <Input
                value={skill}
                onChange={(event) => setSkill(event.target.value)}
                placeholder="Distributed systems"
                maxLength={120}
              />
            </Field>
            <Field label="Level" hint="Your words. The ledger does not infer proficiency.">
              <Input
                value={level}
                onChange={(event) => setLevel(event.target.value)}
                placeholder="Learning, working, strong"
                maxLength={80}
              />
            </Field>
            <Field label="Proof">
              <Textarea
                value={proof}
                onChange={(event) => setProof(event.target.value)}
                placeholder="What you built, what changed, how you measured it"
                maxLength={2000}
              />
            </Field>
            <Field label="Evidence link">
              <Input
                value={evidenceUrl}
                onChange={(event) => setEvidenceUrl(event.target.value)}
                placeholder="https://github.com/you/project"
                inputMode="url"
              />
            </Field>
            {formError ? <FormError>{formError}</FormError> : null}
            {notice ? <FormNotice>{notice}</FormNotice> : null}
            <div className="flex flex-wrap items-center gap-3 md:col-span-2">
              <Button type="submit" variant="primary" disabled={saving}>
                {saving ? "Saving…" : "Add proof"}
              </Button>
              <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
                stored locally · no file is uploaded
              </span>
            </div>
          </form>
        </Panel>
      </Reveal>

      <Gutter>
        A link is not verification. The ledger records what you can point at and what it
        supports; it does not claim the artifact is true, current or yours alone.
      </Gutter>
    </div>
  );
}
