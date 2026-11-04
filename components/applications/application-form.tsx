"use client";

import { useState } from "react";
import { api, describeError, type Application } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { APPLICATION_STATUSES } from "@/lib/status";
import { Button, Panel, PanelHead } from "@/components/ui/kit";
import { Field, FormError, Input, Select, Textarea } from "@/components/ui/form";

export function ApplicationForm({
  opportunityId,
  defaultCompany = "",
  defaultRole = "",
  onCreated,
  onCancel,
}: {
  opportunityId?: string | null;
  defaultCompany?: string;
  defaultRole?: string;
  onCreated?: (application: Application) => void;
  onCancel?: () => void;
}) {
  const [company, setCompany] = useState(defaultCompany);
  const [role, setRole] = useState(defaultRole);
  const [status, setStatus] = useState("wishlist");
  const [appliedAt, setAppliedAt] = useState("");
  const [source, setSource] = useState("");
  const [resumeVariantId, setResumeVariantId] = useState("");
  const [nextStep, setNextStep] = useState("");
  const [nextStepAt, setNextStepAt] = useState("");
  const [notes, setNotes] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const variants = useResource(() => api.growthItems("resume_variant"));

  async function submit(event: React.FormEvent) {
    event.preventDefault();
    if (busy) return;
    if (!company.trim() || !role.trim()) {
      setError("A company and a role are required.");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const created = await api.createApplication({
        opportunityId: opportunityId || null,
        company: company.trim(),
        role: role.trim(),
        status,
        appliedAt: appliedAt || null,
        source: source.trim() || null,
        resumeVariantId: resumeVariantId || null,
        nextStep: nextStep.trim() || null,
        nextStepAt: nextStepAt || null,
        notes: notes.trim() || null,
        links: [],
      });
      onCreated?.(created);
      setNotes("");
      setNextStep("");
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Panel>
      <PanelHead
        label={opportunityId ? "Track this role" : "Track a role"}
        action={
          onCancel ? (
            <Button variant="quiet" onClick={onCancel}>
              Close
            </Button>
          ) : undefined
        }
      />
      <form onSubmit={submit} className="flex flex-col gap-4 p-4 md:p-5">
        {opportunityId ? (
          <p className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
            linked to the stored opportunity · no duplicate role is created
          </p>
        ) : null}
        <div className="grid gap-3 sm:grid-cols-2">
          <Field label="Company">
            <Input value={company} onChange={(event) => setCompany(event.target.value)} required />
          </Field>
          <Field label="Role">
            <Input value={role} onChange={(event) => setRole(event.target.value)} required />
          </Field>
        </div>
        <div className="grid gap-3 sm:grid-cols-2">
          <Field label="Source" hint="Where the lead came from. Left blank when unknown.">
            <Input value={source} onChange={(event) => setSource(event.target.value)} placeholder="Referral, careers page, event" />
          </Field>
          <Field label="Resume variant" hint={variants.error ? "Variant records are unavailable right now." : "Links this application to one growth record."}>
            <Select value={resumeVariantId} onChange={(event) => setResumeVariantId(event.target.value)}>
              <option value="">No variant linked</option>
              {(variants.data ?? []).map((variant) => (
                <option key={variant.id} value={variant.id}>{variant.title}</option>
              ))}
            </Select>
          </Field>
        </div>
        <div className="grid gap-3 sm:grid-cols-3">
          <Field label="Status">
            <Select value={status} onChange={(event) => setStatus(event.target.value)}>
              {APPLICATION_STATUSES.map((item) => (
                <option key={item.value} value={item.value}>
                  {item.label}
                </option>
              ))}
            </Select>
          </Field>
          <Field label="Applied on">
            <Input type="date" value={appliedAt} onChange={(event) => setAppliedAt(event.target.value)} />
          </Field>
          <Field label="Next step on">
            <Input type="date" value={nextStepAt} onChange={(event) => setNextStepAt(event.target.value)} />
          </Field>
        </div>
        <Field label="Next step">
          <Input
            value={nextStep}
            onChange={(event) => setNextStep(event.target.value)}
            placeholder="Follow up with the recruiter"
          />
        </Field>
        <Field label="Notes">
          <Textarea
            value={notes}
            onChange={(event) => setNotes(event.target.value)}
            placeholder="Anything worth remembering before the next conversation."
          />
        </Field>
        {error ? <FormError>{error}</FormError> : null}
        <div className="flex flex-wrap items-center gap-2">
          <Button type="submit" variant="primary" disabled={busy}>
            {busy ? "Saving…" : "Add to pipeline"}
          </Button>
          <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
            writes one application row
          </span>
        </div>
      </form>
    </Panel>
  );
}
