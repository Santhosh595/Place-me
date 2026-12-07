"use client";

import Link from "next/link";
import { api, describeError } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { Badge, Button, ButtonLink, EmptyState, ErrorNote, Gutter, Panel, PanelHead, Skeleton } from "@/components/ui/kit";

/**
 * Profile → Experience & projects: the resume sections most students fill
 * last — internships, jobs, and projects — listed here with counts and
 * edited in the one resume editor (Resume → Edit).
 *
 * Deliberately not a second editor: entries written here and in Resume →
 * Edit are the same rows; two editors would drift.
 */
const SECTIONS = [
  { id: "experience", label: "Experience", hint: "Internships and jobs — title, organisation, dates, what you shipped." },
  { id: "projects", label: "Projects", hint: "Things you built — name, stack in the detail, link in the subtitle or detail." },
] as const;

export default function ProfileExperiencePage() {
  const resume = useResource(() => api.resumeProfile());
  const sections = resume.data?.sections ?? {};
  const total = SECTIONS.reduce((sum, s) => sum + (sections[s.id]?.length ?? 0), 0);

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Profile · experience & projects"
        title={
          <>
            Work and things
            <br />
            you built.
          </>
        }
        lede="Internships, jobs, and projects as resume entries — title, organisation, dates, and the detail that proves impact. Entries are edited in Resume → Edit, the single editor every export reads."
        aside={
          <div className="border-l border-line pl-6">
            <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
              {resume.loading ? "—" : total}
            </div>
            <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">entries</p>
          </div>
        }
      />

      {resume.loading ? (
        <Skeleton className="h-40 w-full" />
      ) : resume.error ? (
        <ErrorNote title="Resume document did not load" detail={describeError(resume.error)} action={<Button onClick={resume.reload}>Try again</Button>} />
      ) : total === 0 ? (
        <EmptyState
          title="No experience or projects yet"
          body="An internship, a freelance gig, a serious personal project — each becomes one entry with title, subtitle (organisation/stack), dates, marks if any, and an optional proof file."
          action={<ButtonLink href="/resume/edit" variant="primary">Add in Resume → Edit</ButtonLink>}
        />
      ) : (
        <div className="grid gap-4 lg:grid-cols-2">
          {SECTIONS.map((section) => {
            const entries = sections[section.id] ?? [];
            return (
              <Panel key={section.id}>
                <PanelHead label={section.label} action={<Badge tone="quiet">{entries.length}</Badge>} />
                <div className="space-y-3 p-4">
                  <p className="text-[12px] leading-relaxed text-ink-2">{section.hint}</p>
                  <div className="divide-y divide-line border-y border-line">
                    {entries.map((entry) => (
                      <div key={entry.id} className="py-2.5">
                        <p className="text-[12.5px] text-ink">{entry.title || "Untitled entry"}</p>
                        <p className="mt-0.5 truncate font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
                          {[entry.subtitle, entry.start, entry.ongoing ? "ongoing" : entry.end].filter(Boolean).join(" · ") || "details in Resume → Edit"}
                        </p>
                      </div>
                    ))}
                    {entries.length === 0 ? <p className="py-2.5 text-[12px] text-ink-3">Nothing here yet.</p> : null}
                  </div>
                  <ButtonLink href="/resume/edit" variant="outline">Add or edit in Resume → Edit</ButtonLink>
                </div>
              </Panel>
            );
          })}
        </div>
      )}

      <Gutter>
        Hackathons have their own richer record (repo, demo, team, outcome) under{" "}
        <Link href="/profile/achievements" className="text-accent hover:underline">Achievements</Link>. Next:{" "}
        <Link href="/profile/goals" className="text-accent hover:underline">Goals</Link>.
      </Gutter>
    </div>
  );
}
