"use client";

import { useRef, useState } from "react";
import Link from "next/link";
import {
  ArrowSquareOut,
  FilePdf,
  GraduationCap,
  Plus,
  UploadSimple,
} from "@phosphor-icons/react";
import {
  api,
  describeError,
  type CollegeField,
  type CollegeRecord,
  type CollegeSubject,
  type CollegeSubjectInput,
} from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { Reveal, Stagger, StaggerItem } from "@/components/motion/primitives";
import { DeleteButton } from "@/components/ui/delete-button";
import { Field, FormError, FormNotice, Input } from "@/components/ui/form";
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

const FIELD_LABELS: Record<string, string> = {
  institution: "Institution",
  program: "Program",
  branch: "Branch / department",
  semester: "Semester",
  academic_year: "Academic year",
  roll_number: "Roll number",
  batch: "Batch",
  admission_type: "Admission type",
  class_division: "Class / division",
  attendance_overall: "Overall attendance",
  sgpa: "SGPA",
  cgpa: "CGPA",
  backlogs: "Backlogs",
  result: "Result",
};

const METHOD_LABELS: Record<string, string> = {
  "text-layer": "PDF text layer",
  ocr: "OCR",
  none: "not read",
};

function formatNumber(value: number | null, suffix = ""): string {
  if (value === null || !Number.isFinite(value)) return "not available";
  const rounded = Math.round(value * 100) / 100;
  return `${rounded}${suffix}`;
}

function fieldValue(fields: CollegeField[], name: string): string | null {
  return fields.find((field) => field.field === name)?.value ?? null;
}

function blankSubject(): CollegeSubject {
  return {
    id: crypto.randomUUID(),
    semester: null,
    code: null,
    name: null,
    attendance: null,
    internalMarks: null,
    externalMarks: null,
    totalMarks: null,
    maxMarks: null,
    grade: null,
    credits: null,
    evidence: null,
    extracted: null,
    corrected: true,
  };
}

function subjectInput(subject: CollegeSubject): CollegeSubjectInput {
  return {
    id: subject.id,
    semester: subject.semester,
    code: subject.code,
    name: subject.name,
    attendance: subject.attendance,
    internalMarks: subject.internalMarks,
    externalMarks: subject.externalMarks,
    totalMarks: subject.totalMarks,
    maxMarks: subject.maxMarks,
    grade: subject.grade,
    credits: subject.credits,
  };
}

function semesterGroups(subjects: CollegeSubject[]): [string, CollegeSubject[]][] {
  const groups = new Map<string, CollegeSubject[]>();
  for (const subject of subjects) {
    const label = subject.semester?.trim()
      ? `Semester ${subject.semester.trim()}`
      : "Semester not stated";
    const rows = groups.get(label) ?? [];
    rows.push(subject);
    groups.set(label, rows);
  }
  return [...groups.entries()];
}

function extractedSummary(subject: CollegeSubject): string {
  if (!subject.extracted) return "no parsed row";
  const bits = ["code", "name", "grade", "credits", "attendance", "totalMarks"]
    .map((key) => subject.extracted?.[key])
    .filter((value) => typeof value === "string" && value.length > 0);
  return bits.length > 0 ? bits.join(" · ") : "no parsed row";
}

