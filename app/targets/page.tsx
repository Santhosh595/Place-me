"use client";

import { useState } from "react";
import { MapPin, PencilSimple, Plus, Target } from "@phosphor-icons/react";
import { DeleteButton } from "@/components/ui/delete-button";
import { api, describeError, type Company, type Profile } from "@/lib/api";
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
} from "@/components/ui/kit";
import { Checkbox, Field, FormError, FormNotice, Input, Select } from "@/components/ui/form";

function Chips({ items, empty }: { items: string[]; empty: string }) {
  if (items.length === 0) {
    return <p className="text-[12.5px] leading-relaxed text-ink-3">{empty}</p>;
  }
  return (
    <div className="flex flex-wrap gap-2">
      {items.map((item) => (
        <span
          key={item}
          className="border border-line-strong px-2.5 py-1 font-mono text-[10.5px] uppercase tracking-[0.1em] text-ink-2"
        >
          {item}
        </span>
      ))}
    </div>
  );
}

function TargetForm({
  profile,
  onSaved,
  onCancel,
}: {
  profile: Profile;
  onSaved: () => void;
  onCancel: () => void;
}) {
  const [name, setName] = useState(profile.name ?? "");
  const [college, setCollege] = useState(profile.college ?? "");
  const [graduation, setGraduation] = useState(
    profile.graduationYear ? String(profile.graduationYear) : "",
  );
  const [roles, setRoles] = useState(profile.targetRoles.join(", "));
  const [locations, setLocations] = useState(profile.targetLocations.join(", "));
  const [remoteOk, setRemoteOk] = useState(profile.remoteOk);
  const [timezone, setTimezone] = useState(profile.timezone ?? "UTC");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  function list(value: string): string[] {
    return [...new Set(value.split(",").map((item) => item.trim()).filter(Boolean))];
  }

  async function submit(event: React.FormEvent) {
    event.preventDefault();
    if (busy) return;
    if (!timezone.trim()) {
      setError("A timezone is required. Use an IANA name such as Asia/Kolkata.");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await api.patchProfile({
        name: name.trim(),
        college: college.trim(),
        targetRoles: list(roles),
        targetLocations: list(locations),
        remoteOk,
        timezone: timezone.trim(),
        graduationYear: graduation.trim() ? Number(graduation) : null,
      });
      onSaved();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Panel>
      <PanelHead label="Edit targets" action={<Button variant="quiet" onClick={onCancel}>Close</Button>} />
      <form onSubmit={submit} className="flex flex-col gap-4 p-4 md:p-5">
        <div className="grid gap-3 sm:grid-cols-3">
          <Field label="Name">
            <Input value={name} onChange={(event) => setName(event.target.value)} />
          </Field>
          <Field label="College">
            <Input value={college} onChange={(event) => setCollege(event.target.value)} />
          </Field>
          <Field label="Graduation year">
            <Input
              type="number"
              min={1950}
              max={2100}
              value={graduation}
              onChange={(event) => setGraduation(event.target.value)}
              placeholder="2027"
            />
          </Field>
        </div>
        <Field
          label="Role targets"
          hint="Comma separated. These titles drive relevance scoring; clearing the list means every role is equally unranked."
        >
          <Input
            value={roles}
            onChange={(event) => setRoles(event.target.value)}
            placeholder="Software Engineer Intern, Backend Engineer"
          />
        </Field>
        <div className="grid gap-3 sm:grid-cols-2">
          <Field label="Locations" hint="Comma separated cities or countries.">
            <Input
              value={locations}
              onChange={(event) => setLocations(event.target.value)}
              placeholder="Bengaluru, Remote"
            />
          </Field>
          <Field label="Timezone" hint="IANA name. Every stored date is read in this zone.">
            <Input
              value={timezone}
              onChange={(event) => setTimezone(event.target.value)}
              placeholder="Asia/Kolkata"
            />
          </Field>
        </div>
        <Checkbox
          checked={remoteOk}
          onChange={(event) => setRemoteOk(event.target.checked)}
          label="Remote roles count toward my targets."
        />
        {error ? <FormError>{error}</FormError> : null}
        <div className="flex flex-wrap items-center gap-2">
          <Button type="submit" variant="primary" disabled={busy}>
            {busy ? "Saving…" : "Save profile"}
          </Button>
          <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
            writes the profile row used by scoring
          </span>
        </div>
      </form>
    </Panel>
  );
}

const METRICS = [
  { value: "applications", label: "Applications sent" },
  { value: "leetcode_solves", label: "LeetCode solves" },
  { value: "github_commits", label: "GitHub commits" },
  { value: "manual", label: "Manual progress" },
];

function GoalForm({ onCreated, onCancel }: { onCreated: () => void; onCancel: () => void }) {
  const [title, setTitle] = useState("");
  const [metric, setMetric] = useState("applications");
  const [target, setTarget] = useState("10");
  const [start, setStart] = useState("");
  const [end, setEnd] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function submit(event: React.FormEvent) {
    event.preventDefault();
    if (busy) return;
    if (!title.trim() || !start || !end) {
      setError("A title, start date and end date are required.");
      return;
    }
    if (Number(target) <= 0) {
      setError("The target must be greater than zero.");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await api.createGoal({
        title: title.trim(),
        metric,
        target: Number(target),
        periodStart: start,
        periodEnd: end,
      });
      onCreated();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  return (
    <form onSubmit={submit} className="flex flex-col gap-3 border-b border-line p-4">
      <div className="grid gap-3 sm:grid-cols-2">
        <Field label="Goal">
          <Input value={title} onChange={(event) => setTitle(event.target.value)} placeholder="Send 20 applications this month" required />
        </Field>
        <Field label="Metric">
          <Select value={metric} onChange={(event) => setMetric(event.target.value)}>
            {METRICS.map((item) => (
              <option key={item.value} value={item.value}>{item.label}</option>
            ))}
          </Select>
        </Field>
      </div>
      <div className="grid gap-3 sm:grid-cols-3">
        <Field label="Target">
          <Input type="number" min={1} value={target} onChange={(event) => setTarget(event.target.value)} />
        </Field>
        <Field label="Period starts">
          <Input type="date" value={start} onChange={(event) => setStart(event.target.value)} />
        </Field>
        <Field label="Period ends">
          <Input type="date" value={end} onChange={(event) => setEnd(event.target.value)} />
        </Field>
      </div>
      {error ? <FormError>{error}</FormError> : null}
      <div className="flex flex-wrap gap-2">
        <Button type="submit" variant="primary" disabled={busy}>{busy ? "Creating…" : "Create goal"}</Button>
        <Button variant="quiet" onClick={onCancel}>Cancel</Button>
      </div>
    </form>
  );
}


const TIERS = ["dream", "target", "opportunistic", "unreviewed"];

function CompanyRow({ company, onChanged }: { company: Company; onChanged: () => void }) {
  const [editing, setEditing] = useState(false);
  const [website, setWebsite] = useState(company.website ?? "");
  const [notes, setNotes] = useState(company.notes ?? "");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function patch(change: { tier?: string; website?: string | null; notes?: string | null }) {
    setBusy(true);
    setError(null);
    try {
      await api.patchCompany(company.id, change);
      setEditing(false);
      onChanged();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  return (
    <li className="px-4 py-3">
      <div className="flex flex-wrap items-center gap-3">
        <div className="min-w-0 flex-1">
          <p className="truncate text-[13px] text-ink">{company.name}</p>
          <p className="mt-1 font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">
            {company.appliedCount} application{company.appliedCount === 1 ? "" : "s"}
            {company.website ? ` · ${company.website}` : ""}
          </p>
          {company.notes ? <p className="mt-1 text-[11.5px] leading-relaxed text-ink-2">{company.notes}</p> : null}
        </div>
        <Select
          value={company.tier ?? "unreviewed"}
          onChange={(event) => void patch({ tier: event.target.value })}
          disabled={busy}
          aria-label={`Tier for ${company.name}`}
          className="h-7 w-32 text-[10.5px]"
        >
          {TIERS.map((tier) => <option key={tier} value={tier}>{tier}</option>)}
        </Select>
        <Button variant="quiet" onClick={() => setEditing((open) => !open)} disabled={busy}>
          {editing ? "Close" : "Edit"}
        </Button>
      </div>
      {editing ? (
        <div className="mt-3 grid gap-3 border-t border-line pt-3 sm:grid-cols-2">
          <Field label="Website">
            <Input value={website} onChange={(event) => setWebsite(event.target.value)} placeholder="https://…" />
          </Field>
          <Field label="Notes">
            <Input value={notes} onChange={(event) => setNotes(event.target.value)} placeholder="Referral, timeline, contact" />
          </Field>
          <div className="sm:col-span-2">
            <Button variant="primary" onClick={() => void patch({ website: website.trim() || null, notes: notes.trim() || null })} disabled={busy}>
              {busy ? "Saving…" : "Save company"}
            </Button>
          </div>
        </div>
      ) : null}
      {error ? <p role="alert" className="mt-2 text-[11px] text-ink-2">{error}</p> : null}
    </li>
  );
}

function CompanyPanel() {
  const companies = useResource(() => api.companies());
  const [name, setName] = useState("");
  const [website, setWebsite] = useState("");
  const [tier, setTier] = useState("target");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  async function add(event: React.FormEvent) {
    event.preventDefault();
    if (!name.trim()) {
      setError("A company needs a name.");
      return;
    }
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      await api.createCompany({
        name: name.trim(),
        website: website.trim() || null,
        tier,
      });
      setNotice(`${name.trim()} added. Re-adding the same name updates it rather than duplicating.`);
      setName("");
      setWebsite("");
      companies.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Panel>
      <PanelHead label="Target companies" action={<span className="mono-num text-[10px] text-ink-3">{(companies.data ?? []).length}</span>} />
      <form onSubmit={add} className="grid gap-3 border-b border-line p-4 sm:grid-cols-[1.5fr_1.5fr_1fr_auto]">
        <Field label="Name">
          <Input value={name} onChange={(event) => setName(event.target.value)} placeholder="Stripe" />
        </Field>
        <Field label="Website">
          <Input value={website} onChange={(event) => setWebsite(event.target.value)} placeholder="https://…" />
        </Field>
        <Field label="Tier">
          <Select value={tier} onChange={(event) => setTier(event.target.value)}>
            {TIERS.map((item) => <option key={item} value={item}>{item}</option>)}
          </Select>
        </Field>
        <div className="flex items-end">
          <Button type="submit" variant="primary" disabled={busy}>{busy ? "Adding…" : "Add"}</Button>
        </div>
        {error ? <div className="sm:col-span-4"><FormError>{error}</FormError></div> : null}
        {notice ? <div className="sm:col-span-4"><FormNotice>{notice}</FormNotice></div> : null}
      </form>
      {companies.error ? (
        <ErrorNote title="Companies did not load" detail={describeError(companies.error)} action={<Button onClick={companies.reload}>Try again</Button>} />
      ) : companies.loading ? (
        <div className="p-4"><Skeleton className="h-16 w-full" /></div>
      ) : (companies.data ?? []).length === 0 ? (
        <EmptyState
          title="No target companies."
          body="Add the companies you are aiming at. The application count is derived from tracked applications, never typed in."
        />
      ) : (
        <ul className="divide-y divide-line">
          {(companies.data ?? []).map((company) => (
            <CompanyRow key={company.id} company={company} onChanged={companies.reload} />
          ))}
        </ul>
      )}
    </Panel>
  );
}

export default function TargetsPage() {
  const profile = useResource(() => api.profile());
  const data = profile.data;
  const [editing, setEditing] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  const goals = useResource(() => api.goals());
  const [addingGoal, setAddingGoal] = useState(false);
  const [goalBusy, setGoalBusy] = useState<string | null>(null);
  const [goalError, setGoalError] = useState<string | null>(null);

  async function removeGoal(id: string, title: string) {
    if (!window.confirm(`Delete the goal “${title}”?`)) return;
    setGoalBusy(id);
    setGoalError(null);
    try {
      await api.deleteGoal(id);
      goals.reload();
      setNote("Goal deleted.");
    } catch (cause) {
      setGoalError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setGoalBusy(null);
    }
  }

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="System · targets"
        title={
          <>
            What you are
            <br />
            aiming at.
          </>
        }
        lede="The inputs relevance scoring uses. When these are empty, the system says so instead of pretending a role is a match."
        aside={
          <div className="border-l border-line pl-6">
            <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
              {profile.loading ? "—" : data?.targetRoles.length ?? 0}
            </div>
            <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
              role targets
            </p>
          </div>
        }
      />

      {note ? (
        <p role="status" className="border border-line px-3 py-2 text-[11.5px] text-ink-2">
          {note}
        </p>
      ) : null}

      <div className="flex flex-wrap items-center justify-between gap-3">
        <p className="font-mono text-[10px] uppercase tracking-[0.12em] text-ink-3">
          {data?.targetRoles.length ? `${data.targetRoles.length} role targets · scoring is active` : "no role targets · scoring is unranked"}
        </p>
        <Button variant={editing ? "quiet" : "primary"} onClick={() => setEditing((open) => !open)}>
          <PencilSimple size={12} weight="bold" aria-hidden />
          {editing ? "Close editor" : "Edit targets"}
        </Button>
      </div>

      {editing && data ? (
        <TargetForm
          profile={data}
          onCancel={() => setEditing(false)}
          onSaved={() => {
            setEditing(false);
            setNote("Targets saved. New rankings use these values.");
            profile.reload();
          }}
        />
      ) : null}

      {profile.error ? (
        <Panel>
          <ErrorNote
            title="Targets did not load"
            detail={describeError(profile.error)}
            action={<Button onClick={profile.reload}>Try again</Button>}
          />
        </Panel>
      ) : profile.loading ? (
        <div className="grid gap-4 lg:grid-cols-2">
          <Skeleton className="h-48" />
          <Skeleton className="h-48" />
        </div>
      ) : (
        <div className="grid gap-4 lg:grid-cols-12">
          <Reveal className="min-w-0 lg:col-span-7">
            <Panel className="h-full">
              <PanelHead
                label="Role targets"
                action={
                  <Badge tone={(data?.targetRoles.length ?? 0) > 0 ? "solid" : "line"}>
                    {(data?.targetRoles.length ?? 0) > 0 ? "set" : "not set"}
                  </Badge>
                }
              />
              <div className="p-5">
                <div className="flex items-center gap-2 text-ink-3">
                  <Target size={15} aria-hidden />
                  <span className="gutter">Titles that count as a match</span>
                </div>
                <div className="mt-4">
                  <Chips
                    items={data?.targetRoles ?? []}
                    empty="No target roles are set, so relevance scoring has nothing to match against. Every role is equally unranked."
                  />
                </div>
              </div>
              <div className="border-t border-line p-5">
                <div className="flex items-center gap-2 text-ink-3">
                  <MapPin size={15} aria-hidden />
                  <span className="gutter">Places</span>
                </div>
                <div className="mt-4 flex flex-wrap items-center gap-3">
                  <Chips items={data?.targetLocations ?? []} empty="No locations set." />
                  {data?.remoteOk ? <Badge>remote ok</Badge> : null}
                </div>
              </div>
            </Panel>
          </Reveal>

          <Reveal delay={0.06} className="min-w-0 lg:col-span-5">
            <Panel className="h-full">
              <PanelHead label="Profile facts" />
              <dl className="divide-y divide-line">
                {[
                  ["Name", data?.name || "not set"],
                  ["College", data?.college || "not set"],
                  ["Graduation", data?.graduationYear ? String(data.graduationYear) : "not set"],
                  ["Timezone", data?.timezone || "—"],
                ].map(([label, value]) => (
                  <div key={label} className="flex items-baseline justify-between gap-4 px-4 py-3">
                    <dt className="text-[12px] text-ink-3">{label}</dt>
                    <dd className="truncate text-right text-[12.5px] text-ink-2">{value}</dd>
                  </div>
                ))}
              </dl>
              <div className="border-t border-line p-4">
                <p className="text-[11.5px] leading-relaxed text-ink-3">
                  These four facts come from the same profile row the API uses for scoring.
                  Edit the full set above; nothing is inferred from another page.
                </p>
              </div>
            </Panel>
          </Reveal>
        </div>
      )}

      <Reveal delay={0.1}>
        <Panel>
          <PanelHead
            label="Goals"
            action={
              <Button variant="quiet" onClick={() => setAddingGoal((open) => !open)}>
                <Plus size={11} weight="bold" aria-hidden />
                {addingGoal ? "Close" : "Add goal"}
              </Button>
            }
          />
          {goalError ? (
            <p role="alert" className="border-b border-line px-4 py-2.5 text-[11.5px] text-ink-2">{goalError}</p>
          ) : null}
          {addingGoal ? (
            <GoalForm
              onCancel={() => setAddingGoal(false)}
              onCreated={() => {
                setAddingGoal(false);
                setNote("Goal created.");
                goals.reload();
              }}
            />
          ) : null}
          {goals.error ? (
            <ErrorNote title="Goals did not load" detail={describeError(goals.error)} action={<Button onClick={goals.reload}>Try again</Button>} />
          ) : goals.loading ? (
            <div className="p-4"><Skeleton className="h-20 w-full" /></div>
          ) : (goals.data ?? []).length === 0 ? (
            <EmptyState
              title="No goals yet."
              body="A goal is a stored target over a real date range. Progress is recomputed from activity; it is never typed in."
              action={<Button onClick={() => setAddingGoal(true)}>Create a goal</Button>}
            />
          ) : (
            <ul className="divide-y divide-line">
              {(goals.data ?? []).map((goal) => {
                const percent = Math.max(0, Math.min(100, Math.round((goal.progress / Math.max(1, goal.target)) * 100)));
                return (
                  <li key={goal.id} className="flex flex-wrap items-center gap-3 px-4 py-3">
                    <div className="min-w-0 flex-1">
                      <p className="truncate text-[13px] text-ink">{goal.title}</p>
                      <p className="mt-0.5 font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">
                        {goal.metric.replace(/_/g, " ")} · {goal.progress} / {goal.target} · {goal.periodStart} → {goal.periodEnd}
                      </p>
                      <div className="mt-2 h-px w-full bg-line">
                        <div className="h-px bg-accent" style={{ width: `${Math.max(1, percent)}%` }} />
                      </div>
                    </div>
                    <span className="mono-num shrink-0 text-[11px] text-ink-2">{percent}%</span>
                    <DeleteButton
                      label={`Delete goal ${goal.title}`}
                      onClick={() => void removeGoal(goal.id, goal.title)}
                      disabled={goalBusy === goal.id}
                    />
                  </li>
                );
              })}
            </ul>
          )}
        </Panel>
      </Reveal>

      <Reveal delay={0.12}>
        <CompanyPanel />
      </Reveal>

      <Reveal delay={0.14}>
        <div className="flex flex-wrap items-center gap-2">
          <Gutter>
            Relevance is a ranking aid, never a decision. A missing target narrows nothing
            except the ordering.
          </Gutter>
        </div>
      </Reveal>
    </div>
  );
}
