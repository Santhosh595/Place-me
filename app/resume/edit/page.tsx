"use client";

import { useEffect, useRef, useState } from "react";
import { FileArrowUp, Plus } from "@phosphor-icons/react";
import {
  api,
  describeError,
  type ProfileEntry,
  type ProfileUpload,
  type ResumeProfileDoc,
  type ResumeTemplateMeta,
} from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { useRouter } from "next/navigation";
import { PageHeader } from "@/components/page-header";
import { Badge, Button, ButtonLink, ErrorNote, Gutter, Panel, PanelHead, Skeleton } from "@/components/ui/kit";
import { Checkbox, Field, FormError, Input, Select, Textarea } from "@/components/ui/form";
import { DeleteButton } from "@/components/ui/delete-button";

const SECTIONS = [
  ["education", "Education"],
  ["experience", "Experience"],
  ["projects", "Projects"],
  ["achievements", "Achievements"],
  ["hackathons", "Hackathons"],
  ["certificates", "Certificates"],
  ["badges", "Badges"],
  ["skills", "Skills"],
] as const;

const MARKS = [
  ["none", "None"],
  ["percent", "Percent"],
  ["cgpa", "CGPA"],
  ["gpa", "GPA"],
] as const;

function blankEntry(): ProfileEntry {
  return {
    id: crypto.randomUUID(),
    title: "",
    subtitle: "",
    detail: "",
    start: "",
    end: "",
    ongoing: false,
    marks: "",
    marksKind: "none",
    uploadId: null,
    include: true,
  };
}

function EntryEditor({
  entry,
  uploads,
  onChange,
  onRemove,
}: {
  entry: ProfileEntry;
  uploads: ProfileUpload[];
  onChange: (next: ProfileEntry) => void;
  onRemove: () => void;
}) {
  const [open, setOpen] = useState(!entry.title);
  function set<K extends keyof ProfileEntry>(key: K, value: ProfileEntry[K]) {
    onChange({ ...entry, [key]: value });
  }
  return (
    <li className="border-t border-line first:border-t-0">
      <div className="flex flex-wrap items-center gap-2 px-4 py-2.5">
        <input
          type="checkbox"
          checked={entry.include}
          onChange={(event) => set("include", event.target.checked)}
          aria-label={`Include ${entry.title || "entry"} on the resume`}
          className="h-3.5 w-3.5 accent-[var(--accent)]"
        />
        <button type="button" onClick={() => setOpen((value) => !value)} className="min-w-0 flex-1 text-left">
          <span className="block truncate text-[12.5px] text-ink">{entry.title || "Untitled entry"}</span>
          <span className="mt-0.5 block truncate font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">
            {[entry.subtitle, entry.start, entry.ongoing ? "ongoing" : entry.end].filter(Boolean).join(" · ") || "no details yet"}
          </span>
        </button>
        {!entry.include ? <Badge tone="quiet">hidden</Badge> : null}
        <Button variant="quiet" onClick={() => setOpen((value) => !value)}>{open ? "Close" : "Edit"}</Button>
        <DeleteButton label={`Remove ${entry.title || "entry"}`} onClick={onRemove} />
      </div>
      {open ? (
        <div className="grid gap-3 border-t border-line bg-raise/20 px-4 py-3 sm:grid-cols-2">
          <Field label="Title" className="sm:col-span-2">
            <Input value={entry.title} onChange={(event) => set("title", event.target.value)} placeholder="B.Tech Computer Science / Project name / Certificate" />
          </Field>
          <Field label="Subtitle">
            <Input value={entry.subtitle} onChange={(event) => set("subtitle", event.target.value)} placeholder="College, company, issuer" />
          </Field>
          <Field label="Detail">
            <Input value={entry.detail} onChange={(event) => set("detail", event.target.value)} placeholder="One line about it" />
          </Field>
          <Field label="Start">
            <Input value={entry.start} onChange={(event) => set("start", event.target.value)} placeholder="2023 / May 2025" />
          </Field>
          <Field label="End">
            <Input value={entry.end} onChange={(event) => set("end", event.target.value)} placeholder="2027" disabled={entry.ongoing} />
          </Field>
          <div className="flex items-end">
            <Checkbox
              label="Ongoing — no end date yet"
              checked={entry.ongoing}
              onChange={(event) => set("ongoing", event.target.checked)}
            />
          </div>
          <Field label="Marks" hint="Hidden from exports unless marks are explicitly opted in.">
            <Input value={entry.marks} onChange={(event) => set("marks", event.target.value)} placeholder="8.7" />
          </Field>
          <Field label="Marks kind">
            <Select value={entry.marksKind} onChange={(event) => set("marksKind", event.target.value)}>
              {MARKS.map(([value, label]) => <option key={value} value={value}>{label}</option>)}
            </Select>
          </Field>
          <Field label="Attached file" hint="Optional certificate or proof." className="sm:col-span-2">
            <Select value={entry.uploadId ?? ""} onChange={(event) => set("uploadId", event.target.value || null)}>
              <option value="">No file</option>
              {uploads.map((upload) => (
                <option key={upload.id} value={upload.id}>
                  {upload.original_name ?? upload.originalName ?? upload.id}
                </option>
              ))}
            </Select>
          </Field>
        </div>
      ) : null}
    </li>
  );
}

