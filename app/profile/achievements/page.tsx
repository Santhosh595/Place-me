"use client";

import Link from "next/link";
import { ArrowRight, Trophy } from "@phosphor-icons/react";
import { api, describeError } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { Badge, Button, ButtonLink, EmptyState, ErrorNote, Gutter, Panel, PanelHead, Skeleton } from "@/components/ui/kit";
import { FormNotice } from "@/components/ui/form";
import { useState } from "react";

/**
 * Profile → Achievements: a summary, not a second editor.
 *
 * One home per data type: hackathons are created and edited on the
 * Hackathons page (full form, status/mode, outcome, highlights). This
 * page only counts what exists — resume sections and growth proof —
 * and links there. "Add to resume" stays here because it is a resume
 * action, and it stays explicit.
 */
export default function ProfileAchievementsPage() {
  const hackathons = useResource(() => api.hackathons());
  const resume = useResource(() => api.resumeProfile());
  const growth = useResource(() => api.growthItems());
  const [note, setNote] = useState<string | null>(null);
  const [resumeBusy, setResumeBusy] = useState<string | null>(null);

  async function addToResume(id: string) {
    setResumeBusy(id);
    setNote(null);
    try {
      await api.addHackathonToResume(id);
      hackathons.reload();
      setNote("Added to your resume document. Edit the wording in Resume → Edit.");
    } catch (cause) {
      setNote(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setResumeBusy(null);
    }
  }

  const items = hackathons.data?.items ?? [];
  const sections = resume.data?.sections ?? {};
  const certCount = (sections.certificates?.length ?? 0) + (sections.badges?.length ?? 0) + (sections.achievements?.length ?? 0);
  const bragCount = (growth.data ?? []).filter((g) => g.kind === "brag" || g.kind === "skill_evidence" || g.kind === "case_study").length;

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Profile · achievements"
        title={
          <>
            What you built,
            <br />
            what you won.
          </>
        }
        lede="Hackathons are recorded on the Hackathons page; certificates and badges live on the Resume; wins and proof live in Growth. This page counts them and links there — nothing is copied or edited twice."
        aside={
          <div className="border-l border-line pl-6">
            <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
              {hackathons.loading ? "—" : items.length}
            </div>
            <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">hackathons logged</p>
          </div>
        }
      />

      {note ? <FormNotice>{note}</FormNotice> : null}

      <Panel>
        <PanelHead label="Hackathons" action={<Trophy size={16} aria-hidden />} />
        {hackathons.error ? (
          <ErrorNote title="Hackathons did not load" detail={describeError(hackathons.error)} action={<Button onClick={hackathons.reload}>Try again</Button>} />
        ) : hackathons.loading ? (
          <div className="p-4"><Skeleton className="h-24 w-full" /></div>
        ) : items.length === 0 ? (
          <EmptyState
            title="No hackathons logged yet."
            body="Record one on the Hackathons page — name, dates, role, project, outcome and highlights — then add it to your resume from there or below."
            action={<ButtonLink href="/hackathons">Open Hackathons <ArrowRight size={12} aria-hidden /></ButtonLink>}
          />
        ) : (
          <div className="p-4">
            <ul className="divide-y divide-line">
              {items.map((item) => (
                <li key={item.id} className="flex flex-wrap items-center gap-3 py-3">
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-[13px] text-ink">{item.name}</p>
                    <p className="mt-0.5 font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
                      {item.status}{item.outcome ? ` · ${item.outcome}` : ""}
                    </p>
                  </div>
                  <Badge tone="quiet">{item.status}</Badge>
                  <Button variant="quiet" onClick={() => void addToResume(item.id)} disabled={resumeBusy === item.id}>
                    {resumeBusy === item.id ? "Adding…" : "Add to resume"}
                  </Button>
                </li>
              ))}
            </ul>
            <p className="mt-3">
              <Link href="/hackathons" className="inline-flex items-center gap-1 text-[11.5px] text-accent underline underline-offset-4">
                Edit on the Hackathons page <ArrowRight size={12} aria-hidden />
              </Link>
            </p>
          </div>
        )}
      </Panel>

      <div className="grid gap-4 md:grid-cols-2">
        <Panel>
          <PanelHead label="Resume proof" />
          <div className="p-4">
            <div className="mono-num text-[36px] leading-none text-ink">{resume.loading ? "—" : certCount}</div>
            <p className="mt-2 text-[12px] leading-relaxed text-ink-2">
              Certificates, badges and achievements already on the resume document. They are edited in Resume → Edit, the single editor.
            </p>
            <p className="mt-3">
              <Link href="/resume/edit" className="inline-flex items-center gap-1 text-[11.5px] text-accent underline underline-offset-4">
                Open Resume editor <ArrowRight size={12} aria-hidden />
              </Link>
            </p>
          </div>
        </Panel>
        <Panel>
          <PanelHead label="Growth proof" />
          <div className="p-4">
            <div className="mono-num text-[36px] leading-none text-ink">{growth.loading ? "—" : bragCount}</div>
            <p className="mt-2 text-[12px] leading-relaxed text-ink-2">
              Brags, skill evidence and case studies recorded in Growth. Add new proof there, where its forms live.
            </p>
            <p className="mt-3">
              <Link href="/growth" className="inline-flex items-center gap-1 text-[11.5px] text-accent underline underline-offset-4">
                Open Growth <ArrowRight size={12} aria-hidden />
              </Link>
            </p>
          </div>
        </Panel>
      </div>

      <Gutter>Nothing reaches your resume until you explicitly add it.</Gutter>
    </div>
  );
}
