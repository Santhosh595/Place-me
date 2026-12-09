"use client";

import Link from "next/link";
import { ArrowRight, GraduationCap } from "@phosphor-icons/react";
import { api, describeError } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { Button, ButtonLink, EmptyState, ErrorNote, Panel, PanelHead, Skeleton } from "@/components/ui/kit";

/**
 * Profile → Education: a summary, not a second College.
 *
 * One home per data type: transcript extraction and college records
 * live on the College page; the degree entry itself is edited in
 * Resume → Edit. This page only counts what exists and links there —
 * uploading here used to duplicate the College extractor.
 */
export default function ProfileEducationPage() {
  const records = useResource(() => api.collegeRecords());
  const resume = useResource(() => api.resumeProfile());

  const all = records.data ?? [];
  const educationEntries = resume.data?.sections?.education ?? [];

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Profile · education"
        title={
          <>
            Your education,
            <br />
            in its one home.
          </>
        }
        lede="Transcripts are read on the College page and the degree entry is edited in the Resume editor. This page counts both and links there — nothing is parsed or edited twice."
        aside={
          <div className="border-l border-line pl-6">
            <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
              {records.loading ? "—" : all.length}
            </div>
            <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">college records</p>
          </div>
        }
      />

      <Panel>
        <PanelHead label="College records" action={<GraduationCap size={16} aria-hidden />} />
        {records.error ? (
          <ErrorNote title="College records did not load" detail={describeError(records.error)} action={<Button onClick={records.reload}>Try again</Button>} />
        ) : records.loading ? (
          <div className="p-4"><Skeleton className="h-24 w-full" /></div>
        ) : all.length === 0 ? (
          <EmptyState
            title="No college records yet."
            body="Upload a marksheet or transcript on the College page. The server reads only the fields the document states, stores the original in Workspace, and keeps every parsed value beside your correction."
            action={<ButtonLink href="/college">Open College <ArrowRight size={12} aria-hidden /></ButtonLink>}
          />
        ) : (
          <div className="p-4">
            <ul className="divide-y divide-line">
              {all.map((record) => (
                <li key={record.id} className="flex flex-wrap items-center gap-3 py-3">
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-[13px] text-ink">{record.fields.find((f) => f.field === "institution")?.value || record.sourceTitle || "Untitled record"}</p>
                    <p className="mt-0.5 font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
                      {[record.fields.find((f) => f.field === "program")?.value, record.fields.find((f) => f.field === "qualification")?.value].filter(Boolean).join(" · ") || "details on College page"}
                    </p>
                  </div>
                  <Link href="/college" className="inline-flex items-center gap-1 text-[11.5px] text-accent underline underline-offset-4">
                    Edit on College <ArrowRight size={12} aria-hidden />
                  </Link>
                </li>
              ))}
            </ul>
          </div>
        )}
      </Panel>

      <Panel>
        <PanelHead label="Degree on resume" />
        <div className="p-4">
          <div className="mono-num text-[36px] leading-none text-ink">{resume.loading ? "—" : educationEntries.length}</div>
          <p className="mt-2 text-[12px] leading-relaxed text-ink-2">
            {educationEntries.length === 0
              ? "No education entry is on the resume yet. Add one in the Resume editor — the degree wording lives there, once."
              : "Education entries on the resume document. Edit the wording in the Resume editor."}
          </p>
          <p className="mt-3">
            <Link href="/resume/edit" className="inline-flex items-center gap-1 text-[11.5px] text-accent underline underline-offset-4">
              Open Resume editor <ArrowRight size={12} aria-hidden />
            </Link>
          </p>
        </div>
      </Panel>
    </div>
  );
}
