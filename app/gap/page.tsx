"use client";

import { useState } from "react";
import { Plus } from "@phosphor-icons/react";
import {
  api,
  describeError,
  type CustomGapSkill,
  type GapAnalyzeResult,
} from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { Reveal } from "@/components/motion/primitives";
import { Badge, Button, EmptyState, ErrorNote, Gutter, Panel, PanelHead, Stat } from "@/components/ui/kit";
import { Field, FormError, Input, Textarea } from "@/components/ui/form";
import { DeleteButton } from "@/components/ui/delete-button";

const TONE = { demonstrated: "solid", claimed: "line", missing: "quiet" } as const;

function rowTone(state: string) {
  return state in TONE ? TONE[state as keyof typeof TONE] : "line";
}

export default function GapPage() {
  const summary = useResource(() => api.gapSummary());
  const custom = useResource(() => api.customGapSkills());

  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<GapAnalyzeResult | null>(null);

  const [canonical, setCanonical] = useState("");
  const [aliases, setAliases] = useState("");
  const [customBusy, setCustomBusy] = useState(false);
  const [customError, setCustomError] = useState<string | null>(null);
  const [planBusy, setPlanBusy] = useState<string | null>(null);
  const [planNotice, setPlanNotice] = useState<string | null>(null);
  const [variantBusy, setVariantBusy] = useState(false);

  async function analyze(event: React.FormEvent) {
    event.preventDefault();
    if (!text.trim()) {
      setError("Paste a job description or the role's requirements first.");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      setResult(await api.gapAnalyze(text));
      summary.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  async function addCustom(event: React.FormEvent) {
    event.preventDefault();
    if (!canonical.trim()) {
      setCustomError("A canonical skill name is required.");
      return;
    }
    setCustomBusy(true);
    setCustomError(null);
    try {
      await api.addGapSkill(
        canonical.trim(),
        aliases.split(",").map((item) => item.trim()).filter(Boolean),
      );
      setCanonical("");
      setAliases("");
      custom.reload();
    } catch (cause) {
      setCustomError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setCustomBusy(false);
    }
  }

  async function saveVariant() {
    if (!result) return;
    const firstLine = text.split("\n").map((line) => line.trim()).find(Boolean) ?? "Untitled role";
    const target = firstLine.slice(0, 120);
    setVariantBusy(true);
    setPlanNotice(null);
    try {
      const demonstrated = result.required.filter((row) => row.state === "demonstrated").map((row) => row.skill);
      const claimed = result.required.filter((row) => row.state === "claimed").map((row) => row.skill);
      const missing = result.required.filter((row) => row.state === "missing").map((row) => row.skill);
      await api.createGrowthItem({
        kind: "resume_variant",
        title: `Tailored variant — ${target}`.slice(0, 200),
        status: "open",
        tags: ["tailoring"],
        data: {
          target,
          atsScore: String(result.coveragePercent),
          changes: [
            `Demonstrated: ${demonstrated.length ? demonstrated.join(", ") : "none"}.`,
            `Claimed without evidence: ${claimed.length ? claimed.join(", ") : "none"}.`,
            `Missing: ${missing.length ? missing.join(", ") : "none"}.`,
            "This is a coverage plan from the saved analysis, not generated resume text.",
          ].join("\n"),
          outcome: "Not sent yet.",
        },
      });
      setPlanNotice("Saved as a resume variant. Link it when you track an application.");
    } catch (cause) {
      setPlanNotice(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setVariantBusy(false);
    }
  }

  async function addToPlan(skill: string) {
    setPlanBusy(skill);
    setPlanNotice(null);
    try {
      await api.createGrowthItem({
        kind: "learning_task",
        title: `Learn ${skill}`,
        status: "open",
        tags: ["gap-plan", skill],
        data: {
          outcome: `Can demonstrate ${skill} with a project or a written explanation.`,
          resource: "Chosen from the gap analysis; no resource selected yet.",
          source: "gap analysis",
        },
      });
      setPlanNotice(`${skill} added to the growth plan as a learning task.`);
    } catch (cause) {
      setPlanNotice(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setPlanBusy(null);
    }
  }

  async function removeCustom(skill: CustomGapSkill) {
    if (!window.confirm(`Remove “${skill.canonical}” from your gap dictionary?`)) return;
    setCustomError(null);
    try {
      await api.deleteGapSkill(skill.id);
      custom.reload();
    } catch (cause) {
      setCustomError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    }
  }

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Grow · gap"
        title={
          <>
            What the role
            <br />
            actually asks for.
          </>
        }
        lede="Paste a posting and see which requirements you can demonstrate, which you only claim, and which are missing. Coverage is shown with its formula; it is not a readiness score."
        aside={
          <div className="flex items-end gap-8 border-l border-line pl-6">
            <Stat
              value={result ? `${result.evidencePercent}%` : summary.data?.hasAnalysis ? `${summary.data.evidencePercent}%` : "—"}
              label="evidence"
              hint="demonstrated ÷ required"
            />
          </div>
        }
      />

      <div className="grid gap-4 lg:grid-cols-12">
        <div className="flex min-w-0 flex-col gap-4 lg:col-span-8">
          <Reveal>
            <Panel>
              <PanelHead label="Analyse a role" />
              <form onSubmit={analyze} className="flex flex-col gap-3 p-4">
                <Field label="Job description">
                  <Textarea
                    value={text}
                    onChange={(event) => setText(event.target.value)}
                    placeholder="Paste a job description. The dictionary matches named technologies; unknown technical-looking terms are listed separately rather than dropped."
                    className="min-h-40"
                  />
                </Field>
                {error ? <FormError>{error}</FormError> : null}
                <div className="flex flex-wrap items-center gap-3">
                  <Button type="submit" variant="primary" disabled={busy}>
                    {busy ? "Reading…" : "Analyse"}
                  </Button>
                  <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
                    {result ? `${result.required.length} required · ${result.missing} missing` : "nothing analysed yet"}
                  </span>
                </div>
              </form>
            </Panel>
          </Reveal>

          {result ? (
            <>
              <Reveal>
                <Panel>
                  <PanelHead
                    label="Coverage"
                    action={
                      <div className="flex items-center gap-2">
                        <span className="mono-num text-[10px] text-ink-3">{result.coveragePercent}%</span>
                        <Button variant="quiet" onClick={() => void saveVariant()} disabled={variantBusy}>
                          {variantBusy ? "Saving…" : "Save as variant"}
                        </Button>
                      </div>
                    }
                  />
                  <div className="grid gap-4 p-4 sm:grid-cols-3">
                    <div>
                      <div className="mono-num text-[26px] text-ink">{result.demonstrated}</div>
                      <p className="mt-1 font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">demonstrated</p>
                      <p className="mt-1 text-[11px] text-ink-2">Done, with something you can point at.</p>
                    </div>
                    <div>
                      <div className="mono-num text-[26px] text-ink">{result.claimed}</div>
                      <p className="mt-1 font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">claimed</p>
                      <p className="mt-1 text-[11px] text-ink-2">Marked done, no evidence yet.</p>
                    </div>
                    <div>
                      <div className="mono-num text-[26px] text-ink">{result.missing}</div>
                      <p className="mt-1 font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">missing</p>
                      <p className="mt-1 text-[11px] text-ink-2">Asked for, not claimed.</p>
                    </div>
                  </div>
                  <div className="border-t border-line px-4 py-3">
                    <p className="font-mono text-[10px] leading-relaxed text-ink-3">
                      {result.coverageFormula} = {result.coverageNumerator} ÷ {result.coverageDenominator} = {result.coveragePercent}%
                    </p>
                    <p className="mt-1 font-mono text-[10px] leading-relaxed text-ink-3">
                      {result.evidenceFormula} = {result.evidenceNumerator} ÷ {result.evidenceDenominator} = {result.evidencePercent}%
                    </p>
                    <p className="mt-2 text-[11px] leading-relaxed text-ink-2">
                      Read against {result.sources.skillsConsidered} tracked skills ({result.sources.skillsDone} done) and {result.sources.resourcesConsidered} saved resources.
                    </p>
                  </div>
                  {result.nextActions.length > 0 ? (
                    <div className="border-t border-line px-4 py-3">
                      <p className="gutter">Next actions</p>
                      <ol className="mt-2 flex flex-wrap gap-2">
                        {result.nextActions.map((action, index) => (
                          <li key={action} className="border border-line-strong px-2 py-1 font-mono text-[10px] uppercase tracking-[0.1em] text-ink-2">
                            {index + 1}. {action}
                          </li>
                        ))}
                      </ol>
                    </div>
                  ) : null}
                </Panel>
              </Reveal>

              <Panel>
                <PanelHead label="Required skills" />
                {planNotice ? (
                  <p role="status" className="border-b border-line px-4 py-2 text-[11px] leading-relaxed text-ink-2">{planNotice}</p>
                ) : null}
                {result.required.length === 0 ? (
                  <EmptyState
                    title="No dictionary skill was named."
                    body="The posting may use tools the fixed dictionary does not carry. Add them below and analyse again; nothing is inferred silently."
                  />
                ) : (
                  <ul className="divide-y divide-line">
                    {result.required.map((row) => (
                      <li key={row.skill} className="flex flex-wrap items-start gap-3 px-4 py-3">
                        <div className="min-w-0 flex-1">
                          <div className="flex flex-wrap items-center gap-2">
                            <span className="text-[13px] text-ink">{row.skill}</span>
                            {row.category ? <Badge tone="quiet">{row.category}</Badge> : null}
                          </div>
                          <p className="mt-1 text-[11px] leading-relaxed text-ink-2">
                            {row.state === "demonstrated"
                              ? "Done, with evidence."
                              : row.state === "claimed"
                                ? "Marked done, but nothing backs it up yet."
                                : "The job asks for this and it is not tracked as done."}
                          </p>
                          {row.evidence ? (
                            <a href={row.evidence} target="_blank" rel="noreferrer" className="mt-1 inline-block text-[11px] text-ink-2 underline decoration-line-strong underline-offset-4 hover:decoration-accent">
                              {row.evidence}
                            </a>
                          ) : null}
                        </div>
                        <div className="flex shrink-0 flex-wrap items-center justify-end gap-2">
                          <span className="font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">{row.mentions}×</span>
                          <Badge tone={rowTone(row.state)}>{row.state}</Badge>
                          {row.state !== "demonstrated" ? (
                            <Button
                              variant="quiet"
                              onClick={() => void addToPlan(row.skill)}
                              disabled={planBusy !== null}
                              title={`Create a learning task for ${row.skill}`}
                            >
                              <Plus size={10} aria-hidden />
                              {planBusy === row.skill ? "Adding…" : "Plan"}
                            </Button>
                          ) : null}
                        </div>
                      </li>
                    ))}
                  </ul>
                )}
              </Panel>

              {result.unrecognized.length > 0 ? (
                <Panel>
                  <PanelHead label="Not in the dictionary" />
                  <div className="p-4">
                    <p className="text-[11.5px] leading-relaxed text-ink-2">
                      These terms looked technical but could not be placed. They are shown rather than dropped so the analysis does not look complete when it is not.
                    </p>
                    <ul className="mt-3 flex flex-wrap gap-2">
                      {result.unrecognized.map((term) => (
                        <li key={term.term} className="border border-line px-2 py-1 font-mono text-[10px] text-ink-2">
                          {term.term} · {term.mentions}
                        </li>
                      ))}
                    </ul>
                  </div>
                </Panel>
              ) : null}
            </>
          ) : (
            <Panel>
              <EmptyState
                title="No analysis yet."
                body="This page compares a posting against tracked skills and saved resources. It never invents the posting or the evidence."
              />
            </Panel>
          )}
        </div>

        <div className="flex min-w-0 flex-col gap-4 lg:col-span-4">
          <Panel>
            <PanelHead label="Your dictionary" />
            <form onSubmit={addCustom} className="flex flex-col gap-3 border-b border-line p-4">
              <Field label="Canonical name">
                <Input value={canonical} onChange={(event) => setCanonical(event.target.value)} placeholder="Playwright" />
              </Field>
              <Field label="Aliases" hint="Comma-separated spellings found in postings.">
                <Input value={aliases} onChange={(event) => setAliases(event.target.value)} placeholder="PW, playwright-js" />
              </Field>
              {customError ? <FormError>{customError}</FormError> : null}
              <Button type="submit" disabled={customBusy}>
                <Plus size={11} weight="bold" aria-hidden />
                {customBusy ? "Adding…" : "Add skill"}
              </Button>
            </form>
            {custom.error ? (
              <ErrorNote title="Custom skills did not load" detail={describeError(custom.error)} />
            ) : (custom.data ?? []).length === 0 ? (
              <p className="px-4 py-4 text-[12px] leading-relaxed text-ink-3">
                No custom skills. The built-in dictionary still runs; this list only adds names.
              </p>
            ) : (
              <ul className="divide-y divide-line">
                {(custom.data ?? []).map((skill) => (
                  <li key={skill.id} className="flex items-center gap-2 px-4 py-2.5">
                    <div className="min-w-0 flex-1">
                      <p className="truncate text-[12px] text-ink">{skill.canonical}</p>
                      {skill.aliases.length > 0 ? (
                        <p className="truncate font-mono text-[9.5px] text-ink-3">{skill.aliases.join(", ")}</p>
                      ) : null}
                    </div>
                    <DeleteButton label={`Remove ${skill.canonical}`} onClick={() => void removeCustom(skill)} />
                  </li>
                ))}
              </ul>
            )}
          </Panel>

          <div className="flex flex-col items-start gap-2">
            <Badge tone="quiet">measured, not guessed</Badge>
            <Gutter>
              Coverage counts only what is in the posting text. A missing date or an unread document is reported as not examined, not as zero evidence.
            </Gutter>
          </div>
        </div>
      </div>
    </div>
  );
}