function RecordCard({
  record,
  onSaved,
  onNotice,
}: {
  record: CollegeRecord;
  onSaved: () => void;
  onNotice: (message: string) => void;
}) {
  const [fields, setFields] = useState(record.fields);
  const [subjects, setSubjects] = useState(record.subjects);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  function editField(field: string, value: string) {
    setFields((current) =>
      current.map((row) =>
        row.field === field
          ? {
              ...row,
              value,
              corrected: value.trim() !== (row.extractedValue ?? ""),
            }
          : row,
      ),
    );
  }

  function editSubject(id: string, key: keyof CollegeSubject, value: string) {
    setSubjects((current) =>
      current.map((row) =>
        row.id === id ? { ...row, [key]: value, corrected: true } : row,
      ),
    );
  }

  async function save() {
    setBusy(true);
    setError(null);
    try {
      await api.updateCollegeRecord(record.id, {
        fields: fields.map((field) => ({ field: field.field, value: field.value })),
        subjects: subjects.map(subjectInput),
      });
      onNotice("College record saved.");
      onSaved();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  async function addToResume() {
    setBusy(true);
    setError(null);
    try {
      await api.addCollegeToResume(record.id);
      onNotice("Education entry added to the resume. It is not in any export until you build one.");
      onSaved();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  async function remove() {
    if (
      !window.confirm(
        `Delete the college record "${record.sourceTitle ?? "Untitled"}"? The workspace source file stays where it is.`,
      )
    ) {
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await api.deleteCollegeRecord(record.id);
      onNotice("College record deleted. The source file was left in Workspace.");
      onSaved();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  const groups = semesterGroups(subjects);
  const notRead = record.extractionMethod === "none";

  return (
    <Panel className="overflow-hidden">
      <div className="flex flex-wrap items-center gap-2 border-b border-line px-4 py-3">
        <Badge tone={notRead ? "quiet" : "line"}>
          {METHOD_LABELS[record.extractionMethod] ?? record.extractionMethod}
        </Badge>
        <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
          {record.rawTextChars.toLocaleString()} chars read
        </span>
        {record.resumeAdded ? <Badge tone="quiet">on resume</Badge> : null}
        <span className="ml-auto font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
          {new Date(record.createdAt).toLocaleDateString()}
        </span>
      </div>

      <div className="p-4 md:p-5">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div className="min-w-0">
            <h2 className="text-[18px] font-medium tracking-[-0.02em] text-ink">
              {fieldValue(fields, "institution") || record.sourceTitle || "College document"}
            </h2>
            <p className="mt-1 text-[11.5px] text-ink-2">
              {fieldValue(fields, "program") || "Program not available"}
              {fieldValue(fields, "branch") ? ` · ${fieldValue(fields, "branch")}` : ""}
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            {record.sourceDocId ? (
              <Link
                href={`/workspace?doc=${encodeURIComponent(record.sourceDocId)}`}
                className="inline-flex h-9 items-center gap-1.5 border border-line px-2.5 text-[10.5px] text-ink-2 transition-colors hover:border-accent hover:text-ink"
              >
                <FilePdf size={12} aria-hidden />
                Open source
                <ArrowSquareOut size={10} aria-hidden />
              </Link>
            ) : (
              <span className="text-[10.5px] text-ink-3">source removed from Workspace</span>
            )}
          </div>
        </div>

        {notRead ? (
          <p className="mt-4 border border-line px-3 py-2 text-[11.5px] leading-relaxed text-ink-2">
            {record.extractionNote || "no readable text layer found"}. The file is stored in
            Workspace; nothing was guessed from it. You can type the fields below.
          </p>
        ) : null}

        <div className="mt-5 grid gap-2 border-y border-line py-4 sm:grid-cols-2 lg:grid-cols-4">
          <Stat
            value={formatNumber(record.summary.attendancePercent, "%")}
            label="Attendance"
            hint={record.summary.attendanceSource ?? "not stated in the stored rows"}
          />
          <Stat
            value={record.summary.cgpa === null ? "not available" : formatNumber(record.summary.cgpa)}
            label="CGPA"
            hint={record.summary.cgpa === null ? "no CGPA field" : "from the stored field"}
          />
          <Stat
            value={record.summary.sgpa === null ? "not available" : formatNumber(record.summary.sgpa)}
            label="SGPA"
            hint={record.summary.sgpa === null ? "no SGPA field" : "from the stored field"}
          />
          <Stat
            value={
              record.summary.backlogCount === null
                ? "not available"
                : String(record.summary.backlogCount)
            }
            label="Backlogs"
            hint={record.summary.backlogSource ?? "no backlog field or subject rows"}
          />
        </div>
        <div className="mt-2 flex flex-wrap items-center gap-x-4 gap-y-1 font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">
          <span>credits earned: {formatNumber(record.summary.creditsEarned)}</span>
          <span>
            {record.summary.creditsSource ??
              "no subject rows with credits and a passing grade"}
          </span>
        </div>

        <div className="mt-6">
          <p className="gutter mb-3">Parsed fields · editable</p>
          <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
            {fields.map((field) => (
              <div key={field.field} className="min-w-0">
                <Field
                  label={FIELD_LABELS[field.field] ?? field.field}
                  hint={!field.value ? "not available" : undefined}
                >
                  <Input
                    value={field.value ?? ""}
                    onChange={(event) => editField(field.field, event.target.value)}
                    placeholder="not available"
                  />
                </Field>
                {field.corrected ? (
                  <p className="mt-1 font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
                    corrected · parsed: {field.extractedValue ?? "not found"}
                  </p>
                ) : null}
                {field.evidence ? (
                  <p className="mt-1 line-clamp-2 text-[10px] leading-relaxed text-ink-3">
                    From: {field.evidence}
                  </p>
                ) : null}
              </div>
            ))}
          </div>
        </div>

        <div className="mt-6">
          <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
            <p className="gutter">Subjects</p>
            <Button
              variant="quiet"
              onClick={() => setSubjects((current) => [...current, blankSubject()])}
              disabled={busy}
            >
              <Plus size={11} weight="bold" aria-hidden />
              Add subject
            </Button>
          </div>
          {subjects.length === 0 ? (
            <p className="border border-line px-3 py-3 text-[11.5px] text-ink-2">
              No subject rows were stated with a readable header. These are not zeroes; the
              document did not provide a table the parser could read.
            </p>
          ) : (
            <div className="flex flex-col gap-5">
              {groups.map(([semester, rows]) => (
                <div key={semester} className="min-w-0">
                  <p className="mb-2 font-mono text-[9.5px] uppercase tracking-[0.14em] text-ink-3">
                    {semester}
                  </p>
                  <div className="overflow-x-auto border border-line">
                    <table className="w-full min-w-[860px] border-collapse text-[11px]">
                      <thead>
                        <tr className="border-b border-line text-left font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
                          <th className="px-2 py-2">Code</th>
                          <th className="px-2 py-2">Subject</th>
                          <th className="px-2 py-2">Attendance</th>
                          <th className="px-2 py-2">Internal</th>
                          <th className="px-2 py-2">External</th>
                          <th className="px-2 py-2">Total</th>
                          <th className="px-2 py-2">Max</th>
                          <th className="px-2 py-2">Grade</th>
                          <th className="px-2 py-2">Credits</th>
                          <th className="px-2 py-2"> </th>
                        </tr>
                      </thead>
                      <tbody>
                        {rows.map((subject) => (
                          <tr key={subject.id} className="border-b border-line last:border-0 align-top">
                            <td className="px-1 py-1.5">
                              <Input
                                aria-label="Subject code"
                                className="h-8 min-w-20 px-1.5 text-[11px]"
                                value={subject.code ?? ""}
                                onChange={(event) =>
                                  editSubject(subject.id, "code", event.target.value)
                                }
                                placeholder="not available"
                              />
                            </td>
                            <td className="px-1 py-1.5">
                              <Input
                                aria-label="Subject name"
                                className="h-8 min-w-44 px-1.5 text-[11px]"
                                value={subject.name ?? ""}
                                onChange={(event) =>
                                  editSubject(subject.id, "name", event.target.value)
                                }
                                placeholder="not available"
                              />
                              {subject.corrected ? (
                                <p className="mt-1 max-w-52 text-[9px] leading-relaxed text-ink-3">
                                  corrected · parsed: {extractedSummary(subject)}
                                </p>
                              ) : null}
                              {subject.evidence ? (
                                <details className="mt-1 max-w-52">
                                  <summary className="cursor-pointer font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
                                    Source row
                                  </summary>
                                  <p className="mt-1 break-words font-mono text-[9px] leading-relaxed text-ink-3">
                                    {subject.evidence}
                                  </p>
                                </details>
                              ) : null}
                            </td>
                            {(
                              [
                                ["attendance", subject.attendance],
                                ["internalMarks", subject.internalMarks],
                                ["externalMarks", subject.externalMarks],
                                ["totalMarks", subject.totalMarks],
                                ["maxMarks", subject.maxMarks],
                                ["grade", subject.grade],
                                ["credits", subject.credits],
                              ] as [keyof CollegeSubject, string | null][]
                            ).map(([key, value]) => (
                              <td key={key} className="px-1 py-1.5">
                                <Input
                                  aria-label={key}
                                  className="h-8 min-w-16 px-1.5 text-[11px]"
                                  value={value ?? ""}
                                  onChange={(event) =>
                                    editSubject(subject.id, key, event.target.value)
                                  }
                                  placeholder="not available"
                                />
                              </td>
                            ))}
                            <td className="px-1 py-1.5 text-right">
                              <button
                                type="button"
                                onClick={() =>
                                  setSubjects((current) =>
                                    current.filter((row) => row.id !== subject.id),
                                  )
                                }
                                className="px-1 font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3 hover:text-ink"
                                aria-label={`Remove ${subject.name ?? "subject"}`}
                              >
                                remove
                              </button>
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>

        {error ? (
          <div className="mt-4">
            <FormError>{error}</FormError>
          </div>
        ) : null}
        <div className="mt-5 flex flex-wrap items-center gap-2 border-t border-line pt-4">
          <Button variant="primary" onClick={() => void save()} disabled={busy}>
            {busy ? "Saving…" : "Save edits"}
          </Button>
          <Button onClick={() => void addToResume()} disabled={busy}>
            {record.resumeAdded ? "Update resume education" : "Add to resume"}
          </Button>
          <DeleteButton
            label={`Delete ${record.sourceTitle ?? "college record"}`}
            onClick={() => void remove()}
            disabled={busy}
          />
          <span className="ml-auto font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
            resume copy happens only when you press the button
          </span>
        </div>
      </div>
    </Panel>
  );
}

export default function CollegePage() {
  const records = useResource(api.collegeRecords);
  const fileRef = useRef<HTMLInputElement>(null);
  const [file, setFile] = useState<File | null>(null);
  const [title, setTitle] = useState("");
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const all = records.data ?? [];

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
          ? "The file was stored, but no readable text layer was found. Nothing was guessed; you can type the fields."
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
        eyebrow="Academics · college"
        title={
          <>
            The transcript,
            <br />
            kept as evidence.
          </>
        }
        lede="Upload a marksheet or transcript. The server reads the text layer or runs OCR, stores the original in Workspace, and fills only the fields the document actually states. Everything is editable, and the parsed value stays beside any correction."
        aside={
          <div className="border-l border-line pl-6">
            <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
              {records.loading ? "—" : all.length}
            </div>
            <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
              records
            </p>
          </div>
        }
      />

      <Panel>
        <PanelHead label="Upload and extract" action={<GraduationCap size={16} aria-hidden />} />
        <form
          onSubmit={upload}
          className="grid gap-4 p-4 md:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_auto] md:items-end md:p-5"
        >
          <Field
            label="Transcript or marksheet"
            hint="PDF, PNG, JPEG or WebP · stored in Workspace · 12 MB cap"
          >
            <input
              ref={fileRef}
              type="file"
              accept=".pdf,.png,.jpg,.jpeg,.webp,application/pdf,image/png,image/jpeg,image/webp"
              onChange={(event) => setFile(event.target.files?.[0] ?? null)}
              className="block w-full border border-line bg-canvas px-2.5 py-2 text-[11.5px] text-ink file:mr-3 file:border-0 file:bg-transparent file:font-mono file:text-[10px] file:uppercase file:tracking-[0.1em] file:text-ink-2"
            />
          </Field>
          <Field label="Title" hint="Optional. Defaults to the filename.">
            <Input
              value={title}
              onChange={(event) => setTitle(event.target.value)}
              placeholder="Semester 4 marksheet"
            />
          </Field>
          <Button type="submit" variant="primary" disabled={busy || !file}>
            <UploadSimple size={12} weight="bold" aria-hidden />
            {busy ? "Reading…" : "Upload and extract"}
          </Button>
        </form>
        <div className="border-t border-line px-4 py-3 md:px-5">
          <p className="text-[10.5px] leading-relaxed text-ink-3">
            The file is stored as a Workspace document; the original bytes are never executed.
            If no text layer is readable and OCR finds nothing, the record says so instead of
            inventing values.
          </p>
        </div>
      </Panel>

      {note ? <FormNotice>{note}</FormNotice> : null}
      {error ? <FormError>{error}</FormError> : null}

      {records.error ? (
        <Panel>
          <ErrorNote
            title="College records did not load"
            detail={describeError(records.error)}
            action={<Button onClick={records.reload}>Try again</Button>}
          />
        </Panel>
      ) : records.loading ? (
        <div className="flex flex-col gap-4">
          <Skeleton className="h-40 w-full" />
          <Skeleton className="h-40 w-full" />
        </div>
      ) : all.length === 0 ? (
        <Panel>
          <EmptyState
            title="No college records yet."
            body="Upload a transcript above. The record starts from what the document says; an unreadable file is labelled as such rather than filled with guesses."
          />
        </Panel>
      ) : (
        <Stagger className="flex flex-col gap-4">
          {all.map((record) => (
            <StaggerItem key={`${record.id}-${record.updatedAt}`}>
              <RecordCard record={record} onNotice={setNote} onSaved={records.reload} />
            </StaggerItem>
          ))}
        </Stagger>
      )}

      {all.length > 0 ? (
        <Reveal>
          <Panel>
            <PanelHead label="Source documents" />
            <ul className="divide-y divide-line">
              {all.map((record) => (
                <li
                  key={record.id}
                  className="flex flex-wrap items-center gap-2 px-4 py-3 text-[11.5px]"
                >
                  <FilePdf size={13} aria-hidden />
                  <span className="min-w-0 flex-1 truncate text-ink">
                    {record.sourceTitle ?? "College document"}
                  </span>
                  <span className="font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
                    {METHOD_LABELS[record.extractionMethod] ?? record.extractionMethod} ·{" "}
                    {record.rawTextChars.toLocaleString()} chars
                  </span>
                  {record.sourceDocId ? (
                    <Link
                      href={`/workspace?doc=${encodeURIComponent(record.sourceDocId)}`}
                      className="inline-flex items-center gap-1 text-[10.5px] text-ink underline decoration-line-strong underline-offset-4 hover:decoration-accent"
                    >
                      Workspace reader
                      <ArrowSquareOut size={10} aria-hidden />
                    </Link>
                  ) : (
                    <span className="text-[10.5px] text-ink-3">source removed</span>
                  )}
                </li>
              ))}
            </ul>
          </Panel>
        </Reveal>
      ) : null}

      <Gutter>
        The Add to resume button copies the institution, program and any stated CGPA/SGPA into
        Education. It is never automatic, and it never invents a date or a mark.
      </Gutter>
    </div>
  );
}