/**
 * Template picker + live preview. The catalogue comes from the API
 * (`/resume/templates`, derived ATS-safety included) so the picker can
 * never drift from what the renderer ships. The preview iframe reads
 * `/resume/preview?template=<id>`; downloads carry the same id, and the
 * PDF/DOCX exports are canonical-layout (real text layer) regardless —
 * the template changes the preview/print style, not the parser surface.
 */
function TemplatePanel({
  selected,
  onSelect,
}: {
  selected: string;
  onSelect: (id: string) => void;
}) {
  const templates = useResource(() => api.resumeTemplates());
  const ats = useResource(() => api.resumeAts(selected));
  const list: ResumeTemplateMeta[] = templates.data ?? [];
  const active = list.find((t) => t.id === selected) ?? list.find((t) => t.id === "ats");

  return (
    <Panel>
      <PanelHead
        label={`Template${list.length ? ` · ${list.length} styles` : ""}`}
        action={
          active ? (
            <Badge tone={active.atsSafe ? "solid" : "line"}>
              {active.atsSafe ? "ATS-safe" : "human-read only"}
            </Badge>
          ) : null
        }
      />
      <div className="flex flex-col gap-4 p-4">
        <p className="text-[12px] leading-relaxed text-ink-2">
          Pick a style — the preview below re-renders instantly. PDF/DOCX downloads always
          use the safe canonical layout (real text layer for parsers); the template
          controls the preview and print styling.
        </p>
        {templates.loading ? (
          <Gutter>Loading templates…</Gutter>
        ) : templates.error ? (
          <FormError>{describeError(templates.error)}</FormError>
        ) : (
          <div className="grid grid-cols-2 gap-2 sm:grid-cols-3" role="radiogroup" aria-label="Resume template">
            {list.map((template) => {
              const isActive = template.id === selected;
              return (
                <button
                  key={template.id}
                  type="button"
                  role="radio"
                  aria-checked={isActive}
                  onClick={() => onSelect(template.id)}
                  className={`border px-3 py-2.5 text-left transition-colors ${
                    isActive
                      ? "border-accent bg-raise text-ink"
                      : "border-line text-ink-2 hover:border-line-strong hover:text-ink"
                  }`}
                >
                  <span className="flex items-center justify-between gap-2">
                    <span className="text-[12.5px] font-medium">{template.name}</span>
                    <Badge tone={template.atsSafe ? "solid" : "line"}>
                      {template.atsSafe ? "ATS" : "2-col"}
                    </Badge>
                  </span>
                  <span className="mt-1 block text-[11px] leading-snug text-ink-3">
                    {template.description}
                  </span>
                </button>
              );
            })}
          </div>
        )}

        {active ? (
          <div className="flex flex-col gap-3">
            <div className="flex flex-wrap items-center gap-2">
              <a
                className="inline-flex min-h-11 items-center border border-accent px-3.5 py-1.5 font-mono text-[11px] uppercase tracking-[0.12em] text-accent transition-colors hover:bg-raise sm:min-h-0"
                href={`/api/resume/export.pdf?template=${encodeURIComponent(active.id)}`}
              >
                Download PDF ({active.name})
              </a>
              <a
                className="inline-flex min-h-11 items-center border border-line px-3.5 py-1.5 font-mono text-[11px] uppercase tracking-[0.12em] text-ink-2 transition-colors hover:border-line-strong hover:text-ink sm:min-h-0"
                href={`/api/resume/export.docx?template=${encodeURIComponent(active.id)}`}
              >
                Download DOCX
              </a>
              <a
                className="inline-flex min-h-11 items-center border border-line px-3.5 py-1.5 font-mono text-[11px] uppercase tracking-[0.12em] text-ink-2 transition-colors hover:border-line-strong hover:text-ink sm:min-h-0"
                href={`/api/resume/preview?template=${encodeURIComponent(active.id)}`}
                target="_blank"
                rel="noreferrer"
              >
                Open preview full-screen
              </a>
            </div>

            {ats.data ? (
              <div className="border border-line p-3">
                <p className="font-mono text-[10px] uppercase tracking-[0.14em] text-ink-3">
                  ATS check — {ats.data.report.ok ? "clean" : `${ats.data.report.findings.length} finding(s)`}
                </p>
                {ats.data.report.findings.length > 0 ? (
                  <ul className="mt-2 flex flex-col gap-1">
                    {ats.data.report.findings.map((finding, i) => (
                      <li key={i} className="text-[11.5px] leading-relaxed text-ink-2">
                        <span className="font-mono text-[10px] uppercase">{finding.severity}:</span>{" "}
                        {finding.message}
                      </li>
                    ))}
                  </ul>
                ) : (
                  <p className="mt-1 text-[11.5px] text-ink-3">
                    This style renders a clean, parser-friendly document.
                  </p>
                )}
              </div>
            ) : null}

            <div className="overflow-hidden border border-line bg-white">
              <iframe
                key={active.id}
                title={`Resume preview — ${active.name}`}
                src={`/api/resume/preview?template=${encodeURIComponent(active.id)}`}
                className="h-[640px] w-full bg-white"
                sandbox=""
              />
            </div>
          </div>
        ) : null}
      </div>
    </Panel>
  );
}

