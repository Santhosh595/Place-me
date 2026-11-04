"use client";

import { useState } from "react";
import { ArrowUpRight, EnvelopeSimple, LinkSimple, PencilSimple, Printer } from "@phosphor-icons/react";
import { api, describeError, type ResumeTailorResult } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { Reveal } from "@/components/motion/primitives";
import {
  Badge,
  Button,
  ButtonLink,
  EmptyState,
  ErrorNote,
  Gutter,
  Panel,
  PanelHead,
  Skeleton,
} from "@/components/ui/kit";
import { Field, FormActions, FormError, FormNotice, Select, Textarea } from "@/components/ui/form";

export default function ResumePage() {
  const resume = useResource(() => api.resume());
  const templates = useResource(() => api.resumeTemplates());
  const [template, setTemplate] = useState("ats");
  const ats = useResource(() => api.resumeAts(template), [template]);
  const doc = resume.data;
  const sectionCount = doc?.sections.length ?? 0;
  const entryCount = doc?.sections.reduce((sum, section) => sum + section.entries.length, 0) ?? 0;
  const hasContact = Boolean(doc?.contact.name || doc?.contact.email || doc?.contact.links.length);
  const [jobDescription, setJobDescription] = useState("");
  const [tailoring, setTailoring] = useState(false);
  const [tailorError, setTailorError] = useState<string | null>(null);
  const [tailored, setTailored] = useState<ResumeTailorResult | null>(null);
  const [tailorNotice, setTailorNotice] = useState<string | null>(null);

  async function runTailor() {
    setTailoring(true);
    setTailorError(null);
    setTailorNotice(null);
    try {
      setTailored(await api.resumeTailor(jobDescription));
    } catch (cause) {
      setTailored(null);
      setTailorError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setTailoring(false);
    }
  }

  async function saveTailoredVariant() {
    if (!tailored) return;
    const firstLine = jobDescription.split("\n").map((line) => line.trim()).find(Boolean) ?? "Untitled role";
    try {
      await api.createGrowthItem({
        kind: "resume_variant",
        title: `Tailored variant — ${firstLine}`.slice(0, 200),
        status: "open",
        tags: ["tailoring"],
        data: {
          target: firstLine.slice(0, 120),
          atsScore: String(tailored.coveragePercent ?? ""),
          changes: [
            `Matched: ${tailored.matched.length ? tailored.matched.join(", ") : "none"}.`,
            `Missing: ${tailored.missing.length ? tailored.missing.join(", ") : "none"}.`,
            "No resume text was rewritten. This records the selection and coverage.",
          ].join("\n"),
          outcome: "Not sent yet.",
        },
      });
      setTailorNotice("Saved as a resume variant. Link it when you track an application.");
    } catch (cause) {
      setTailorError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    }
  }

  return (
    <div className="flex flex-col gap-8 print:gap-0">
      <div className="print:hidden">
      <PageHeader
        eyebrow="Make · resume"
        title={
          <>
            One document,
            <br />
            assembled.
          </>
        }
        lede="The canonical resume document, generated from the rows you have already stored. Nothing on this page is a separate draft that can drift from the data."
        aside={
          <div className="border-l border-line pl-6">
            <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
              {resume.loading ? "—" : entryCount}
            </div>
            <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
              entries
            </p>
          </div>
        }
      />
      </div>

      <div className="flex flex-wrap items-center justify-between gap-3 print:hidden">
        <div className="flex flex-wrap items-center gap-2">
          <ButtonLink href="/resume/edit" variant="primary">
            <PencilSimple size={12} weight="bold" aria-hidden />
            Edit source
          </ButtonLink>
          <ButtonLink href="/workspace" variant="quiet">Workspace files</ButtonLink>
        </div>
        <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
          phone and marks are excluded unless explicitly requested
        </span>
      </div>

      <Panel className="print:hidden">
        <PanelHead label="Tailor to a posting" />
        <div className="space-y-4 p-4">
          <Field label="Job description" hint="Entries are ranked by exact keyword overlap. Text is never rewritten.">
            <Textarea
              value={jobDescription}
              onChange={(event) => setJobDescription(event.target.value)}
              placeholder="Paste the posting. Common words are removed before coverage is calculated."
              className="min-h-28"
            />
          </Field>
          {tailorError ? <FormError>{tailorError}</FormError> : null}
          {tailorNotice ? <FormNotice>{tailorNotice}</FormNotice> : null}
          <FormActions>
            <Button variant="primary" onClick={() => void runTailor()} disabled={tailoring}>
              {tailoring ? "Matching…" : "Match my resume"}
            </Button>
            {tailored ? (
              <Button variant="quiet" onClick={() => void saveTailoredVariant()}>
                Save as variant
              </Button>
            ) : null}
            <span className="font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3">
              {tailored ? `${tailored.matched.length} of ${tailored.keywords.length} keywords matched` : "nothing matched yet"}
            </span>
          </FormActions>
          {tailored ? (
            <div className="space-y-3 border-t border-line pt-3">
              <div className="flex flex-wrap items-center gap-3">
                <span className="mono-num text-[26px] text-ink">{tailored.coveragePercent ?? "—"}%</span>
                <span className="text-[11px] text-ink-3">coverage of the usable keywords in the posting</span>
              </div>
              <div>
                <p className="font-mono text-[8.5px] uppercase tracking-[0.12em] text-ink-3">Matched</p>
                <p className="mt-1 text-[11.5px] text-ink-2">{tailored.matched.length ? tailored.matched.join(", ") : "none"}</p>
              </div>
              <div>
                <p className="font-mono text-[8.5px] uppercase tracking-[0.12em] text-ink-3">Missing</p>
                <p className="mt-1 text-[11.5px] text-ink-2">{tailored.missing.length ? tailored.missing.join(", ") : "none"}</p>
              </div>
              <div>
                <p className="font-mono text-[8.5px] uppercase tracking-[0.12em] text-ink-3">Strongest entries</p>
                {tailored.suggestions.length ? (
                  <ul className="mt-1 divide-y divide-line">
                    {tailored.suggestions.map((entry) => (
                      <li key={`${entry.section}-${entry.title}`} className="flex items-start justify-between gap-3 py-1.5">
                        <div className="min-w-0">
                          <p className="text-[11.5px] text-ink">{entry.title}</p>
                          <p className="text-[10px] text-ink-3">{entry.section} · {entry.matched.join(", ")}</p>
                        </div>
                        <span className="font-mono text-[10px] tabular-nums text-ink-3">{entry.score}</span>
                      </li>
                    ))}
                  </ul>
                ) : <p className="mt-1 text-[11.5px] text-ink-3">No stored entry shares a keyword with this posting.</p>}
              </div>
            </div>
          ) : null}
        </div>
      </Panel>

      <div className="grid gap-4 lg:grid-cols-12 print:block">
        <div className="min-w-0 lg:col-span-8">
          <Reveal>
            <Panel className="print:border-0 print:bg-transparent">
              <PanelHead
                label="Document"
                action={
                  <span className="mono-num text-[10px] text-ink-3">
                    {doc ? `generated ${doc.generatedAt}` : "—"}
                  </span>
                }
              />
              {resume.error ? (
                <ErrorNote
                  title="The resume document did not load"
                  detail={describeError(resume.error)}
                  action={<Button onClick={resume.reload}>Try again</Button>}
                />
              ) : resume.loading ? (
                <div className="flex flex-col gap-3 p-5">
                  <Skeleton className="h-10 w-1/2" />
                  <Skeleton className="h-4 w-1/3" />
                  <Skeleton className="h-28 w-full" />
                </div>
              ) : !doc ? (
                <EmptyState title="No document." body="The endpoint returned nothing to render." />
              ) : (
                <div className="p-5 md:p-7">
                  <div className="border-b border-line pb-6">
                    <h2 className="text-[28px] font-semibold leading-none tracking-[-0.04em] text-ink">
                      {doc.contact.name || "Unnamed"}
                    </h2>
                    <div className="mt-3 flex flex-wrap items-center gap-x-5 gap-y-2">
                      {doc.contact.email ? (
                        <span className="inline-flex items-center gap-1.5 text-[12px] text-ink-2">
                          <EnvelopeSimple size={13} aria-hidden />
                          {doc.contact.email}
                        </span>
                      ) : null}
                      {doc.contact.links.map((link) => (
                        <a
                          key={link}
                          href={link}
                          target="_blank"
                          rel="noreferrer"
                          className="inline-flex items-center gap-1.5 text-[12px] text-ink-2 underline decoration-line-strong underline-offset-4 transition-colors hover:decoration-accent"
                        >
                          <LinkSimple size={13} aria-hidden />
                          {link.replace(/^https?:\/\//, "").replace(/\/$/, "")}
                        </a>
                      ))}
                      {!hasContact ? (
                        <span className="font-mono text-[10px] uppercase tracking-[0.14em] text-ink-3">
                          contact not set
                        </span>
                      ) : null}
                    </div>
                  </div>

                  {sectionCount === 0 ? (
                    <p className="mt-6 text-[13px] leading-relaxed text-ink-2">
                      No sections yet. The document has a contact block and nothing else,
                      because no skills or milestones are available to build from.
                    </p>
                  ) : (
                    <div className="mt-6 flex flex-col gap-7">
                      {doc.sections.map((section) => (
                        <section key={section.title}>
                          <h3 className="gutter">{section.title}</h3>
                          <ol className="mt-3 divide-y divide-line border-t border-line">
                            {section.entries.map((entry, index) => (
                              <li
                                key={`${section.title}-${entry.title}-${index}`}
                                className="flex flex-col gap-1 py-3 sm:flex-row sm:items-baseline sm:justify-between sm:gap-6"
                              >
                                <span className="text-[13px] text-ink">{entry.title}</span>
                                {entry.detail ? (
                                  <span className="font-mono text-[10px] uppercase tracking-[0.1em] text-ink-3">
                                    {entry.detail}
                                  </span>
                                ) : null}
                              </li>
                            ))}
                          </ol>
                        </section>
                      ))}
                    </div>
                  )}
                </div>
              )}
            </Panel>
          </Reveal>

          <Reveal delay={0.05}>
            <Panel className="print:hidden">
              <PanelHead
                label="Preview & ATS"
                action={
                  <Select
                    value={template}
                    onChange={(event) => setTemplate(event.target.value)}
                    aria-label="Resume template"
                    className="h-7 w-40 text-[11px]"
                  >
                    {(templates.data ?? [{ id: "ats", name: "ATS", atsSafe: true, description: "" }]).map((item) => (
                      <option key={item.id} value={item.id}>
                        {item.name}{item.atsSafe ? "" : " · not ATS-safe"}
                      </option>
                    ))}
                  </Select>
                }
              />
              <div className="grid gap-px border-b border-line bg-line sm:grid-cols-2 xl:grid-cols-3">
                {(templates.data ?? []).map((item) => (
                  <button
                    key={item.id}
                    type="button"
                    onClick={() => setTemplate(item.id)}
                    aria-pressed={template === item.id}
                    className={`flex flex-col items-start gap-2 bg-surface p-3 text-left transition-colors hover:bg-raise ${template === item.id ? "outline outline-1 -outline-offset-1 outline-accent" : ""}`}
                  >
                    <span className="flex w-full items-baseline justify-between gap-2">
                      <span className="text-[12px] text-ink">{item.name}</span>
                      <span className="font-mono text-[8.5px] uppercase tracking-[0.08em] text-ink-3">
                        {item.atsSafe ? "ats-safe" : "styled"}
                      </span>
                    </span>
                    <span className="line-clamp-2 text-[10px] leading-relaxed text-ink-3">{item.description}</span>
                  </button>
                ))}
              </div>
              <div className="border-b border-line p-2">
                <iframe
                  key={template}
                  src={`/api/resume/preview?template=${encodeURIComponent(template)}`}
                  title="Resume preview"
                  className="h-[420px] w-full border border-line bg-white"
                />
              </div>
              <div className="p-4">
                {ats.error ? (
                  <p role="alert" className="text-[11.5px] text-ink-2">The ATS check did not load: {describeError(ats.error)}</p>
                ) : ats.loading || !ats.data ? (
                  <Skeleton className="h-14 w-full" />
                ) : (
                  <div className="flex flex-col gap-2">
                    <div className="flex flex-wrap items-center gap-2">
                      <Badge tone={ats.data.report.ok ? "solid" : "line"}>
                        {ats.data.report.ok ? "ATS check passes" : `${ats.data.report.findings.length} finding(s)`}
                      </Badge>
                      <span className="text-[11px] text-ink-2">
                        {ats.data.template.name}
                        {ats.data.template.atsSafe ? " · declared single-column" : " · declared multi-column"}
                      </span>
                    </div>
                    {ats.data.report.findings.length > 0 ? (
                      <ul className="flex flex-col gap-1.5">
                        {ats.data.report.findings.map((finding) => (
                          <li key={`${finding.code}-${finding.message}`} className="border-l border-line-strong pl-2.5 text-[11px] leading-relaxed text-ink-2">
                            <span className="font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">{finding.severity} · {finding.code}</span>
                            <br />{finding.message}
                          </li>
                        ))}
                      </ul>
                    ) : (
                      <p className="text-[11px] leading-relaxed text-ink-3">
                        The check inspects the rendered HTML, not a template&apos;s claim about itself.
                      </p>
                    )}
                  </div>
                )}
              </div>
            </Panel>
          </Reveal>
        </div>

        <div className="flex min-w-0 flex-col gap-4 lg:col-span-4 print:hidden">
          <Panel>
            <PanelHead label="Source" action={<ButtonLink href="/resume/edit" variant="quiet">Edit</ButtonLink>} />
            <div className="flex flex-col divide-y divide-line">
              <div className="flex items-baseline justify-between gap-3 px-4 py-3">
                <span className="text-[12px] text-ink-3">Schema</span>
                <span className="mono-num text-[12px] text-ink-2">
                  v{doc?.schemaVersion ?? "—"}
                </span>
              </div>
              <div className="flex items-baseline justify-between gap-3 px-4 py-3">
                <span className="text-[12px] text-ink-3">Sections</span>
                <span className="mono-num text-[12px] text-ink-2">{sectionCount}</span>
              </div>
              <div className="flex items-baseline justify-between gap-3 px-4 py-3">
                <span className="text-[12px] text-ink-3">Entries</span>
                <span className="mono-num text-[12px] text-ink-2">{entryCount}</span>
              </div>
            </div>
            <div className="grid grid-cols-2 gap-2 border-t border-line p-4">
              <a
                href="/api/resume/json"
                target="_blank"
                rel="noreferrer"
                className="inline-flex h-9 w-full items-center justify-center gap-2 border border-line-strong px-3 font-mono text-[10px] uppercase tracking-[0.14em] text-ink transition-colors hover:border-accent"
              >
                JSON
                <ArrowUpRight size={11} weight="bold" aria-hidden />
              </a>
              <Button variant="primary" onClick={() => window.print()}>
                <Printer size={12} weight="bold" aria-hidden />
                Print
              </Button>
            </div>
          </Panel>

          <Panel>
            <PanelHead label="Exports" />
            <ul className="divide-y divide-line">
              {[
                ["/api/resume/export.pdf", "Resume, as PDF"],
                ["/api/resume/export.docx", "Resume, as DOCX"],
                ["/api/resume/export.txt", "Resume, as plain text"],
                ["/api/export", "Everything, as JSON"],
                ["/api/export.csv", "Opportunities, as CSV"],
                ["/api/calendar.ics", "Deadlines, as iCalendar"],
              ].map(([href, label]) => (
                <li key={href}>
                  <a
                    href={href}
                    className="flex items-center justify-between gap-3 px-4 py-3 text-[12px] text-ink-2 transition-colors hover:bg-raise/60 hover:text-ink"
                  >
                    {label}
                    <ArrowUpRight size={11} weight="bold" aria-hidden />
                  </a>
                </li>
              ))}
            </ul>
          </Panel>

          <div className="flex flex-col items-start gap-2 print:hidden">
            <Badge tone="quiet">read only</Badge>
            <Gutter>
              The document reflects stored rows only. Exports convert that document; they
              do not create a second draft.
            </Gutter>
          </div>
        </div>
      </div>
    </div>
  );
}
