"use client";

import { useEffect, useState } from "react";
import {
  CheckCircle,
  Info,
  Question,
  XCircle,
} from "@phosphor-icons/react";
import {
  api,
  describeError,
  type EligibilityCheckRow,
  type EligibilityFacts,
  type EligibilityReport,
  type EligibilityStatus,
  type EligibilityVerdict,
} from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import {
  Badge,
  Button,
  EmptyState,
  ErrorNote,
  Gutter,
  Panel,
  PanelHead,
  Skeleton,
  Stat,
} from "@/components/ui/kit";
import { Field, FormError, Input, Select, Textarea } from "@/components/ui/form";

const STATUS_LABELS: Record<EligibilityStatus, string> = {
  eligible: "Pass",
  "not-eligible": "Blocked",
  unknown: "Unknown",
  note: "Note",
};

const VERDICT_LABELS: Record<EligibilityVerdict, string> = {
  eligible: "Looks eligible",
  "not-eligible": "Blocked by a stated rule",
  "needs-review": "Needs one more fact",
  "no-requirements": "No rules found",
};

function statusTone(status: EligibilityStatus): "solid" | "line" | "quiet" {
  if (status === "not-eligible") return "solid";
  if (status === "eligible") return "line";
  return "quiet";
}

function StatusIcon({ status }: { status: EligibilityStatus }) {
  if (status === "eligible") return <CheckCircle size={13} weight="bold" aria-hidden />;
  if (status === "not-eligible") return <XCircle size={13} weight="bold" aria-hidden />;
  if (status === "unknown") return <Question size={13} weight="bold" aria-hidden />;
  return <Info size={13} weight="bold" aria-hidden />;
}

function CheckRow({ row }: { row: EligibilityCheckRow }) {
  return (
    <li className="px-4 py-4">
      <div className="flex flex-wrap items-center gap-2">
        <Badge tone={statusTone(row.status)}>
          <StatusIcon status={row.status} />
          {STATUS_LABELS[row.status]}
        </Badge>
        <span className="text-[12.5px] text-ink">{row.label}</span>
      </div>
      <dl className="mt-3 grid gap-2 sm:grid-cols-2">
        <div>
          <dt className="gutter">Posting says</dt>
          <dd className="mt-1 text-[11.5px] leading-relaxed text-ink-2">{row.requirement}</dd>
        </div>
        <div>
          <dt className="gutter">Your fact</dt>
          <dd className="mt-1 text-[11.5px] leading-relaxed text-ink-2">
            {row.profile ?? "not supplied"}
          </dd>
        </div>
      </dl>
      <p className="mt-2 text-[11px] leading-relaxed text-ink-3">{row.detail}</p>
    </li>
  );
}

