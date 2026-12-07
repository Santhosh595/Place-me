"use client";

import { useState } from "react";
import Link from "next/link";
import { api, describeError } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { Badge, Button, ErrorNote, Gutter, Panel, PanelHead, Skeleton } from "@/components/ui/kit";
import { Field, FormError, FormNotice, Input, Select } from "@/components/ui/form";
import { DeleteButton } from "@/components/ui/delete-button";

/**
 * Profile → Goals: measurable targets and the companies worth aiming at.
 *
 * Same APIs as the Targets page (`/progress/goals`, `/companies`) — goals
 * feed the mission planner and streaks; companies feed relevance context.
 * Full target editing stays on Targets.
 */
const METRICS = [
  { value: "applications", label: "Applications sent" },
  { value: "leetcode_solves", label: "LeetCode solves" },
  { value: "github_commits", label: "GitHub commits" },
  { value: "manual", label: "Manual progress" },
];

export default function ProfileGoalsPage() {
  const goals = useResource(() => api.goals());
  const companies = useResource(() => api.companies());
  const [title, setTitle] = useState("");
  const [metric, setMetric] = useState("applications");
  const [target, setTarget] = useState("");
  const [periodStart, setPeriodStart] = useState("");
  const [periodEnd, setPeriodEnd] = useState("");
  const [companyName, setCompanyName] = useState("");
  const [companyWebsite, setCompanyWebsite] = useState("");
  const [tier, setTier] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);

  async function addGoal(event: React.FormEvent) {
    event.preventDefault();
    if (busy || !title.trim() || !target.trim()) return;
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      await api.createGoal({
        title: title.trim(),
        metric,
        target: Number(target),
        periodStart,
        periodEnd,
      });
      setTitle(""); setTarget(""); setPeriodStart(""); setPeriodEnd("");
      setNote("Goal saved. Progress is computed from real activity, never typed in.");
      goals.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  async function addCompany(event: React.FormEvent) {
    event.preventDefault();
    if (busy || !companyName.trim()) return;
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      await api.createCompany({ name: companyName.trim(), website: companyWebsite.trim() || null, tier: tier.trim() || null });
      setCompanyName(""); setCompanyWebsite(""); setTier("");
      setNote("Company saved to your targets.");
      companies.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  async function removeGoal(id: string) {
    try {
      await api.deleteGoal(id);
      goals.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    }
  }

  const goalList = goals.data ?? [];
  const companyList = companies.data ?? [];

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Profile · goals"
        title={
          <>
            What winning
            <br />
            looks like.
          </>
        }
        lede="Measurable goals with a period — applications sent, solves, commits — and the companies you actually want. Progress is computed from recorded activity, never typed in by hand."
        aside={
          <div className="border-l border-line pl-6">
            <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
              {goals.loading ? "—" : goalList.length}
            </div>
            <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">active goals</p>
          </div>
        }
      />

      {error ? <FormError>{error}</FormError> : null}
      {note ? <FormNotice>{note}</FormNotice> : null}

      <div className="grid gap-4 lg:grid-cols-2">
        <Panel>
          <PanelHead label="Add a goal" />
          <form onSubmit={addGoal} className="flex flex-col gap-4 p-4 md:p-5">
            <Field label="Goal">
              <Input value={title} onChange={(event) => setTitle(event.target.value)} placeholder="Land 3 interviews this month" required />
            </Field>
            <div className="grid gap-3 sm:grid-cols-2">
              <Field label="Metric">
                <Select value={metric} onChange={(event) => setMetric(event.target.value)}>
                  {METRICS.map((m) => <option key={m.value} value={m.value}>{m.label}</option>)}
                </Select>
              </Field>
              <Field label="Target">
                <Input type="number" min={1} value={target} onChange={(event) => setTarget(event.target.value)} placeholder="10" required />
              </Field>
              <Field label="Period starts">
                <Input type="date" value={periodStart} onChange={(event) => setPeriodStart(event.target.value)} />
              </Field>
              <Field label="Period ends">
                <Input type="date" value={periodEnd} onChange={(event) => setPeriodEnd(event.target.value)} />
              </Field>
            </div>
            <div><Button type="submit" variant="primary" disabled={busy}>{busy ? "Saving…" : "Add goal"}</Button></div>
          </form>
          <div className="divide-y divide-line border-t border-line">
            {goalList.map((goal) => (
              <div key={goal.id} className="flex flex-wrap items-center gap-2 px-4 py-3">
                <div className="min-w-0 flex-1">
                  <p className="truncate text-[12.5px] text-ink">{goal.title}</p>
                  <p className="mt-0.5 font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
                    {goal.progress}/{goal.target} · {goal.periodStart} → {goal.periodEnd}
                  </p>
                </div>
                <DeleteButton label={`Delete ${goal.title}`} onClick={() => void removeGoal(goal.id)} />
              </div>
            ))}
            {!goals.loading && goalList.length === 0 ? (
              <p className="px-4 py-3 text-[12px] text-ink-3">No goals yet. One measurable goal beats ten intentions.</p>
            ) : null}
            {goals.loading ? <div className="p-4"><Skeleton className="h-10 w-full" /></div> : null}
          </div>
        </Panel>

        <Panel>
          <PanelHead label="Target companies" action={<Badge tone="quiet">{companyList.length}</Badge>} />
          <form onSubmit={addCompany} className="flex flex-col gap-4 p-4 md:p-5">
            <Field label="Name">
              <Input value={companyName} onChange={(event) => setCompanyName(event.target.value)} placeholder="Acme Corp" required />
            </Field>
            <div className="grid gap-3 sm:grid-cols-2">
              <Field label="Website">
                <Input value={companyWebsite} onChange={(event) => setCompanyWebsite(event.target.value)} placeholder="https://acme.example" inputMode="url" />
              </Field>
              <Field label="Tier" hint="dream / target / safe — your words.">
                <Input value={tier} onChange={(event) => setTier(event.target.value)} placeholder="dream" />
              </Field>
            </div>
            <div><Button type="submit" variant="primary" disabled={busy}>{busy ? "Saving…" : "Add company"}</Button></div>
          </form>
          <div className="divide-y divide-line border-t border-line">
            {companyList.map((company) => (
              <div key={company.id} className="px-4 py-3">
                <p className="truncate text-[12.5px] text-ink">{company.name}</p>
                <p className="mt-0.5 truncate font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
                  {[company.tier, company.website, company.appliedCount > 0 ? `${company.appliedCount} applications` : null].filter(Boolean).join(" · ") || "saved target"}
                </p>
              </div>
            ))}
            {!companies.loading && companyList.length === 0 ? (
              <p className="px-4 py-3 text-[12px] text-ink-3">No target companies yet.</p>
            ) : null}
            {companies.loading ? <div className="p-4"><Skeleton className="h-10 w-full" /></div> : null}
          </div>
        </Panel>
      </div>

      {goals.error || companies.error ? (
        <ErrorNote title="Goals or companies did not load" detail={describeError((goals.error ?? companies.error) as Error)} />
      ) : null}

      <Gutter>
        Role/location targets live in <Link href="/profile" className="text-accent hover:underline">Basics</Link>; the full
        Targets page (profile facts, scoring inputs) stays at{" "}
        <Link href="/targets" className="text-accent hover:underline">Targets</Link>. You are set up —{" "}
        <Link href="/" className="text-accent hover:underline">back to Overview</Link>.
      </Gutter>
    </div>
  );
}
