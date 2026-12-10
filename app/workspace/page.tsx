"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowSquareOut,
  BookOpen,
  FileArrowUp,
  FileText,
  FolderSimple,
  Notebook,
  PencilSimple,
  Plus,
  Sparkle,
  X,
} from "@phosphor-icons/react";
import {
  api,
  describeError,
  type JdRequirement,
  type WorkspaceDoc,
  type WorkspaceFolder,
} from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { Reveal } from "@/components/motion/primitives";
import { DeleteButton } from "@/components/ui/delete-button";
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
import { Field, FormError, FormNotice, Input, Select, Textarea } from "@/components/ui/form";
import { cn } from "@/lib/utils";

const KINDS = ["resume", "cover-letter", "transcript", "certificate", "project", "offer", "other"];

const SKILLS = [
  { id: "summarise", label: "Summarise", prompt: "Summarise this document in five short bullets. Keep names, dates and numbers exact." },
  { id: "explain", label: "Explain", prompt: "Explain this document in plain language for a student. Flag anything ambiguous or missing." },
  { id: "keypoints", label: "Key points", prompt: "Extract the decisions, deadlines, requirements and action items. Use a compact checklist." },
  { id: "quiz", label: "Quiz me", prompt: "Create six study questions from this document, then put the answers in a separate section." },
  { id: "improve", label: "Improve it", prompt: "Review this document for clarity and evidence. Suggest concrete edits but do not change any facts." },
  { id: "gaps", label: "Find gaps", prompt: "List what this document does not establish that a reader would reasonably expect. Do not invent content." },
];

function bytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / (1024 * 1024)).toFixed(1)} MB`;
}

function extension(doc: WorkspaceDoc): string {
  return doc.file_ext.toLowerCase();
}

function editable(doc: WorkspaceDoc): boolean {
  return ["md", "txt"].includes(extension(doc));
}

function DocTreeRow({
  doc,
  active,
  onSelect,
}: {
  doc: WorkspaceDoc;
  active: boolean;
  onSelect: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onSelect}
      aria-pressed={active}
      className={cn(
        "flex w-full items-start gap-2.5 border-l px-3 py-2 text-left transition-colors",
        active
          ? "border-accent bg-raise text-ink"
          : "border-transparent text-ink-2 hover:bg-raise/50 hover:text-ink",
      )}
    >
      <FileText size={13} className="mt-0.5 shrink-0 text-ink-3" aria-hidden />
      <span className="min-w-0 flex-1">
        <span className="block truncate text-[11.5px]">{doc.title}</span>
        <span className="mt-0.5 block font-mono text-[8.5px] uppercase tracking-[0.08em] text-ink-3">
          {doc.doc_kind} · {doc.extracted_text === null ? "not read" : "readable"}
        </span>
      </span>
    </button>
  );
}

function Reader({
  doc,
  folders,
  onChanged,
  onDeleted,
}: {
  doc: WorkspaceDoc;
  folders: WorkspaceFolder[];
  onChanged: () => void;
  onDeleted: () => void;
}) {
  const [editing, setEditing] = useState(false);
  const [viewingBody, setViewingBody] = useState(false);
  const [title, setTitle] = useState(doc.title);
  const [organization, setOrganization] = useState(doc.organization ?? "");
  const [folderId, setFolderId] = useState(doc.folder_id ?? "");
  const [ready, setReady] = useState(doc.ready);
  const [text, setText] = useState(doc.extracted_text ?? "");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);

  useEffect(() => {
    setEditing(false);
    setViewingBody(false);
    setTitle(doc.title);
    setOrganization(doc.organization ?? "");
    setFolderId(doc.folder_id ?? "");
    setReady(doc.ready);
    setText(doc.extracted_text ?? "");
    setError(null);
    setNote(null);
  }, [doc]);

  async function save() {
    if (!title.trim()) {
      setError("A document needs a title.");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await api.patchWorkspaceDoc(doc.id, {
        title: title.trim(),
        organization: organization.trim() || null,
        folderId: folderId || null,
        ready,
      });
      if (editable(doc)) await api.patchTextDoc(doc.id, text);
      setEditing(false);
      setNote("Saved.");
      onChanged();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  async function remove() {
    if (!window.confirm(`Delete “${doc.title}”? The stored file is removed too.`)) return;
    setBusy(true);
    setError(null);
    try {
      await api.deleteWorkspaceDoc(doc.id);
      onDeleted();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
      setBusy(false);
    }
  }

  const ext = extension(doc);
  const isPdf = ext === "pdf";
  const isImage = ["png", "jpg", "jpeg", "webp"].includes(ext);
  const fileUrl = api.workspaceFileUrl(doc.id);

  return (
    <Panel className="flex min-h-[620px] flex-col">
      <PanelHead
        label="Reader"
        action={
          <div className="flex items-center gap-1.5">
            <Badge tone="quiet">{doc.doc_kind}</Badge>
            <a
              href={fileUrl}
              target="_blank"
              rel="noreferrer"
              className="grid h-7 w-7 place-items-center border border-line text-ink-3 transition-colors hover:border-accent hover:text-ink"
              aria-label={`Open ${doc.title} in a new tab`}
            >
              <ArrowSquareOut size={11} weight="bold" />
            </a>
          </div>
        }
      />
      <div className="flex flex-wrap items-start justify-between gap-3 border-b border-line px-4 py-3">
        <div className="min-w-0">
          <h2 className="truncate text-[18px] font-semibold tracking-[-0.03em] text-ink">{doc.title}</h2>
          <p className="mt-1 font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
            {folders.find((folder) => folder.id === doc.folder_id)?.name ?? "Top level"} · {bytes(doc.bytes)} ·{" "}
            {doc.extracted_text === null ? "not examined" : `${doc.extracted_len} chars`}
          </p>
        </div>
        <div className="flex items-center gap-1.5">
          <Button variant="quiet" onClick={() => setViewingBody((value) => !value)} aria-expanded={viewingBody || editing}>
            {viewingBody || editing ? <X size={11} weight="bold" /> : <BookOpen size={11} weight="bold" />}
            {viewingBody || editing ? "Hide body" : "View body"}
          </Button>
          <Button variant="quiet" onClick={() => setEditing((value) => !value)}>
            {editing ? <X size={11} weight="bold" /> : <PencilSimple size={11} weight="bold" />}
            {editing ? "Cancel" : "Edit"}
          </Button>
          <DeleteButton label={`Delete ${doc.title}`} onClick={() => void remove()} disabled={busy} />
        </div>
      </div>

      {editing ? (
        <div className="flex flex-col gap-3 border-b border-line p-4">
          <div className="grid gap-3 sm:grid-cols-2">
            <Field label="Title">
              <Input value={title} onChange={(event) => setTitle(event.target.value)} />
            </Field>
            <Field label="Organization">
              <Input value={organization} onChange={(event) => setOrganization(event.target.value)} />
            </Field>
            <Field label="Folder">
              <Select value={folderId} onChange={(event) => setFolderId(event.target.value)}>
                <option value="">Top level</option>
                {folders.map((folder) => <option key={folder.id} value={folder.id}>{folder.name}</option>)}
              </Select>
            </Field>
            <label className="flex items-end gap-2 pb-2 text-[11.5px] text-ink-2">
              <input type="checkbox" checked={ready} onChange={(event) => setReady(event.target.checked)} className="h-3.5 w-3.5 accent-[var(--accent)]" />
              Use as evidence
            </label>
          </div>
          {editable(doc) ? (
            <Field label="Document body" hint="Markdown or plain text. This is the searchable text and what the copilot reads.">
              <Textarea value={text} onChange={(event) => setText(event.target.value)} className="min-h-72 font-mono text-[11.5px] leading-relaxed" />
            </Field>
          ) : (
            <p className="border border-line px-3 py-2 text-[10.5px] leading-relaxed text-ink-3">
              The original {ext.toUpperCase() || "binary"} file is read-only. Only markdown and text notes can be edited, so the stored original is never overwritten.
            </p>
          )}
          {note ? <FormNotice>{note}</FormNotice> : null}
          {error ? <FormError>{error}</FormError> : null}
          <div className="flex gap-2">
            <Button variant="primary" onClick={() => void save()} disabled={busy}>{busy ? "Saving…" : "Save document"}</Button>
            <Button variant="quiet" onClick={() => setEditing(false)}>Close editor</Button>
          </div>
        </div>
      ) : error ? (
        <div className="border-b border-line p-3"><FormError>{error}</FormError></div>
      ) : null}

      <div className="flex-1 overflow-hidden">
        {!viewingBody && !editing ? (
          <div className="px-4 py-8">
            <EmptyState
              title="Body hidden."
              body="Metadata only. Use View body when you need to read or inspect this file; nothing is loaded until then."
            />
          </div>
        ) : isPdf ? (
          <iframe src={fileUrl} title={doc.title} className="h-[560px] w-full bg-white" />
        ) : isImage ? (
          <div className="grid min-h-[420px] place-items-center bg-canvas-2 p-4">
            {/* eslint-disable-next-line @next/next/no-img-element */}
            <img src={fileUrl} alt={doc.title} className="max-h-[520px] max-w-full object-contain" />
          </div>
        ) : doc.extracted_text !== null ? (
          <div className="max-h-[560px] overflow-y-auto p-5">
            <pre className="whitespace-pre-wrap break-words font-sans text-[12.5px] leading-[1.75] text-ink-2">{doc.extracted_text}</pre>
          </div>
        ) : (
          <div className="flex flex-col items-start gap-3 px-5 py-12">
            <BookOpen size={22} className="text-ink-3" aria-hidden />
            <p className="text-[15px] text-ink">Stored, but not examined.</p>
            <p className="max-w-[58ch] text-[12.5px] leading-relaxed text-ink-2">
              This file has no extracted text layer, so the reader cannot display its contents and the copilot will not pretend to know them. Download the original or upload a readable copy.
            </p>
            <a href={fileUrl} target="_blank" rel="noreferrer" className="inline-flex h-8 items-center gap-1.5 border border-line-strong px-3 font-mono text-[10px] uppercase tracking-[0.12em] text-ink hover:border-accent">
              Open original <ArrowSquareOut size={11} weight="bold" />
            </a>
          </div>
        )}
      </div>
    </Panel>
  );
}

function FileCopilot({ doc }: { doc: WorkspaceDoc | null }) {
  const [skill, setSkill] = useState(SKILLS[0]);
  const [question, setQuestion] = useState("");
  const [busy, setBusy] = useState(false);
  const [answer, setAnswer] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setAnswer(null);
    setError(null);
    setQuestion("");
  }, [doc?.id, skill.id]);

  async function run(event: React.FormEvent) {
    event.preventDefault();
    if (!doc || busy) return;
    if (!doc.extracted_text) {
      setError("This file has no readable text. The copilot will not guess at contents it cannot see.");
      return;
    }
    if (!question.trim() && skill.id !== "summarise") {
      setError("Ask a question or choose a skill.");
      return;
    }
    setBusy(true);
    setError(null);
    setAnswer(null);
    try {
      const prompt = `You are reviewing one workspace file titled "${doc.title}". Use only the file text below and say when something is not established by it. Do not change any stored data.\n\nSKILL: ${skill.label}\n${skill.prompt}\n\nQUESTION FROM THE STUDENT:\n${question.trim() || "(none — apply the skill)"}\n\nFILE TEXT:\n${doc.extracted_text.slice(0, 14000)}`;
      const run = await api.runCopilot(prompt, [], false);
      if (run.output?.content) setAnswer(run.output.content);
      else setError(run.error ?? "The run finished without an answer. If it is waiting for approval, open Copilot to review it.");
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Panel className="sticky top-20">
      <PanelHead
        label="File copilot"
        action={
          <span className="copilot-orb" aria-hidden>
            <Sparkle size={13} weight="fill" />
          </span>
        }
      />
      <div className="flex flex-col gap-3 p-4">
        <p className="text-[11px] leading-relaxed text-ink-2">
          Reads the file selected in the reader. It never edits the file, and a file with no text layer is refused rather than guessed at.
        </p>
        <div className="flex flex-wrap gap-1">
          {SKILLS.map((item) => (
            <button
              key={item.id}
              type="button"
              onClick={() => setSkill(item)}
              aria-pressed={skill.id === item.id}
              className={cn(
                "border px-2 py-1 font-mono text-[8.5px] uppercase tracking-[0.08em] transition-colors pointer-coarse:min-h-10 pointer-coarse:px-3",
                skill.id === item.id ? "border-accent bg-accent text-accent-ink" : "border-line text-ink-3 hover:border-line-strong hover:text-ink",
              )}
            >
              {item.label}
            </button>
          ))}
        </div>
        <form onSubmit={run} className="flex flex-col gap-2">
          <Field label="Ask about this file">
            <Textarea
              value={question}
              onChange={(event) => setQuestion(event.target.value)}
              placeholder={doc ? `e.g. what should I revise in ${doc.title}?` : "Open a file first"}
              className="min-h-20 text-[11.5px]"
            />
          </Field>
          {error ? <FormError>{error}</FormError> : null}
          <Button type="submit" variant="primary" disabled={busy || !doc || !doc.extracted_text}>
            <Sparkle size={11} weight="fill" aria-hidden />
            {busy ? "Reading file…" : `Run ${skill.label.toLowerCase()}`}
          </Button>
        </form>
        {answer ? (
          <div className="max-h-80 overflow-y-auto border-t border-line pt-3">
            <p className="gutter mb-2">Answer</p>
            <p className="whitespace-pre-wrap text-[11.5px] leading-relaxed text-ink-2">{answer}</p>
          </div>
        ) : null}
        {!doc ? <p className="text-[10.5px] text-ink-3">Select a document to give the copilot something to read.</p> : null}
      </div>
    </Panel>
  );
}

export default function WorkspacePage() {
  const folders = useResource(() => api.workspaceFolders());
  const docs = useResource(() => api.workspaceDocs());
  const fileRef = useRef<HTMLInputElement>(null);

  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [search, setSearch] = useState("");
  const [folderFilter, setFolderFilter] = useState<string | null>(null);
  const [folderName, setFolderName] = useState("");
  const [folderBusy, setFolderBusy] = useState(false);
  const [folderError, setFolderError] = useState<string | null>(null);
  const [uploadError, setUploadError] = useState<string | null>(null);
  const [uploadNote, setUploadNote] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  const [newTitle, setNewTitle] = useState("");
  const [newKind, setNewKind] = useState("other");
  const [newText, setNewText] = useState("");
  const [newBusy, setNewBusy] = useState(false);
  const [newError, setNewError] = useState<string | null>(null);
  const [jd, setJd] = useState("");
  const [matching, setMatching] = useState(false);
  const [matchError, setMatchError] = useState<string | null>(null);
  const [requirements, setRequirements] = useState<JdRequirement[] | null>(null);
  const [dragOver, setDragOver] = useState(false);

  const allDocs = useMemo(() => docs.data ?? [], [docs.data]);
  const selected = allDocs.find((doc) => doc.id === selectedId) ?? null;

  useEffect(() => {
    const requested = new URLSearchParams(window.location.search).get("doc");
    if (requested) setSelectedId(requested);
  }, []);

  useEffect(() => {
    if (!selectedId && allDocs.length > 0) setSelectedId(allDocs[0].id);
    if (selectedId && !allDocs.some((doc) => doc.id === selectedId)) {
      setSelectedId(allDocs[0]?.id ?? null);
    }
  }, [allDocs, selectedId]);

  const filtered = useMemo(() => {
    const term = search.trim().toLowerCase();
    return allDocs.filter((doc) => {
      if (folderFilter && doc.folder_id !== folderFilter) return false;
      if (!term) return true;
      return `${doc.title} ${doc.organization ?? ""} ${doc.extracted_text ?? ""}`.toLowerCase().includes(term);
    });
  }, [allDocs, search, folderFilter]);

  const grouped = useMemo(() => {
    const map = new Map<string, WorkspaceDoc[]>();
    for (const doc of filtered) {
      const key = doc.folder_id ?? "";
      map.set(key, [...(map.get(key) ?? []), doc]);
    }
    return map;
  }, [filtered]);

  const unread = allDocs.filter((doc) => doc.extracted_text === null).length;

  async function createFolder(event: React.FormEvent) {
    event.preventDefault();
    if (!folderName.trim() || folderBusy) return;
    setFolderBusy(true);
    setFolderError(null);
    try {
      await api.createWorkspaceFolder(folderName.trim());
      setFolderName("");
      folders.reload();
    } catch (cause) {
      setFolderError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setFolderBusy(false);
    }
  }

  async function renameFolder(folder: WorkspaceFolder) {
    const name = window.prompt("Folder name", folder.name);
    if (!name?.trim() || name.trim() === folder.name) return;
    try {
      await api.patchWorkspaceFolder(folder.id, name.trim());
      folders.reload();
    } catch (cause) {
      setFolderError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    }
  }

  async function removeFolder(folder: WorkspaceFolder) {
    if (!window.confirm(`Delete “${folder.name}”? It must be empty.`)) return;
    try {
      await api.deleteWorkspaceFolder(folder.id);
      if (folderFilter === folder.id) setFolderFilter(null);
      folders.reload();
    } catch (cause) {
      setFolderError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    }
  }

  async function uploadFiles(files: File[]) {
    if (files.length === 0) {
      setUploadError("Choose a file first.");
      return;
    }
    setUploadError(null);
    setUploadNote(null);
    let lastCreated: WorkspaceDoc | null = null;
    try {
      for (const file of files) {
        lastCreated = await api.uploadWorkspaceDoc({
          file,
          title: file.name.replace(/\.[^.]+$/, ""),
          folderId: folderFilter || undefined,
          docKind: "other",
        });
      }
      setUploadNote(
        files.length === 1
          ? `${files[0].name} stored.${lastCreated && ["pdf", "png", "jpg", "jpeg"].includes(extension(lastCreated)) ? " It is stored; the reader will say whether its text was examined." : ""}`
          : `${files.length} files stored.`,
      );
      if (fileRef.current) fileRef.current.value = "";
      docs.reload();
      if (lastCreated) setSelectedId(lastCreated.id);
    } catch (cause) {
      setUploadError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    }
    setDragOver(false);
  }

  async function upload(event: React.FormEvent) {
    event.preventDefault();
    const files = [...(fileRef.current?.files ?? [])];
    await uploadFiles(files);
  }

  async function createNote(event: React.FormEvent) {
    event.preventDefault();
    if (!newTitle.trim()) {
      setNewError("A note needs a title.");
      return;
    }
    setNewBusy(true);
    setNewError(null);
    try {
      const created = await api.createTextDoc({
        title: newTitle.trim(),
        text: newText,
        docKind: newKind,
        folderId: folderFilter || undefined,
      });
      setCreating(false);
      setNewTitle("");
      setNewText("");
      setNewKind("other");
      docs.reload();
      setSelectedId(created.id);
    } catch (cause) {
      setNewError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setNewBusy(false);
    }
  }

  async function match(event: React.FormEvent) {
    event.preventDefault();
    if (!jd.trim()) {
      setMatchError("Paste a job description first.");
      return;
    }
    setMatching(true);
    setMatchError(null);
    try {
      setRequirements(await api.matchJd(jd));
    } catch (cause) {
      setMatchError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setMatching(false);
    }
  }

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Make · workspace"
        title={
          <>
            Study files,
            <br />
            with a reader.
          </>
        }
        lede="A drive for college work and evidence: folders, uploaded files, editable notes, an inline reader and a copilot that answers only from the file you opened."
        aside={
          <div className="flex items-end gap-8 border-l border-line pl-6">
            <Stat value={docs.loading ? "—" : allDocs.length} label="documents" />
            <div className="hidden sm:block"><Stat value={docs.loading ? "—" : unread} label="not examined" /></div>
          </div>
        }
      />

      <div className="grid gap-3 lg:grid-cols-12">
        <div className="lg:col-span-3">
          <div
            className={cn("flex flex-col border border-line bg-surface/80 backdrop-blur-[2px] transition-colors", dragOver && "border-accent bg-raise/40")}
            onDragOver={(event: React.DragEvent) => { event.preventDefault(); setDragOver(true); }}
            onDragLeave={() => setDragOver(false)}
            onDrop={(event: React.DragEvent) => {
              event.preventDefault();
              void uploadFiles([...event.dataTransfer.files]);
            }}
          >
            <PanelHead
              label="Files"
              action={<span className="mono-num text-[10px] text-ink-3">{filtered.length}</span>}
            />
            <div className="border-b border-line p-2">
              <Input value={search} onChange={(event) => setSearch(event.target.value)} placeholder="Search files and text…" className="h-8 text-[11px]" aria-label="Search workspace documents" />
            </div>
            <p className={cn("border-b border-line px-3 py-2 text-[10px] leading-relaxed", dragOver ? "text-accent" : "text-ink-3")} role="status">
              {dragOver ? "Release to upload here." : "Drop files here, or use Upload — multiple files are stored one by one."}
            </p>
            <div className="flex gap-1 border-b border-line p-2">
              <Button variant="quiet" onClick={() => setCreating(true)} className="flex-1">
                <Notebook size={11} weight="bold" aria-hidden /> New note
              </Button>
              <label className="inline-flex h-8 flex-1 cursor-pointer items-center justify-center gap-1 border border-line px-2 font-mono text-[10px] uppercase tracking-[0.1em] text-ink-2 transition-colors hover:border-accent hover:text-ink">
                <FileArrowUp size={11} weight="bold" aria-hidden /> Upload
                <input ref={fileRef} type="file" multiple onChange={() => void upload({ preventDefault() {} } as React.FormEvent)} className="sr-only" />
              </label>
            </div>
            <button
              type="button"
              onClick={() => setFolderFilter(null)}
              className={cn("flex items-center gap-2 border-b border-line px-3 py-2 text-left text-[11px]", folderFilter === null ? "text-ink" : "text-ink-3")}
            >
              <FolderSimple size={12} weight={folderFilter === null ? "fill" : "regular"} /> All files
              <span className="ml-auto font-mono text-[9px]">{allDocs.length}</span>
            </button>
            <div className="max-h-[520px] overflow-y-auto">
              {["", ...(folders.data ?? []).map((folder) => folder.id)].map((folderId) => {
                const folder = (folders.data ?? []).find((item) => item.id === folderId);
                const items = grouped.get(folderId) ?? [];
                if (folderId && items.length === 0) return null;
                return (
                  <div key={folderId || "root"}>
                    <div className="flex items-center gap-1 border-b border-line bg-canvas-2/60 px-2 py-1.5">
                      <button
                        type="button"
                        onClick={() => setFolderFilter(folderId || null)}
                        className="flex min-w-0 flex-1 items-center gap-1.5 text-left font-mono text-[8.5px] uppercase tracking-[0.12em] text-ink-3 hover:text-ink"
                      >
                        <FolderSimple size={10} weight="fill" />
                        <span className="truncate">{folder?.name ?? "Top level"}</span>
                        {folder?.builtin ? <span className="text-[7.5px] opacity-60">built in</span> : null}
                      </button>
                      {folder ? (
                        <>
                          <button type="button" onClick={() => void renameFolder(folder)} aria-label={`Rename ${folder.name}`} className="p-1 text-ink-3 hover:text-ink"><PencilSimple size={9} /></button>
                          <DeleteButton label={`Delete ${folder.name}`} onClick={() => void removeFolder(folder)} />
                        </>
                      ) : null}
                    </div>
                    {items.map((doc) => (
                      <DocTreeRow key={doc.id} doc={doc} active={doc.id === selectedId} onSelect={() => setSelectedId(doc.id)} />
                    ))}
                  </div>
                );
              })}
              {filtered.length === 0 ? <p className="px-3 py-5 text-[11px] text-ink-3">No file matches.</p> : null}
            </div>
            <form onSubmit={createFolder} className="flex gap-1 border-t border-line p-2">
              <Input value={folderName} onChange={(event) => setFolderName(event.target.value)} placeholder="New folder" className="h-8 text-[11px]" aria-label="New folder name" />
              <Button type="submit" variant="quiet" disabled={folderBusy || !folderName.trim()} aria-label="Create folder"><Plus size={11} weight="bold" /></Button>
            </form>
            {folderError ? <div className="px-2 pb-2"><FormError>{folderError}</FormError></div> : null}
          </div>
        </div>

        <div className="min-w-0 lg:col-span-6">
          {creating ? (
            <Panel>
              <PanelHead label="New note" action={<Button variant="quiet" onClick={() => setCreating(false)}>Close</Button>} />
              <form onSubmit={createNote} className="flex flex-col gap-3 p-4">
                <div className="grid gap-3 sm:grid-cols-2">
                  <Field label="Title"><Input value={newTitle} onChange={(event) => setNewTitle(event.target.value)} placeholder="DBMS unit 3 — transactions" /></Field>
                  <Field label="Kind"><Select value={newKind} onChange={(event) => setNewKind(event.target.value)}>{KINDS.map((kind) => <option key={kind} value={kind}>{kind}</option>)}</Select></Field>
                </div>
                <Field label="Body" hint={`${newText.length} characters. Markdown is fine.`}>
                  <Textarea value={newText} onChange={(event) => setNewText(event.target.value)} className="min-h-64 font-mono text-[11.5px] leading-relaxed" placeholder="# Transactions&#10;&#10;ACID, isolation levels, and the anomalies each one prevents." />
                </Field>
                {newError ? <FormError>{newError}</FormError> : null}
                <Button type="submit" variant="primary" disabled={newBusy}>{newBusy ? "Creating…" : "Create note"}</Button>
              </form>
            </Panel>
          ) : docs.error ? (
            <ErrorNote title="The workspace did not load" detail={describeError(docs.error)} action={<Button onClick={docs.reload}>Try again</Button>} />
          ) : docs.loading ? (
            <div className="p-4"><Skeleton className="h-[520px] w-full" /></div>
          ) : selected ? (
            <Reader doc={selected} folders={folders.data ?? []} onChanged={docs.reload} onDeleted={() => { setSelectedId(null); docs.reload(); }} />
          ) : (
            <Panel>
              <EmptyState
                title="No documents yet."
                body="Create a note or upload a file. Notes are editable and searchable; uploaded PDFs and images keep their original bytes and are clearly marked when their text was not examined."
                action={<Button variant="primary" onClick={() => setCreating(true)}><Notebook size={11} weight="bold" /> New note</Button>}
              />
            </Panel>
          )}
          {uploadNote ? <div className="mt-3"><FormNotice>{uploadNote}</FormNotice></div> : null}
          {uploadError ? <div className="mt-3"><FormError>{uploadError}</FormError></div> : null}
        </div>

        <div className="min-w-0 lg:col-span-3">
          <FileCopilot doc={selected} />
        </div>
      </div>

      <Reveal>
        <Panel>
          <PanelHead label="Match a job description against your files" action={<Badge tone="quiet">term overlap</Badge>} />
          <div className="grid gap-0 lg:grid-cols-2">
            <form onSubmit={match} className="flex flex-col gap-3 p-4">
              <Field label="Job description" hint="The matcher names overlapping terms. It is not a language model judgement.">
                <Textarea value={jd} onChange={(event) => setJd(event.target.value)} className="min-h-52 text-[11.5px]" placeholder="Paste the posting…" />
              </Field>
              {matchError ? <FormError>{matchError}</FormError> : null}
              <Button type="submit" variant="primary" disabled={matching}>{matching ? "Matching…" : "Find evidence"}</Button>
            </form>
            <div className="min-w-0 border-t border-line p-4 lg:border-l lg:border-t-0">
              {!requirements ? (
                <div className="flex flex-col gap-2">
                  <p className="gutter">Evidence</p>
                  <p className="text-[11.5px] leading-relaxed text-ink-2">
                    Requirements appear here with the documents that can back them. A requirement with no match and unread documents beside it means “not examined”, not “no evidence”.
                  </p>
                </div>
              ) : (
                <ul className="flex max-h-96 flex-col gap-2 overflow-y-auto">
                  {requirements.map((requirement) => (
                    <li key={requirement.id} className="border border-line p-2.5">
                      <p className="text-[11.5px] text-ink">{requirement.text}</p>
                      <p className="mt-1 font-mono text-[8.5px] uppercase tracking-[0.08em] text-ink-3">
                        {requirement.evidence.length} evidence · {requirement.unread_docs} unread
                      </p>
                      {requirement.evidence.map((item) => (
                        <p key={item.doc_id} className="mt-1 text-[10.5px] leading-relaxed text-ink-2">{item.title}: {item.excerpt}</p>
                      ))}
                    </li>
                  ))}
                </ul>
              )}
            </div>
          </div>
        </Panel>
      </Reveal>

      <Gutter>
        Notes are stored on disk beside the database. PDFs and images are previewed from their original bytes; the reader does not pretend a scan was examined when no text layer exists.
      </Gutter>
    </div>
  );
}