export function EligibilityPanel() {
  const profile = useResource(() => api.profile());
  const [text, setText] = useState("");
  const [year, setYear] = useState("");
  const [degree, setDegree] = useState("");
  const [branch, setBranch] = useState("");
  const [sponsorship, setSponsorship] = useState("");
  const [months, setMonths] = useState("");
  const [report, setReport] = useState<EligibilityReport | null>(null);
  const [checking, setChecking] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (year || !profile.data?.graduationYear) return;
    setYear(String(profile.data.graduationYear));
  }, [profile.data?.graduationYear, year]);

  const settings = useResource(() => api.settings());
  const [copilotBusy, setCopilotBusy] = useState(false);
  const [copilotError, setCopilotError] = useState<string | null>(null);

  async function askCopilot() {
    if (copilotBusy) return;
    if (!text.trim()) {
      setCopilotError("Paste the eligibility section first, then ask Copilot.");
      return;
    }
    setCopilotBusy(true);
    setCopilotError(null);
    try {
      const factsLine = [
        year ? `graduation year ${year}` : null,
        degree.trim() ? `degree ${degree.trim()}` : null,
        branch.trim() ? `branch ${branch.trim()}` : null,
        sponsorship === "" ? null : `needs sponsorship ${sponsorship}`,
        months ? `available ${months} months` : null,
      ]
        .filter(Boolean)
        .join(", ");
      const run = await api.runCopilot(
        [
          "Check my eligibility for this posting using the check_eligibility tool.",
          factsLine ? `My facts: ${factsLine}.` : "Use my stored profile facts where given.",
          "Quote each stated rule, say pass/blocked/unknown per rule, and end with one plain verdict line.",
          "\n--- posting text ---\n" + text.trim().slice(0, 4000),
        ].join(" "),
        [],
        true,
      );
      void run;
    } catch (cause) {
      setCopilotError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
      setCopilotBusy(false);
    }
  }

  async function check(event: React.FormEvent) {
    event.preventDefault();
    if (checking) return;
    if (!text.trim()) {
      setError("Paste the eligibility section of the posting first.");
      return;
    }
    const facts: EligibilityFacts = {
      graduationYear: year ? Number(year) : null,
      degree: degree.trim() || null,
      branch: branch.trim() || null,
      needsSponsorship: sponsorship === "" ? null : sponsorship === "yes",
      availableMonths: months ? Number(months) : null,
    };
    setChecking(true);
    setError(null);
    try {
      setReport(await api.eligibilityCheck({ text: text.trim(), facts }));
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setChecking(false);
    }
  }

  return (
    <section aria-label="Eligibility check" className="flex flex-col gap-4">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div className="min-w-0">
          <p className="gutter">Copilot · eligibility check</p>
          <h2 className="mt-2 text-[22px] font-semibold leading-[1.05] tracking-[-0.03em] text-ink">
            Read the rules before you apply
          </h2>
          <p className="mt-2 max-w-[62ch] text-[12px] leading-relaxed text-ink-2">
            Paste what the posting says about who can apply. The local check quotes each rule and the profile fact it compared; Copilot can re-check it with the same engine.
          </p>
        </div>
        <Stat
          value={report ? report.checks.length : "—"}
          label="rules read"
          hint="Only requirements the text states."
        />
      </div>

      <div className="grid gap-4 lg:grid-cols-12">
        <div className="flex min-w-0 flex-col gap-4 lg:col-span-7">
          <Panel>
            <PanelHead label="The posting" />
            <form onSubmit={check} className="flex flex-col gap-4 p-4">
              <Field
                label="Eligibility text"
                hint="Copy the “who can apply”, batch, degree, branch or work-authorization lines. The whole description works, but the fewer unrelated numbers it contains, the fewer false readings."
              >
                <Textarea
                  rows={8}
                  value={text}
                  onChange={(event) => setText(event.target.value)}
                  placeholder="Open to final-year students graduating in 2027. B.Tech / B.E. in CSE or IT. 6-month internship. Sponsorship is not available."
                />
              </Field>

              <div className="grid gap-3 sm:grid-cols-2">
                <Field label="Graduation year" hint="Prefilled from your profile when it has one.">
                  <Input
                    inputMode="numeric"
                    value={year}
                    onChange={(event) => setYear(event.target.value.replace(/\D/g, "").slice(0, 4))}
                    placeholder="2027"
                  />
                </Field>
                <Field label="Degree">
                  <Input
                    value={degree}
                    onChange={(event) => setDegree(event.target.value)}
                    placeholder="B.Tech"
                  />
                </Field>
                <Field label="Branch">
                  <Input
                    value={branch}
                    onChange={(event) => setBranch(event.target.value)}
                    placeholder="CSE"
                  />
                </Field>
                <Field label="Sponsorship">
                  <Select value={sponsorship} onChange={(event) => setSponsorship(event.target.value)}>
                    <option value="">Not answered</option>
                    <option value="no">I do not need sponsorship</option>
                    <option value="yes">I need sponsorship</option>
                  </Select>
                </Field>
                <Field label="Months available" hint="For an internship or co-op with a stated duration.">
                  <Input
                    inputMode="numeric"
                    value={months}
                    onChange={(event) => setMonths(event.target.value.replace(/\D/g, "").slice(0, 2))}
                    placeholder="6"
                  />
                </Field>
              </div>

              {profile.error ? (
                <p className="text-[11px] text-ink-3">
                  Your profile did not load, so the graduation year is blank. The check still works
                  with what you type here.
                </p>
              ) : null}
              {error ? <FormError>{error}</FormError> : null}

              <div className="flex items-center gap-3">
                <Button type="submit" variant="primary" disabled={checking}>
                  {checking ? "Reading…" : "Check this posting"}
                </Button>
                <Button
                  type="button"
                  variant="quiet"
                  onClick={() => void askCopilot()}
                  disabled={copilotBusy || !settings.data?.activeProviderId}
                >
                  {copilotBusy ? "Asking Copilot…" : "Ask Copilot to check"}
                </Button>
                <p className="text-[10.5px] leading-relaxed text-ink-3">
                  Nothing is saved. Run it again when the posting or your facts change.
                </p>
              </div>
            </form>
            {!settings.data?.activeProviderId && !settings.loading ? (
              <p className="mt-3 text-[11px] leading-relaxed text-ink-3">
                No AI provider is selected, so Copilot checking is off — the local check above still runs.
                Add one in Account settings → Providers to enable it.
              </p>
            ) : null}
            {copilotError ? <div className="mt-3"><FormError>{copilotError}</FormError></div> : null}
          </Panel>

          {checking ? (
            <Panel>
              <div className="p-4">
                <Skeleton className="h-24 w-full" />
              </div>
            </Panel>
          ) : report ? (
            <Panel>
              <PanelHead
                label="Result"
                action={
                  <Badge
                    tone={
                      report.verdict === "not-eligible"
                        ? "solid"
                        : report.verdict === "eligible"
                          ? "line"
                          : "quiet"
                    }
                  >
                    {VERDICT_LABELS[report.verdict]}
                  </Badge>
                }
              />
              <div className="grid grid-cols-2 gap-px border-b border-line bg-line sm:grid-cols-4">
                {[
                  ["Pass", report.eligible],
                  ["Blocked", report.notEligible],
                  ["Unknown", report.unknown],
                  ["Notes", report.notes],
                ].map(([label, value]) => (
                  <div key={label} className="bg-surface px-4 py-3">
                    <div className="mono-num text-[20px] leading-none text-ink">{value}</div>
                    <p className="mt-1.5 font-mono text-[9px] uppercase tracking-[0.14em] text-ink-3">
                      {label}
                    </p>
                  </div>
                ))}
              </div>
              {report.checks.length === 0 ? (
                <EmptyState
                  title="No eligibility rule was found."
                  body="The text contains no batch, degree, branch, duration or sponsorship rule this engine can quote. That is not a yes; read the posting."
                />
              ) : (
                <ul className="divide-y divide-line">
                  {report.checks.map((row) => (
                    <CheckRow key={`${row.code}-${row.requirement}`} row={row} />
                  ))}
                </ul>
              )}
            </Panel>
          ) : (
            <Panel>
              <EmptyState
                title="No check yet."
                body="Add the posting text and your facts, then run the check. The result explains which rule matched and which fact it used."
              />
            </Panel>
          )}
        </div>

        <div className="flex min-w-0 flex-col gap-4 lg:col-span-5">
          <Panel>
            <PanelHead label="How this reads" />
            <ol className="divide-y divide-line">
              {[
                ["Quotes the rule", "Every row shows the phrase the posting used, not a paraphrase."],
                ["Shows the fact", "Your year, degree, branch or availability is printed beside it."],
                ["Separates unknown", "A missing fact is not a pass. It asks for the one answer that would settle it."],
                ["Keeps notes out of the verdict", "An unpaid role is flagged, but it does not become an eligibility failure."],
              ].map(([title, body], index) => (
                <li key={title} className="flex gap-4 px-4 py-3">
                  <span className="mono-num text-[10px] text-ink-3">{String(index + 1).padStart(2, "0")}</span>
                  <div>
                    <p className="text-[12px] text-ink">{title}</p>
                    <p className="mt-1 text-[11px] leading-relaxed text-ink-2">{body}</p>
                  </div>
                </li>
              ))}
            </ol>
          </Panel>

          <Panel>
            <PanelHead label="Limits" />
            <div className="flex flex-col gap-3 p-4">
              <p className="text-[12px] leading-relaxed text-ink-2">
                This reads the text you paste. It does not apply, contact anyone, or decide your
                eligibility. Employers apply their own interpretation and local law.
              </p>
              <p className="text-[11px] leading-relaxed text-ink-3">
                Work authorization is the rule with the highest cost of being wrong. Confirm it with
                the recruiter before investing in the application.
              </p>
            </div>
          </Panel>

          <ErrorNote
            title="A check is not a rejection"
            detail="If a rule blocks you, the posting usually says why. That is the sentence worth asking the recruiter about, not a reason to guess."
          />

          <Gutter>
            The only authoritative source is the posting. This check is a reading aid, not a
            substitute for the words on the employer&apos;s page.
          </Gutter>
         </div>
      </div>
    </section>
  );
}