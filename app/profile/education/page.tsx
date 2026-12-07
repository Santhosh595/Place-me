"use client";

import { useRef, useState } from "react";
import Link from "next/link";
import { ArrowSquareOut, GraduationCap } from "@phosphor-icons/react";
import { api, describeError } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { Badge, Button, ButtonLink, EmptyState, ErrorNote, Gutter, Panel, PanelHead, Skeleton } from "@/components/ui/kit";
import { Field, FormError, FormNotice, Input } from "@/components/ui/form";

/**
 * Profile → Education: transcript upload (College extractor) + the degree
 * entry it feeds (Resume sections.education).
 *
 * Nothing new is parsed here: the file goes through the same
 * `extractCollegeRecord` the College page uses, the original lands in
 * Workspace, and only stated fields are filled. Manual degree entries are
 * added via Resume → Edit's education section, linked below.
 */
export default function ProfileEducationPage() {
  const records = useResource(() => api.collegeRecords());
  const resume = useResource(() => api.resumeProfile());
  const [file, setFile] = useState<File | null>(null);
  const [title, setTitle] = useState("");
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const fileRef = useRef<HTMLInputElement>(null);

  const all = records.data ?? [];
  const educationEntries = resume.data?.sections?.education ?? [];

  async function upload(event: React.FormEvent) {
    event.preventDefault();
    if (!file) {
      setError("Choose a PDF or image first.");
      return;
    }
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      const created = await api.extractCollegeRecord({ file, title });
      const empty = created.extractionMethod === "none";
      setNote(
        empty
          ? "The file was stored, but no readable text layer was found. Nothing was guessed; you can type the fields on the College page."
          : `Read ${created.rawTextChars.toLocaleString()} characters and found ${created.subjects.length} subject row(s).`,
      );
      setFile(null);
      setTitle("");
      if (fileRef.current) fileRef.current.value = "";
      records.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Profile · education"
        title={
          <>
            Your degree,
            <br />
            from the document.
          </>
        }
        lede="Upload a marksheet or transcript: the server reads the text layer (or runs OCR), stores the original in Workspace, and fills only the fields the document actually states. Parsed values stay beside your corrections."
        aside={
          <div className="border-l border-line pl-6">
            <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
              {records.loading ? "—" : all.length + educationEntries.length}
            </div>
            <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
              education records
            </p>
          </div>
        }
      />

      <Panel>
        <PanelHead label="Upload transcript or marksheet" action={<GraduationCap size={16} aria-hidden />} />
        <form
          onSubmit={upload}
          className="grid gap-4 p-4 md:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_auto] md:items-end md:p-5"
        >
          <Field label="Transcript or marksheet" hint="PDF, PNG, JPEG or WebP · stored in Workspace · 10 MB cap">
            <input
              ref={fileRef}
              type="file"
              accept=".pdf,.png,.jpg,.jpeg,.webp,application/pdf,image/png,image/jpeg,image/webp"
              onChange={(event) => setFile(event.target.files?.[0] ?? null)}
              className="w-full border border-line bg-canvas px-2.5 py-2 text-[12.5px] text-ink file:mr-3 file:border file:border-line file:bg-surface file:px-2 file:py-1 file:text-[11px] file:text-ink"
            />
          </Field>
          <Field label="Title" hint="Optional. Defaults to the filename.">
            <Input value={title} onChange={(event) => setTitle(event.target.value)} placeholder="B.Tech sem 6 marksheet" />
          </Field>
          <Button type="submit" variant="primary" disabled={busy || !file}>
            {busy ? "Reading…" : "Upload & read"}
          </Button>
        </form>
        {note ? <div className="px-4 pb-4 md:px-5"><FormNotice>{note}</FormNotice></div> : null}
        {error ? <div className="px-4 pb-4 md:px-5"><FormError>{error}</FormError></div> : null}
      </Panel>

      {records.loading ? (
        <Skeleton className="h-32 w-full" />
      ) : records.error ? (
        <ErrorNote title="Records did not load" detail={describeError(records.error)} action={<Button onClick={records.reload}>Try again</Button>} />
      ) : all.length === 0 && educationEntries.length === 0 ? (
        <EmptyState
          title="No education record yet"
          body="Upload a transcript above, or add your degree by hand in Resume → Edit (Education section). Imported marks stay private unless you opt them into an export."
        />
      ) : (
        <div className="grid gap-4 lg:grid-cols-2">
          <Panel>
            <PanelHead label="Source documents" action={<Badge tone="quiet">{all.length}</Badge>} />
            <div className="divide-y divide-line">
              {all.map((record) => (
                <div key={record.id} className="flex flex-wrap items-center gap-2 px-4 py-3">
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-[12.5px] text-ink">{record.sourceTitle ?? "College document"}</p>
                    <p className="mt-0.5 font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
                      {record.extractionMethod} · {record.subjects.length} subjects · {record.rawTextChars.toLocaleString()} chars
                    </p>
                  </div>
                  <Badge tone={record.resumeAdded ? "solid" : "quiet"}>{record.resumeAdded ? "on resume" : "not added"}</Badge>
                  <ButtonLink href="/college" variant="quiet">
                    Open <ArrowSquareOut size={11} aria-hidden />
                  </ButtonLink>
                </div>
              ))}
              {all.length === 0 ? (
                <p className="px-4 py-3 text-[12px] text-ink-3">No uploaded transcripts yet.</p>
              ) : null}
            </div>
          </Panel>

          <Panel>
            <PanelHead label="Degree entries" action={<Badge tone="quiet">{educationEntries.length}</Badge>} />
            <div className="divide-y divide-line">
              {educationEntries.map((entry) => (
                <div key={entry.id} className="px-4 py-3">
                  <p className="text-[12.5px] text-ink">{entry.title || "Untitled entry"}</p>
                  <p className="mt-0.5 truncate font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
                    {[entry.subtitle, entry.start, entry.ongoing ? "ongoing" : entry.end].filter(Boolean).join(" · ") || "details in Resume → Edit"}
                  </p>
                </div>
              ))}
              {educationEntries.length === 0 ? (
                <p className="px-4 py-3 text-[12px] text-ink-3">No manual education entries.</p>
              ) : null}
            </div>
            <div className="border-t border-line px-4 py-3">
              <ButtonLink href="/resume/edit" variant="quiet">
                Add or edit entries in Resume → Edit
              </ButtonLink>{" "}
              <ButtonLink href="/college" variant="quiet">
                Full college record
              </ButtonLink>
            </div>
          </Panel>
        </div>
      )}

      <Gutter>
        Next: <Link href="/profile/achievements" className="text-accent hover:underline">Achievements</Link> — hackathons,
        certificates, and wins, in one place.
      </Gutter>
    </div>
  );
}
