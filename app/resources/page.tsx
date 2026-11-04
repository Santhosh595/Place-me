"use client";

import { useState } from "react";
import { ArrowUpRight, Plus } from "@phosphor-icons/react";
import { DeleteButton } from "@/components/ui/delete-button";
import { api, describeError, type Resource } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { Reveal } from "@/components/motion/primitives";
import { Badge, Button, EmptyState, ErrorNote, Gutter, Panel, PanelHead, Skeleton, Stat } from "@/components/ui/kit";
import { Field, FormNotice, Input, Select } from "@/components/ui/form";

const TYPES = ["course", "article", "video", "repo", "book", "other"];
const STATUSES = ["unread", "reading", "done"];

export default function ResourcesPage() {
  const resources = useResource(() => api.resources());
  const next = useResource(() => api.nextSkill());
  const suggestions = useResource(() => api.skillSuggestions());

  const [url, setUrl] = useState("");
  const [title, setTitle] = useState("");
  const [type, setType] = useState("article");
  const [tags, setTags] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [rowBusy, setRowBusy] = useState<string | null>(null);

  const list = resources.data ?? [];
  const counts = {
    unread: list.filter((item) => item.status === "unread").length,
    reading: list.filter((item) => item.status === "reading").length,
    done: list.filter((item) => item.status === "done").length,
  };

  async function add(event: React.FormEvent) {
    event.preventDefault();
    if (!url.trim()) {
      setError("A resource needs a URL.");
      return;
    }
    if (!/^https?:\/\//i.test(url.trim())) {
      setError("The URL must start with http:// or https://.");
      return;
    }
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      await api.createResource({
        url: url.trim(),
        title: title.trim() || undefined,
        type,
        skillTags: tags.split(",").map((tag) => tag.trim()).filter(Boolean),
      });
      setUrl("");
      setTitle("");
      setTags("");
      setNotice("Resource saved. Tagged resources count as evidence in the gap analyzer.");
      resources.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  async function patch(resource: Resource, change: { status?: string; type?: string }) {
    setRowBusy(resource.id);
    setError(null);
    try {
      await api.patchResource(resource.id, change);
      resources.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setRowBusy(null);
    }
  }

  async function remove(resource: Resource) {
    if (!window.confirm(`Delete “${resource.title}”?`)) return;
    setRowBusy(resource.id);
    setError(null);
    try {
      await api.deleteResource(resource.id);
      resources.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setRowBusy(null);
    }
  }

  async function track(name: string) {
    setError(null);
    try {
      await api.createSkill({ name, status: "to-learn", level: 0 });
      setNotice(`${name} added to Learning.`);
      suggestions.reload();
      next.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    }
  }

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Grow · library"
        title={
          <>
            Saved things,
            <br />
            actually opened.
          </>
        }
        lede="A resource is a URL you chose to learn from, with tags. Tagged resources are evidence the gap analyzer can point at; an untagged bookmark is just a bookmark."
        aside={
          <div className="grid grid-cols-3 gap-6 border-l border-line pl-6">
            <Stat value={resources.loading ? "—" : counts.reading} label="reading" />
            <Stat value={resources.loading ? "—" : counts.done} label="done" />
            <Stat value={resources.loading ? "—" : counts.unread} label="unread" />
          </div>
        }
      />

      <div className="grid gap-4 lg:grid-cols-12">
        <div className="flex min-w-0 flex-col gap-4 lg:col-span-8">
          <Reveal>
            <Panel>
              <PanelHead
                label="Library"
                action={<span className="mono-num text-[10px] text-ink-3">{list.length} saved</span>}
              />
              {error ? <p role="alert" className="border-b border-line px-4 py-2 text-[11.5px] text-ink-2">{error}</p> : null}
              {resources.error ? (
                <ErrorNote title="The library did not load" detail={describeError(resources.error)} action={<Button onClick={resources.reload}>Try again</Button>} />
              ) : resources.loading ? (
                <div className="p-4"><Skeleton className="h-28 w-full" /></div>
              ) : list.length === 0 ? (
                <EmptyState
                  title="Nothing saved yet."
                  body="Add a course, article, video, repository or book. Tag it with the skill it teaches so it can back a claim later."
                />
              ) : (
                <ul className="divide-y divide-line">
                  {list.map((resource) => (
                    <li key={resource.id} className="flex flex-wrap items-start gap-3 px-4 py-3">
                      <div className="min-w-0 flex-1">
                        <a
                          href={resource.url}
                          target="_blank"
                          rel="noreferrer"
                          className="inline-flex max-w-full items-center gap-1.5 text-[13px] text-ink underline decoration-line-strong underline-offset-4 hover:decoration-accent"
                        >
                          <span className="truncate">{resource.title || resource.url}</span>
                          <ArrowUpRight size={11} weight="bold" aria-hidden />
                        </a>
                        {resource.skillTags.length > 0 ? (
                          <p className="mt-1 font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">
                            {resource.skillTags.join(" · ")}
                          </p>
                        ) : (
                          <p className="mt-1 text-[10.5px] text-ink-3">No skill tags — not usable as evidence.</p>
                        )}
                        {resource.description ? (
                          <p className="mt-1 text-[11.5px] leading-relaxed text-ink-2">{resource.description}</p>
                        ) : null}
                      </div>
                      <div className="flex shrink-0 flex-wrap items-center gap-1.5">
                        <Select
                          value={resource.type}
                          onChange={(event) => void patch(resource, { type: event.target.value })}
                          disabled={rowBusy === resource.id}
                          aria-label={`Type for ${resource.title}`}
                          className="h-7 w-24 text-[10.5px]"
                        >
                          {TYPES.map((item) => <option key={item} value={item}>{item}</option>)}
                        </Select>
                        <Select
                          value={resource.status}
                          onChange={(event) => void patch(resource, { status: event.target.value })}
                          disabled={rowBusy === resource.id}
                          aria-label={`Status for ${resource.title}`}
                          className="h-7 w-24 text-[10.5px]"
                        >
                          {STATUSES.map((item) => <option key={item} value={item}>{item}</option>)}
                        </Select>
                        <DeleteButton
                          label={`Delete ${resource.title}`}
                          onClick={() => void remove(resource)}
                          disabled={rowBusy === resource.id}
                        />
                      </div>
                    </li>
                  ))}
                </ul>
              )}
            </Panel>
          </Reveal>
        </div>

        <div className="flex min-w-0 flex-col gap-4 lg:col-span-4">
          <Panel>
            <PanelHead label="Add a resource" />
            <form onSubmit={add} className="flex flex-col gap-3 p-4">
              <Field label="URL">
                <Input value={url} onChange={(event) => setUrl(event.target.value)} placeholder="https://…" required />
              </Field>
              <Field label="Title" hint="Optional; the URL is shown if blank.">
                <Input value={title} onChange={(event) => setTitle(event.target.value)} />
              </Field>
              <Field label="Skills" hint="Comma-separated. These tags are the evidence link.">
                <Input value={tags} onChange={(event) => setTags(event.target.value)} placeholder="Rust, Systems" />
              </Field>
              <Field label="Kind">
                <Select value={type} onChange={(event) => setType(event.target.value)}>
                  {TYPES.map((item) => <option key={item} value={item}>{item}</option>)}
                </Select>
              </Field>
              {notice ? <FormNotice>{notice}</FormNotice> : null}
              <Button type="submit" variant="primary" disabled={busy}>
                <Plus size={11} weight="bold" aria-hidden />
                {busy ? "Saving…" : "Save resource"}
              </Button>
            </form>
          </Panel>

          <Panel>
            <PanelHead label="Next learning task" />
            {next.loading ? (
              <div className="p-4"><Skeleton className="h-12 w-full" /></div>
            ) : next.data ? (
              <div className="p-4">
                <p className="text-[14px] text-ink">{next.data.name}</p>
                <p className="mt-1 font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">
                  {next.data.status} · level {next.data.level}/5
                  {next.data.targetDate ? ` · target ${next.data.targetDate}` : ""}
                </p>
                <a href="/learning" className="mt-3 inline-block font-mono text-[10px] uppercase tracking-[0.12em] text-ink-2 underline decoration-line-strong underline-offset-4 hover:decoration-accent">
                  Open learning
                </a>
              </div>
            ) : (
              <p className="px-4 py-4 text-[12px] leading-relaxed text-ink-2">
                No next task. The endpoint does not invent one; add a skill and give it a target date or start it.
              </p>
            )}
          </Panel>

          <Panel>
            <PanelHead label="Suggested from your repos" />
            {suggestions.loading ? (
              <div className="p-4"><Skeleton className="h-10 w-full" /></div>
            ) : (suggestions.data ?? []).length === 0 ? (
              <p className="px-4 py-4 text-[12px] leading-relaxed text-ink-2">
                Nothing suggested. Suggestions come from languages in cached repositories; with none cached there is no honest guess to show.
              </p>
            ) : (
              <ul className="divide-y divide-line">
                {(suggestions.data ?? []).map((name) => (
                  <li key={name} className="flex items-center gap-2 px-4 py-2.5">
                    <span className="min-w-0 flex-1 truncate text-[12px] text-ink-2">{name}</span>
                    <Button variant="quiet" onClick={() => void track(name)}>Track</Button>
                  </li>
                ))}
              </ul>
            )}
          </Panel>

          <div className="flex flex-col items-start gap-2">
            <Badge tone="quiet">evidence only when tagged</Badge>
            <Gutter>A tagged resource is a URL the analyzer can show. It does not claim the skill is done.</Gutter>
          </div>
        </div>
      </div>
    </div>
  );
}
