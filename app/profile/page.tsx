"use client";

import { useEffect, useState } from "react";
import Link from "next/link";
import { api, describeError, type Profile } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { Badge, Button, ErrorNote, Gutter, Panel, PanelHead, Skeleton } from "@/components/ui/kit";
import { Checkbox, Field, FormError, FormNotice, Input } from "@/components/ui/form";

/**
 * Profile → Basics: who you are and what you are aiming at.
 *
 * This is the same profile row the Targets page edits and relevance scoring
 * reads (`PATCH /profile`) — kept here as the first stop of the one-page
 * setup so a new login answers "who/where/what" before anything else.
 */
export default function ProfileBasicsPage() {
  const resource = useResource(() => api.profile());
  const [name, setName] = useState("");
  const [college, setCollege] = useState("");
  const [graduation, setGraduation] = useState("");
  const [roles, setRoles] = useState("");
  const [locations, setLocations] = useState("");
  const [remoteOk, setRemoteOk] = useState(true);
  const [timezone, setTimezone] = useState("Asia/Kolkata");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);

  useEffect(() => {
    const p: Profile | null | undefined = resource.data;
    if (!p) return;
    setName(p.name ?? "");
    setCollege(p.college ?? "");
    setGraduation(p.graduationYear ? String(p.graduationYear) : "");
    setRoles(p.targetRoles.join(", "));
    setLocations(p.targetLocations.join(", "));
    setRemoteOk(p.remoteOk);
    setTimezone(p.timezone ?? "Asia/Kolkata");
  }, [resource.data]);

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
    setNote(null);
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
      setNote("Saved. Scoring and eligibility checks now use these facts.");
      resource.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Profile · basics"
        title={
          <>
            Who you are,
            <br />
            what you aim at.
          </>
        }
        lede="Name, college, graduation year and timezone — plus the role and location targets that relevance scoring reads. Fill this first; every other section assumes it."
      />

      {resource.loading ? (
        <Skeleton className="h-64 w-full" />
      ) : resource.error ? (
        <ErrorNote
          title="Profile did not load"
          detail={describeError(resource.error)}
          action={<Button onClick={resource.reload}>Try again</Button>}
        />
      ) : (
        <Panel>
          <PanelHead
            label="Basics and targets"
            action={
              <Badge tone={resource.data?.name ? "solid" : "quiet"}>
                {resource.data?.name ? "started" : "empty"}
              </Badge>
            }
          />
          <form onSubmit={submit} className="flex flex-col gap-4 p-4 md:p-5">
            <div className="grid gap-3 sm:grid-cols-3">
              <Field label="Full name">
                <Input value={name} onChange={(event) => setName(event.target.value)} placeholder="Your name" />
              </Field>
              <Field label="College">
                <Input value={college} onChange={(event) => setCollege(event.target.value)} placeholder="College / university" />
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
                <Input value={timezone} onChange={(event) => setTimezone(event.target.value)} placeholder="Asia/Kolkata" />
              </Field>
            </div>
            <Checkbox
              checked={remoteOk}
              onChange={(event) => setRemoteOk(event.target.checked)}
              label="Remote roles count toward my targets."
            />
            {error ? <FormError>{error}</FormError> : null}
            {note ? <FormNotice>{note}</FormNotice> : null}
            <div className="flex flex-wrap items-center gap-2">
              <Button type="submit" variant="primary" disabled={busy}>
                {busy ? "Saving…" : "Save basics"}
              </Button>
              <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
                same profile row as Targets · writes once, reads everywhere
              </span>
            </div>
          </form>
        </Panel>
      )}

      <Gutter>
        Next: <Link href="/profile/contact" className="text-accent hover:underline">Contact &amp; links</Link> — email,
        phone, and the URLs recruiters actually open. The full Targets page (goals, companies) keeps
        living at <Link href="/targets" className="text-accent hover:underline">Targets</Link>.
      </Gutter>
    </div>
  );
}