export default function ResumeEditorPage() {
  const resume = useResource(() => api.resumeProfile());
  const uploads = useResource(() => api.profileUploads());
  const [templateId, setTemplateId] = useState<string>("ats");
  const [doc, setDoc] = useState<ResumeProfileDoc | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const fileRef = useRef<HTMLInputElement>(null);
  const [uploading, setUploading] = useState(false);

  useEffect(() => {
    if (resume.data) setDoc(structuredClone(resume.data));
  }, [resume.data]);

  const router = useRouter();
  const agentSettings = useResource(() => api.settings());
  const [copilotBusy, setCopilotBusy] = useState(false);
  const [copilotError, setCopilotError] = useState<string | null>(null);
  const [copilotPrompt, setCopilotPrompt] = useState("");

  async function askResumeCopilot() {
    if (copilotBusy) return;
    const instruction = copilotPrompt.trim();
    setCopilotBusy(true);
    setCopilotError(null);
    try {
      const run = await api.runCopilot(
        [
          "You are the Resume Copilot. First read my resume with get_resume, then help with this request.",
          instruction
            ? `Request: ${instruction}.`
            : "Summarise what is strong, what is missing or inconsistent, and propose concrete entry edits with propose_resume_edit (each pauses for my approval).",
          "Never invent entries, dates, employers or achievements. Quote entry ids when updating.",
        ].join(" "),
        [],
        true,
      );
      router.push(`/copilot?run=${encodeURIComponent(run.id)}`);
    } catch (cause) {
      setCopilotError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
      setCopilotBusy(false);
    }
  }

  async function save() {
    if (!doc) return;
    if (doc.contact.email && !doc.contact.email.includes("@")) {
      setError("The email does not look like an email address.");
      return;
    }
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const saved = await api.saveResumeProfile(doc);
      setDoc(structuredClone(saved));
      setNotice("Profile saved. The resume, preview and ATS check read this document immediately.");
      resume.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  function updateEntry(section: string, entry: ProfileEntry) {
    if (!doc) return;
    setDoc({
      ...doc,
      sections: {
        ...doc.sections,
        [section]: (doc.sections[section] ?? []).map((item) => (item.id === entry.id ? entry : item)),
      },
    });
  }

  function addEntry(section: string) {
    if (!doc) return;
    setDoc({
      ...doc,
      sections: { ...doc.sections, [section]: [...(doc.sections[section] ?? []), blankEntry()] },
    });
  }

  function removeEntry(section: string, id: string) {
    if (!doc) return;
    setDoc({
      ...doc,
      sections: {
        ...doc.sections,
        [section]: (doc.sections[section] ?? []).filter((item) => item.id !== id),
      },
    });
  }

  async function uploadFile(event: React.FormEvent) {
    event.preventDefault();
    const file = fileRef.current?.files?.[0];
    if (!file) {
      setError("Choose a file first.");
      return;
    }
    setUploading(true);
    setError(null);
    setNotice(null);
    try {
      await api.uploadProfileFile(file);
      if (fileRef.current) fileRef.current.value = "";
      uploads.reload();
      setNotice("File uploaded. Attach it to an entry above.");
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setUploading(false);
    }
  }

  async function removeUpload(upload: ProfileUpload) {
    if (!window.confirm(`Delete the uploaded file “${upload.original_name ?? upload.originalName ?? upload.id}”?`)) return;
    setError(null);
    try {
      await api.deleteProfileUpload(upload.id);
      uploads.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    }
  }

  const totalEntries = doc
    ? Object.values(doc.sections).reduce((sum, entries) => sum + entries.length, 0)
    : 0;

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Make · resume · source"
        title={
          <>
            The document
            <br />
            behind the document.
          </>
        }
        lede="Edit the one profile every resume view is generated from. Hidden entries stay stored but never reach an export; phone and marks stay private unless explicitly included."
        aside={
          <div className="flex items-end gap-8 border-l border-line pl-6">
            <div>
              <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">{totalEntries}</div>
              <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">entries</p>
            </div>
          </div>
        }
      />

      <div className="flex flex-wrap items-center gap-2">
        <Button onClick={() => void save()} variant="primary" disabled={busy || !doc}>
          {busy ? "Saving…" : "Save profile"}
        </Button>
        <ButtonLink href="/api/resume/export.pdf" variant="quiet">Download PDF</ButtonLink>
        <ButtonLink href="/api/resume/export.docx" variant="quiet">Download DOCX</ButtonLink>
        <ButtonLink href="/api/resume/export.txt" variant="quiet">Plain text</ButtonLink>
        {notice ? <span role="status" className="text-[11px] text-ink-2">{notice}</span> : null}
      </div>
      <TemplatePanel selected={templateId} onSelect={setTemplateId} />
      <Panel>
        <PanelHead label="Resume Copilot" action={<Badge tone="quiet">reads + proposes edits</Badge>} />
        <div className="flex flex-col gap-3 p-4">
          <p className="text-[12px] leading-relaxed text-ink-2">
            Copilot reads this document with <span className="font-mono text-[11px]">get_resume</span> and
            proposes entry changes with <span className="font-mono text-[11px]">propose_resume_edit</span> —
            each edit pauses for your approval in Copilot before anything is saved. Nothing is invented:
            entries, dates and achievements come only from what you have stored or tell it.
          </p>
          <Field label="What should Resume Copilot do?" hint="Leave blank for a full review summary with proposed fixes.">
            <Textarea
              rows={3}
              value={copilotPrompt}
              onChange={(event) => setCopilotPrompt(event.target.value)}
              placeholder="e.g. Tighten my experience bullets for a backend internship, and flag any missing dates."
            />
          </Field>
          {!agentSettings.data?.activeProviderId && !agentSettings.loading ? (
            <p className="text-[11px] leading-relaxed text-ink-3">
              No AI provider is selected, so Resume Copilot is off — editing below still works fully.
              Add one in Account settings → Providers to enable it.
            </p>
          ) : null}
          {copilotError ? <FormError>{copilotError}</FormError> : null}
          <div>
            <Button
              type="button"
              variant="primary"
              onClick={() => void askResumeCopilot()}
              disabled={copilotBusy || !agentSettings.data?.activeProviderId}
            >
              {copilotBusy ? "Asking Copilot…" : "Ask Resume Copilot"}
            </Button>
          </div>
        </div>
      </Panel>

      {error ? <FormError>{error}</FormError> : null}

      {resume.error ? (
        <ErrorNote title="The profile did not load" detail={describeError(resume.error)} action={<Button onClick={resume.reload}>Try again</Button>} />
      ) : resume.loading || !doc ? (
        <Skeleton className="h-72 w-full" />
      ) : (
        <div className="grid gap-4 lg:grid-cols-12">
          <div className="flex min-w-0 flex-col gap-4 lg:col-span-8">
            <Panel>
              <PanelHead label="Contact" />
              <div className="grid gap-3 p-4 sm:grid-cols-2">
                <Field label="Full name">
                  <Input value={doc.contact.name} onChange={(event) => setDoc({ ...doc, contact: { ...doc.contact, name: event.target.value } })} />
                </Field>
                <Field label="Email">
                  <Input type="email" value={doc.contact.email} onChange={(event) => setDoc({ ...doc, contact: { ...doc.contact, email: event.target.value } })} />
                </Field>
                <Field label="Phone" hint="Excluded from exports unless the checkbox below is on.">
                  <Input value={doc.contact.phone} onChange={(event) => setDoc({ ...doc, contact: { ...doc.contact, phone: event.target.value } })} />
                </Field>
                <div className="flex items-end">
                  <Checkbox
                    label="Include phone on the resume"
                    checked={doc.contact.phoneInclude}
                    onChange={(event) => setDoc({ ...doc, contact: { ...doc.contact, phoneInclude: event.target.checked } })}
                  />
                </div>
                <Field label="Links" hint="One URL per line." className="sm:col-span-2">
                  <Textarea
                    value={doc.contact.links.join("\n")}
                    onChange={(event) => setDoc({ ...doc, contact: { ...doc.contact, links: event.target.value.split("\n").map((line) => line.trim()).filter(Boolean) } })}
                    className="min-h-20 font-mono text-[11px]"
                    placeholder="https://github.com/you"
                  />
                </Field>
              </div>
            </Panel>

            <Panel>
              <PanelHead label="About" />
              <div className="p-4">
                <Field label="About paragraph">
                  <Textarea
                    value={doc.about}
                    onChange={(event) => setDoc({ ...doc, about: event.target.value })}
                    placeholder="Two or three sentences. This is the only free-text paragraph on the resume."
                    className="min-h-28"
                  />
                </Field>
              </div>
            </Panel>

            {SECTIONS.map(([id, label]) => {
              const entries = doc.sections[id] ?? [];
              return (
                <Panel key={id}>
                  <PanelHead
                    label={label}
                    action={
                      <Button variant="quiet" onClick={() => addEntry(id)}>
                        <Plus size={11} weight="bold" aria-hidden />
                        Add
                      </Button>
                    }
                  />
                  {entries.length === 0 ? (
                    <p className="px-4 py-4 text-[12px] text-ink-3">Nothing here. An empty section is omitted from the resume rather than printed as a heading.</p>
                  ) : (
                    <ul>
                      {entries.map((entry) => (
                        <EntryEditor
                          key={entry.id}
                          entry={entry}
                          uploads={uploads.data ?? []}
                          onChange={(next) => updateEntry(id, next)}
                          onRemove={() => removeEntry(id, entry.id)}
                        />
                      ))}
                    </ul>
                  )}
                </Panel>
              );
            })}
          </div>

          <div className="flex min-w-0 flex-col gap-4 lg:col-span-4">
            <Panel>
              <PanelHead label="Attachments" />
              <form onSubmit={uploadFile} className="flex flex-col gap-3 border-b border-line p-4">
                <Field label="Attach a file" hint="PDF, PNG or JPEG. Used as an attachment to an entry; never embedded in the resume.">
                  <input
                    ref={fileRef}
                    type="file"
                    className="block w-full border border-line bg-canvas px-2.5 py-2 text-[11.5px] text-ink-2 file:mr-3 file:border-0 file:bg-raise file:px-2 file:py-1 file:font-mono file:text-[10px] file:uppercase file:tracking-[0.1em] file:text-ink"
                  />
                </Field>
                <Button type="submit" disabled={uploading}>
                  <FileArrowUp size={12} weight="bold" aria-hidden />
                  {uploading ? "Uploading…" : "Upload file"}
                </Button>
              </form>
              {(uploads.data ?? []).length === 0 ? (
                <p className="px-4 py-4 text-[12px] text-ink-3">No files uploaded.</p>
              ) : (
                <ul className="divide-y divide-line">
                  {(uploads.data ?? []).map((upload) => (
                    <li key={upload.id} className="flex items-center gap-2 px-4 py-2.5">
                      <a
                        href={`/api/resume/profile/uploads/${encodeURIComponent(upload.id)}`}
                        target="_blank"
                        rel="noreferrer"
                        className="min-w-0 flex-1 truncate text-[12px] text-ink-2 underline decoration-line-strong underline-offset-4 hover:decoration-accent"
                      >
                        {upload.original_name ?? upload.originalName ?? upload.id}
                      </a>
                      <DeleteButton label="Delete upload" onClick={() => void removeUpload(upload)} />
                    </li>
                  ))}
                </ul>
              )}
            </Panel>

            <Panel>
              <PanelHead label="Privacy defaults" />
              <ul className="divide-y divide-line text-[11.5px] leading-relaxed text-ink-2">
                <li className="px-4 py-3">Phone is off unless you tick its include box.</li>
                <li className="px-4 py-3">Marks stay off exports unless the export asks for them.</li>
                <li className="px-4 py-3">Photo is stored but never placed on a resume in this build.</li>
                <li className="px-4 py-3">A hidden entry is stored and excluded, not deleted.</li>
              </ul>
            </Panel>

            <div className="flex flex-col items-start gap-2">
              <Badge tone="quiet">one document</Badge>
              <Gutter>Saving replaces the document whole. Every resume view rebuilds from it, so a preview can never disagree with an export.</Gutter>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
