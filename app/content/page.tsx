"use client";

import { useEffect, useMemo, useState } from "react";
import {
  ArrowRight,
  ArrowSquareOut,
  CalendarBlank,
  Check,
  Copy,
  Play,
  Sparkle,
  Trash,
  WarningCircle,
} from "@phosphor-icons/react";
import {
  api,
  ApiError,
  describeError,
  type ContentPlatform,
  type ContentPost,
  type ContentSchedule,
} from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { Reveal } from "@/components/motion/primitives";
import {
  Badge,
  Button,
  EmptyState,
  ErrorNote,
  Gutter,
  Panel,
  PanelHead,
  Skeleton,
  SkeletonRows,
} from "@/components/ui/kit";
import { Field, FormError, Input, Select, Textarea } from "@/components/ui/form";
import { cn, titleCase } from "@/lib/utils";

const DEFAULT_BRIEF =
  "Share what I built this week: the architecture, what broke, and what I learned. Ask for feedback where the work is still rough.";
const DEFAULT_CRON = "0 8 * * 1";

function toIso(value: string): string | undefined {
  if (!value.trim()) return undefined;
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return undefined;
  return date.toISOString();
}

function when(value: string | null): string {
  if (!value) return "none";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  return date.toLocaleString("en-GB", {
    timeZone: "UTC",
    day: "2-digit",
    month: "short",
    hour: "2-digit",
    minute: "2-digit",
  });
}

function statusTone(status: string): "solid" | "line" | "quiet" {
  if (status === "approved" || status === "published") return "solid";
  if (status === "skipped" || status === "archived") return "quiet";
  return "line";
}

function PostEditor({
  post,
  channel,
  onChanged,
  onError,
}: {
  post: ContentPost;
  channel?: ContentPlatform;
  onChanged: (next: ContentPost) => void;
  onError: (message: string) => void;
}) {
  const [title, setTitle] = useState(post.title);
  const [body, setBody] = useState(post.body);
  const [mediaNote, setMediaNote] = useState(post.mediaNote ?? "");
  const [link, setLink] = useState(post.link ?? "");
  const [scheduledFor, setScheduledFor] = useState(post.scheduledFor ?? "");
  const [externalUrl, setExternalUrl] = useState(post.externalUrl ?? "");
  const [busy, setBusy] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  useEffect(() => {
    setTitle(post.title);
    setBody(post.body);
    setMediaNote(post.mediaNote ?? "");
    setLink(post.link ?? "");
    setScheduledFor(post.scheduledFor ?? "");
    setExternalUrl(post.externalUrl ?? "");
    setNotice(null);
  }, [post]);

  async function save(nextStatus?: string) {
    setBusy("save");
    setNotice(null);
    try {
      const updated = await api.updateContentPost(post.id, {
        title,
        body,
        mediaNote,
        link,
        scheduledFor,
        status:
          nextStatus ??
          (post.status === "published" || post.status === "failed" ? undefined : post.status),
      });
      onChanged(updated);
      setNotice("Saved. The queue now shows the edited copy.");
    } catch (cause) {
      onError(describeError(cause instanceof Error ? cause : new ApiError(0, String(cause))));
    } finally {
      setBusy(null);
    }
  }

  async function removeAttachment() {
    setBusy("media");
    setNotice(null);
    try {
      const updated = await api.updateContentPost(post.id, { clearMedia: true });
      onChanged(updated);
      setNotice("Attachment removed. The media note and copy are unchanged.");
    } catch (cause) {
      onError(describeError(cause instanceof Error ? cause : new ApiError(0, String(cause))));
    } finally {
      setBusy(null);
    }
  }

  async function publish() {
    setBusy("publish");
    setNotice(null);
    onError("");
    try {
      const updated = await api.publishContentPost(post.id);
      onChanged(updated);
      setNotice(updated.externalUrl ? `Published: ${updated.externalUrl}` : "Published.");
    } catch (cause) {
      const error = cause instanceof Error ? cause : new ApiError(0, String(cause));
      if (cause instanceof ApiError && (cause.code === "manual_publish_required" || cause.code === "content_not_configured")) {
        setNotice(cause.message);
      } else {
        onError(describeError(error));
      }
    } finally {
      setBusy(null);
    }
  }

  async function retry() {
    setBusy("retry");
    setNotice(null);
    onError("");
    try {
      const updated = await api.retryContentPost(post.id);
      onChanged(updated);
      setNotice("Queued for retry. The scheduler will publish it on its next tick.");
    } catch (cause) {
      onError(describeError(cause instanceof Error ? cause : new ApiError(0, String(cause))));
    } finally {
      setBusy(null);
    }
  }

  async function markPublished() {
    setBusy("mark");
    setNotice(null);
    try {
      const updated = await api.markContentPostPublished(post.id, externalUrl.trim() || undefined);
      onChanged(updated);
      setNotice("Recorded as published.");
    } catch (cause) {
      onError(describeError(cause instanceof Error ? cause : new ApiError(0, String(cause))));
    } finally {
      setBusy(null);
    }
  }

  const threadSegments =
    post.platform === "x"
      ? body.split(/\n\s*---\s*\n/).map((part) => part.trim()).filter(Boolean)
      : [];

  return (
    <div className="flex flex-col gap-3 p-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-2">
          <Badge tone={statusTone(post.status)}>{post.status}</Badge>
          <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
            {channel?.label ?? post.platform} · {titleCase(post.kind)} · {scheduledFor ? when(scheduledFor) : "unscheduled"}
          </span>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Button
            variant="quiet"
            onClick={() => {
              void navigator.clipboard?.writeText(`${title}\n\n${body}`).then(
                () => setNotice("Copied title and body."),
                () => setNotice("The browser refused clipboard access."),
              );
            }}
          >
            <Copy size={11} aria-hidden />
            Copy
          </Button>
          {channel?.composeUrl ? (
            <a
              href={channel.composeUrl}
              target="_blank"
              rel="noreferrer"
              className="inline-flex h-8 items-center gap-1.5 border border-line px-2.5 font-mono text-[10px] uppercase tracking-[0.12em] text-ink-2 hover:border-accent hover:text-ink"
            >
              Open {channel.label}
              <ArrowSquareOut size={10} aria-hidden />
            </a>
          ) : null}
        </div>
      </div>

      <Field label="Title">
        <Input value={title} onChange={(event) => setTitle(event.target.value)} maxLength={160} />
      </Field>
      <Field
        label="Body"
        hint={
          post.platform === "x"
            ? "Separate thread segments with a line containing ---. Approved posts with a due schedule publish automatically."
            : "Publish uses this text exactly. Approved posts with a due schedule publish automatically."
        }
      >
        <Textarea
          value={body}
          onChange={(event) => setBody(event.target.value)}
          rows={post.kind === "article" ? 14 : 7}
        />
      </Field>
      <div className="flex flex-wrap gap-4 font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">
        <span>{body.length} chars</span>
        {post.platform === "x" ? <span>{threadSegments.length} thread segments</span> : null}
        {post.platform === "x" && threadSegments.some((part) => part.length > 280) ? (
          <span className="text-ink">a segment exceeds 280 characters</span>
        ) : null}
      </div>

      <div className="grid gap-3 sm:grid-cols-2">
        <Field label="Media note" hint="What should exist beside this post. No fake assets.">
          <Input value={mediaNote} onChange={(event) => setMediaNote(event.target.value)} />
        </Field>
        <Field label="Primary link">
          <Input value={link} onChange={(event) => setLink(event.target.value)} placeholder="https://" />
        </Field>
      </div>
      {post.mediaUrl || post.mediaPath ? (
        <div className="border border-line p-3">
          <p className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
            Attached {post.mediaKind ?? "media"} · {post.mediaName ?? "file"}
          </p>
          {post.mediaUrl ? (
            post.mediaKind === "video" ? (
              <video src={post.mediaUrl} controls className="mt-2 max-h-64 w-full border border-line" />
            ) : (
              <img src={post.mediaUrl} alt={post.mediaName ?? "Attached media"} className="mt-2 max-h-64 border border-line object-contain" />
            )
          ) : null}
          <Button
            type="button"
            variant="outline"
            className="mt-3"
            disabled={busy !== null}
            onClick={removeAttachment}
          >
            {busy === "media" ? "Removing…" : "Remove attachment"}
          </Button>
        </div>
      ) : null}
      <Field label="Scheduled for">
        <Input
          value={scheduledFor}
          onChange={(event) => setScheduledFor(event.target.value)}
          placeholder="2026-10-26T09:00:00Z"
          className="font-mono"
        />
      </Field>

      {notice ? (
        <p role="status" className="border border-line px-3 py-2 text-[11.5px] leading-relaxed text-ink-2">
          {notice}
        </p>
      ) : null}

      <div className="flex flex-wrap items-center gap-2 border-t border-line pt-3">
        <Button onClick={() => void save()} disabled={busy !== null}>
          {busy === "save" ? "Saving…" : "Save edits"}
        </Button>
        <Button
          variant="quiet"
          onClick={() => void save("skipped")}
          disabled={busy !== null || post.status === "published"}
        >
          Skip
        </Button>
        <span className="flex-1" />
        {post.status === "approved" ? (
          <>
            <Button variant="primary" onClick={() => void publish()} disabled={busy !== null}>
              <ArrowRight size={11} weight="bold" aria-hidden />
              {busy === "publish" ? "Publishing…" : channel?.mode === "api" ? "Publish via API" : "Try publish"}
            </Button>
            <Button onClick={() => void markPublished()} disabled={busy !== null}>
              <Check size={11} aria-hidden />
              Mark published
            </Button>
          </>
        ) : post.status === "failed" ? (
          <>
            <Button variant="primary" onClick={() => void retry()} disabled={busy !== null}>
              <Play size={11} weight="bold" aria-hidden />
              {busy === "retry" ? "Retrying…" : "Retry publish"}
            </Button>
          </>
        ) : post.status === "published" ? (
          <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
            published {post.externalUrl ? "· link recorded" : "· no link"}
          </span>
        ) : (
          <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
            approve the week before publishing
          </span>
        )}
      </div>
      {post.error ? (
        <p className="border border-danger/40 px-3 py-2 text-[11px] leading-relaxed text-danger">
          {post.error}
        </p>
      ) : null}
      {post.status === "approved" && channel?.mode !== "api" ? (
        <Field label="Published URL (optional)" hint="Paste the live post URL after you finish the manual handoff.">
          <Input value={externalUrl} onChange={(event) => setExternalUrl(event.target.value)} placeholder="https://" />
        </Field>
      ) : null}
    </div>
  );
}

function ScheduleRow({
  schedule,
  busy,
  onRun,
  onToggle,
  onDelete,
}: {
  schedule: ContentSchedule;
  busy: boolean;
  onRun: () => void;
  onToggle: () => void;
  onDelete: () => void;
}) {
  return (
    <li className="border-b border-line px-4 py-3 last:border-b-0">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            <p className="text-[12.5px] text-ink">{schedule.name}</p>
            <Badge tone={schedule.enabled ? "solid" : "line"}>
              {schedule.enabled ? "armed" : "paused"}
            </Badge>
          </div>
          <p className="mt-1 max-w-[62ch] text-[11px] leading-relaxed text-ink-3">{schedule.brief}</p>
          <p className="mt-1 font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
            {schedule.cron} · next {schedule.enabled ? when(schedule.nextRunAt) : "paused"}
            {schedule.lastRunAt ? ` · last ${when(schedule.lastRunAt)}` : ""}
          </p>
          {schedule.lastError ? (
            <p className="mt-1 max-w-[62ch] text-[10.5px] leading-relaxed text-ink-2">
              Last error: {schedule.lastError}
            </p>
          ) : null}
        </div>
        <div className="flex flex-wrap gap-1.5">
          <Button variant="quiet" onClick={onRun} disabled={busy}>
            <Play size={11} aria-hidden />
            Run
          </Button>
          <Button variant="quiet" onClick={onToggle} disabled={busy}>
            {schedule.enabled ? "Pause" : "Resume"}
          </Button>
          <Button variant="quiet" onClick={onDelete} disabled={busy} aria-label={`Delete ${schedule.name}`}>
            <Trash size={11} aria-hidden />
          </Button>
        </div>
      </div>
    </li>
  );
}

export default function ContentStudioPage() {
  const batchesResource = useResource(() => api.contentBatches());
  const channelsResource = useResource(() => api.contentChannels());
  const schedulesResource = useResource(() => api.contentSchedules());
  const queueResource = useResource(() => api.contentQueue());

  const [batchId, setBatchId] = useState<string | null>(null);
  const [postId, setPostId] = useState<string | null>(null);
  const [queuePostId, setQueuePostId] = useState<string | null>(null);
  const [brief, setBrief] = useState(DEFAULT_BRIEF);
  const [days, setDays] = useState(7);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [name, setName] = useState("Weekly content batch");
  const [cron, setCron] = useState(DEFAULT_CRON);
  const [armed, setArmed] = useState(true);
  const [composerPlatform, setComposerPlatform] = useState("linkedin");
  const [composerKind, setComposerKind] = useState("post");
  const [composerTitle, setComposerTitle] = useState("");
  const [composerBody, setComposerBody] = useState("");
  const [composerLink, setComposerLink] = useState("");
  const [composerMediaNote, setComposerMediaNote] = useState("");
  const [composerSchedule, setComposerSchedule] = useState("");
  const [composerPublishNow, setComposerPublishNow] = useState(false);
  const [composerFile, setComposerFile] = useState<File | null>(null);
  const [composerBusy, setComposerBusy] = useState(false);

  const batches = useMemo(() => batchesResource.data ?? [], [batchesResource.data]);
  const weeklyBatches = useMemo(() => batches.filter((item) => !item.manual), [batches]);
  const channels = useMemo(() => channelsResource.data ?? [], [channelsResource.data]);
  const schedules = useMemo(() => schedulesResource.data ?? [], [schedulesResource.data]);
  const queue = useMemo(() => queueResource.data ?? [], [queueResource.data]);
  const batch = useMemo(
    () => weeklyBatches.find((item) => item.id === batchId) ?? weeklyBatches[0] ?? null,
    [batchId, weeklyBatches],
  );
  const post = useMemo(
    () => batch?.posts.find((item) => item.id === postId) ?? batch?.posts[0] ?? null,
    [batch, postId],
  );
  const queuePost = useMemo(
    () => queue.find((item) => item.id === queuePostId) ?? queue[0] ?? null,
    [queue, queuePostId],
  );
  const channelFor = (platform: string) => channels.find((item) => item.platform === platform);
  const enabled = channels.filter((item) => item.enabled);

  function reloadAll() {
    batchesResource.reload();
    channelsResource.reload();
    schedulesResource.reload();
    queueResource.reload();
  }

  function appliedPost(next: ContentPost) {
    setPostId(next.id);
    setQueuePostId(next.id);
    batchesResource.reload();
    queueResource.reload();
  }

  async function queueNewPost() {
    setComposerBusy(true);
    setError(null);
    setNotice(null);
    try {
      let media: Awaited<ReturnType<typeof api.uploadContentMedia>> | null = null;
      if (composerFile) {
        media = await api.uploadContentMedia(composerFile);
      }
      const created = await api.createContentPost({
        platform: composerPlatform,
        kind: composerKind,
        title: composerTitle,
        body: composerBody,
        mediaNote: composerMediaNote.trim() || undefined,
        mediaUrl: media?.url,
        mediaPath: media?.path,
        mediaKind: media?.kind,
        mediaName: media?.name,
        link: composerLink.trim() || undefined,
        scheduledFor: composerPublishNow ? undefined : toIso(composerSchedule),
        status: "approved",
        publishNow: composerPublishNow,
      });
      setQueuePostId(created.id);
      setComposerTitle("");
      setComposerBody("");
      setComposerLink("");
      setComposerMediaNote("");
      setComposerSchedule("");
      setComposerFile(null);
      setComposerPublishNow(false);
      setNotice(
        composerPublishNow
          ? "Queued to publish now. The scheduler runs within about 20 seconds."
          : created.scheduledFor
            ? `Queued for ${when(created.scheduledFor)}.`
            : "Saved to the queue without a schedule.",
      );
      reloadAll();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new ApiError(0, String(cause))));
    } finally {
      setComposerBusy(false);
    }
  }

  async function generate() {
    setBusy("generate");
    setError(null);
    setNotice(null);
    try {
      const created = await api.generateContentBatch({ brief, days, platforms: enabled.map((c) => c.platform) });
      setBatchId(created.id);
      setPostId(created.posts[0]?.id ?? null);
      setNotice(`Draft batch created with ${created.posts.length} posts. Review and approve the week.`);
      batchesResource.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new ApiError(0, String(cause))));
    } finally {
      setBusy(null);
    }
  }

  async function approve() {
    if (!batch) return;
    setBusy("approve");
    setError(null);
    setNotice(null);
    try {
      const updated = await api.approveContentBatch(batch.id);
      setBatchId(updated.id);
      setNotice("Week approved. Posts can now be published or handed off manually.");
      batchesResource.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new ApiError(0, String(cause))));
    } finally {
      setBusy(null);
    }
  }

  async function act(id: string, action: () => Promise<unknown>, done: string) {
    setBusy(id);
    setError(null);
    setNotice(null);
    try {
      await action();
      setNotice(done);
      reloadAll();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new ApiError(0, String(cause))));
    } finally {
      setBusy(null);
    }
  }

  async function createSchedule() {
    setBusy("schedule");
    setError(null);
    setNotice(null);
    try {
      const created = await api.createContentSchedule({
        name: name.trim(),
        brief: brief.trim(),
        cron: cron.trim(),
        enabled: armed,
      });
      setNotice(created.enabled ? `Armed. Next generation ${when(created.nextRunAt)}.` : "Saved as paused.");
      schedulesResource.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new ApiError(0, String(cause))));
    } finally {
      setBusy(null);
    }
  }

  async function toggleChannel(channel: ContentPlatform) {
    setBusy(channel.platform);
    setError(null);
    try {
      await api.updateContentChannel(channel.platform, { enabled: !channel.enabled });
      channelsResource.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new ApiError(0, String(cause))));
    } finally {
      setBusy(null);
    }
  }

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Make · content studio"
        title={
          <>
            A week of proof,
            <br />
            approved once.
          </>
        }
        lede="The AI drafts from your real projects, applications, skills and workspace documents. The automation schedules the batch, keeps platform rules, exports the document, and publishes only after you approve the week."
        aside={
          <div className="flex items-end gap-8 border-l border-line pl-6">
            <div>
              <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
                {batchesResource.loading ? "—" : weeklyBatches.length}
              </div>
              <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
                batches
              </p>
            </div>
            <div className="hidden sm:block">
              <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
                {channelsResource.loading ? "—" : enabled.length}
              </div>
              <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
                channels
              </p>
            </div>
          </div>
        }
      />

      {error ? <FormError>{error}</FormError> : null}
      {notice ? (
        <p role="status" className="border border-line px-3 py-2 text-[11.5px] leading-relaxed text-ink-2">
          {notice}
        </p>
      ) : null}

      <Reveal>
        <Panel>
          <PanelHead
            label="Write and schedule"
            action={<Badge tone="solid">queue</Badge>}
          />
          <form
            className="flex flex-col gap-3 p-4"
            onSubmit={(event) => {
              event.preventDefault();
              void queueNewPost();
            }}
          >
            <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
              <Field label="Platform">
                <Select value={composerPlatform} onChange={(event) => setComposerPlatform(event.target.value)}>
                  {channels.map((channel) => (
                    <option key={channel.platform} value={channel.platform}>
                      {channel.label}
                    </option>
                  ))}
                </Select>
              </Field>
              <Field label="Kind">
                <Select value={composerKind} onChange={(event) => setComposerKind(event.target.value)}>
                  <option value="post">Post</option>
                  <option value="thread">Thread</option>
                  <option value="article">Article</option>
                  <option value="launch">Launch</option>
                  <option value="submission">Submission</option>
                  <option value="feedback">Feedback</option>
                </Select>
              </Field>
              <Field label="Publish at" hint="UTC. Leave blank to keep it unscheduled.">
                <Input
                  type="datetime-local"
                  value={composerSchedule}
                  onChange={(event) => setComposerSchedule(event.target.value)}
                  disabled={composerPublishNow}
                  className="font-mono"
                />
              </Field>
              <div className="flex items-end pb-1">
                <label className="flex items-center gap-2 text-[11.5px] text-ink-2">
                  <input
                    type="checkbox"
                    checked={composerPublishNow}
                    onChange={(event) => setComposerPublishNow(event.target.checked)}
                  />
                  Publish on the next tick
                </label>
              </div>
            </div>
            <Field label="Title / hook">
              <Input
                value={composerTitle}
                onChange={(event) => setComposerTitle(event.target.value)}
                maxLength={160}
                placeholder="What did you build, and what should the reader learn?"
              />
            </Field>
            <Field
              label="Caption / body"
              hint="This is the text sent to the platform. For X threads, separate segments with a line containing ---."
            >
              <Textarea value={composerBody} onChange={(event) => setComposerBody(event.target.value)} rows={7} />
            </Field>
            <div className="grid gap-3 sm:grid-cols-2">
              <Field label="Media note" hint="A description of the asset, not a fake asset.">
                <Input
                  value={composerMediaNote}
                  onChange={(event) => setComposerMediaNote(event.target.value)}
                  placeholder="Screen recording of the queue running"
                />
              </Field>
              <Field label="Primary link">
                <Input
                  value={composerLink}
                  onChange={(event) => setComposerLink(event.target.value)}
                  placeholder="https://"
                />
              </Field>
            </div>
            <Field label="Image or video" hint="Up to 64 MB. LinkedIn/X publish images and video; other platforms stay manual.">
              <input
                type="file"
                accept="image/*,video/*"
                onChange={(event) => setComposerFile(event.target.files?.[0] ?? null)}
                className="block w-full border border-line bg-canvas px-2.5 py-2 text-[11.5px] text-ink-2 file:mr-3 file:border-0 file:bg-raise file:px-2 file:py-1 file:text-[10px] file:uppercase file:tracking-[0.1em] file:text-ink"
              />
            </Field>
            {composerFile ? (
              <p className="font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">
                attached · {composerFile.name} · {(composerFile.size / 1024 / 1024).toFixed(2)} MB
              </p>
            ) : null}
            <div className="flex flex-wrap items-center gap-2 border-t border-line pt-3">
              <Button
                type="submit"
                variant="primary"
                disabled={composerBusy || !composerTitle.trim() || !composerBody.trim()}
              >
                <ArrowRight size={11} weight="bold" aria-hidden />
                {composerBusy ? "Queueing…" : composerPublishNow ? "Queue and publish" : "Add to queue"}
              </Button>
              <Gutter>
                Approved posts with a due time publish automatically. Failures stay in the queue with their real error.
              </Gutter>
            </div>
          </form>
        </Panel>
      </Reveal>

      <Reveal>
        <Panel>
          <PanelHead
            label="Publish queue"
            action={<Badge tone={queue.some((item) => item.status === "approved") ? "solid" : "line"}>{queue.length} posts</Badge>}
          />
          {queueResource.loading ? (
            <SkeletonRows rows={4} />
          ) : queueResource.error ? (
            <ErrorNote title="The queue did not load" detail={describeError(queueResource.error)} />
          ) : queue.length === 0 ? (
            <EmptyState title="Nothing queued." body="Write a post above. It stays editable until it publishes." />
          ) : (
            <div className="grid min-h-[320px] md:grid-cols-[280px_minmax(0,1fr)]">
              <ul className="border-b border-line md:border-b-0 md:border-r">
                {queue.map((item) => {
                  const platform = channelFor(item.platform);
                  return (
                    <li key={item.id} className="border-b border-line last:border-b-0">
                      <button
                        type="button"
                        onClick={() => setQueuePostId(item.id)}
                        className={cn(
                          "flex w-full flex-col items-start gap-1 px-3 py-2.5 text-left transition-colors hover:bg-raise/60",
                          queuePost?.id === item.id && "bg-raise/70",
                        )}
                      >
                        <span className="flex w-full items-center justify-between gap-2">
                          <span className="truncate text-[11.5px] text-ink">{item.title}</span>
                          <Badge tone={statusTone(item.status)}>{item.status}</Badge>
                        </span>
                        <span className="font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
                          {platform?.label ?? item.platform} · {item.scheduledFor ? when(item.scheduledFor) : "unscheduled"}
                          {item.mediaKind ? ` · ${item.mediaKind}` : ""}
                        </span>
                      </button>
                    </li>
                  );
                })}
              </ul>
              <div className="min-w-0">
                {queuePost ? (
                  <PostEditor
                    key={queuePost.id}
                    post={queuePost}
                    channel={channelFor(queuePost.platform)}
                    onChanged={appliedPost}
                    onError={setError}
                  />
                ) : null}
              </div>
            </div>
          )}
        </Panel>
      </Reveal>

      <div className="grid gap-4 lg:grid-cols-12">
        <Reveal className="min-w-0 lg:col-span-8">
          <Panel>
            <PanelHead
              label="Generation brief"
              action={
                <Badge tone="quiet">
                  <Sparkle size={10} aria-hidden />
                  AI draft
                </Badge>
              }
            />
            <div className="flex flex-col gap-3 p-4">
              <Field label="What should the week prove?" hint="The model cannot invent metrics or outcomes. Thin evidence becomes a learning post.">
                <Textarea value={brief} onChange={(event) => setBrief(event.target.value)} rows={4} />
              </Field>
              <div className="flex flex-wrap items-end justify-between gap-3">
                <Field label="Days" className="w-24">
                  <Input
                    type="number"
                    min={1}
                    max={14}
                    value={days}
                    onChange={(event) => setDays(Math.max(1, Math.min(14, Number(event.target.value) || 7)))}
                  />
                </Field>
                <Button
                  variant="primary"
                  onClick={() => void generate()}
                  disabled={busy === "generate" || batchesResource.loading || enabled.length === 0}
                >
                  <Sparkle size={11} weight="bold" aria-hidden />
                  {busy === "generate" ? "Drafting…" : "Generate a draft batch"}
                </Button>
              </div>
              <Gutter>
                One model call. It reads your profile, projects, applications, skills and up to 15 workspace documents. Writes nothing except the draft batch.
              </Gutter>
            </div>
          </Panel>
        </Reveal>

        <Reveal delay={0.04} className="min-w-0 lg:col-span-4">
          <Panel className="h-full">
            <PanelHead
              label="Weekly automation"
              action={<Badge tone={schedules.some((s) => s.enabled) ? "solid" : "line"}>{schedules.some((s) => s.enabled) ? "armed" : "paused"}</Badge>}
            />
            {schedulesResource.loading ? (
              <Skeleton className="m-4 h-24" />
            ) : (
              <>
                {schedules.length > 0 ? (
                  <ul>
                    {schedules.map((schedule) => (
                      <ScheduleRow
                        key={schedule.id}
                        schedule={schedule}
                        busy={busy === schedule.id}
                        onRun={() =>
                          void act(schedule.id, () => api.runContentSchedule(schedule.id), "Draft batch generated. It still needs approval.")
                        }
                        onToggle={() =>
                          void act(
                            schedule.id,
                            () => api.updateContentSchedule(schedule.id, { enabled: !schedule.enabled }),
                            schedule.enabled ? "Paused." : "Armed.",
                          )
                        }
                        onDelete={() => {
                          if (!window.confirm(`Delete “${schedule.name}”?`)) return;
                          void act(schedule.id, () => api.deleteContentSchedule(schedule.id), "Deleted.");
                        }}
                      />
                    ))}
                  </ul>
                ) : (
                  <div className="flex flex-col gap-3 p-4">
                    <Field label="Name">
                      <Input value={name} onChange={(event) => setName(event.target.value)} />
                    </Field>
                    <Field label="Cron" hint="Five fields, server timezone. Monday 08:00 is the default.">
                      <Input value={cron} onChange={(event) => setCron(event.target.value)} className="font-mono" />
                    </Field>
                    <label className="flex items-center gap-2 text-[11.5px] text-ink-2">
                      <input type="checkbox" checked={armed} onChange={(event) => setArmed(event.target.checked)} />
                      Arm it after saving
                    </label>
                    <Button
                      onClick={() => void createSchedule()}
                      disabled={busy === "schedule" || brief.trim().length === 0}
                    >
                      <CalendarBlank size={11} aria-hidden />
                      {busy === "schedule" ? "Saving…" : "Schedule weekly drafts"}
                    </Button>
                  </div>
                )}
              </>
            )}
          </Panel>
        </Reveal>
      </div>

      <div className="grid gap-4 lg:grid-cols-12">
        <Reveal className="min-w-0 lg:col-span-4">
          <Panel>
            <PanelHead label="Recent batches" action={<span className="mono-num text-[10px] text-ink-3">{batches.length}</span>} />
            {batchesResource.loading ? (
              <SkeletonRows rows={4} />
            ) : batchesResource.error ? (
              <ErrorNote title="Batches did not load" detail={describeError(batchesResource.error)} />
            ) : batches.length === 0 ? (
              <EmptyState title="No batches yet." body="Generate one above or arm the weekly automation." />
            ) : (
              <ul>
                {weeklyBatches.map((item) => (
                  <li key={item.id} className="border-b border-line last:border-b-0">
                    <button
                      type="button"
                      onClick={() => {
                        setBatchId(item.id);
                        setPostId(item.posts[0]?.id ?? null);
                      }}
                      className={cn(
                        "flex w-full flex-col gap-1 px-4 py-3 text-left transition-colors hover:bg-raise/60",
                        batch?.id === item.id && "bg-raise/70",
                      )}
                    >
                      <span className="flex items-center justify-between gap-2">
                        <span className="text-[12.5px] text-ink">Week of {item.weekStart}</span>
                        <Badge tone={statusTone(item.status)}>{item.status}</Badge>
                      </span>
                      <span className="font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
                        {item.posts.length} posts · {when(item.createdAt)}
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </Panel>
        </Reveal>

        <Reveal delay={0.04} className="min-w-0 lg:col-span-8">
          <Panel>
            <PanelHead
              label={batch ? `Week of ${batch.weekStart}` : "Batch"}
              action={
                batch ? (
                  <div className="flex items-center gap-2">
                    <a
                      href={`/api/content/batches/${encodeURIComponent(batch.id)}/export`}
                      className="inline-flex h-8 items-center gap-1.5 border border-line px-2.5 font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-2 hover:border-accent hover:text-ink"
                    >
                      Export .md
                      <ArrowSquareOut size={10} aria-hidden />
                    </a>
                    {batch.status === "draft" ? (
                      <Button variant="primary" onClick={() => void approve()} disabled={busy === "approve"}>
                        <Check size={11} weight="bold" aria-hidden />
                        {busy === "approve" ? "Approving…" : "Approve week"}
                      </Button>
                    ) : (
                      <Badge tone="solid">approved</Badge>
                    )}
                  </div>
                ) : null
              }
            />
            {batchesResource.loading ? (
              <SkeletonRows rows={5} />
            ) : !batch ? (
              <EmptyState
                title="No batch selected."
                body="Generate a weekly batch. The AI draft is a proposal until you approve it."
              />
            ) : batch.posts.length === 0 ? (
              <EmptyState title="This batch has no posts." body="Generate a fresh batch." />
            ) : (
              <div className="grid min-h-[420px] md:grid-cols-[220px_minmax(0,1fr)]">
                <ul className="border-b border-line md:border-b-0 md:border-r">
                  {batch.posts.map((item) => {
                    const platform = channelFor(item.platform);
                    return (
                      <li key={item.id} className="border-b border-line last:border-b-0">
                        <button
                          type="button"
                          onClick={() => setPostId(item.id)}
                          className={cn(
                            "flex w-full flex-col items-start gap-1 px-3 py-2.5 text-left transition-colors hover:bg-raise/60",
                            post?.id === item.id && "bg-raise/70",
                          )}
                        >
                          <span className="flex w-full items-center justify-between gap-2">
                            <span className="truncate text-[11.5px] text-ink">{item.title}</span>
                            <Badge tone={statusTone(item.status)}>{item.status}</Badge>
                          </span>
                          <span className="font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
                            {platform?.label ?? item.platform} · {item.scheduledFor ? when(item.scheduledFor) : "unscheduled"}
                          </span>
                        </button>
                      </li>
                    );
                  })}
                </ul>
                <div className="min-w-0">
                  {post ? (
                    <PostEditor
                      key={post.id}
                      post={post}
                      channel={channelFor(post.platform)}
                      onChanged={appliedPost}
                      onError={setError}
                    />
                  ) : null}
                </div>
              </div>
            )}
          </Panel>
        </Reveal>
      </div>

      <Reveal>
        <Panel>
          <PanelHead
            label="Channels"
            action={
              <span className="font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">
                API where possible · manual handoff otherwise
              </span>
            }
          />
          {channelsResource.loading ? (
            <SkeletonRows rows={3} />
          ) : channelsResource.error ? (
            <ErrorNote title="Channels did not load" detail={describeError(channelsResource.error)} />
          ) : (
            <div className="grid gap-px bg-line sm:grid-cols-2 xl:grid-cols-3">
              {channels.map((channel) => (
                <div key={channel.platform} className="bg-surface p-4">
                  <div className="flex items-start justify-between gap-3">
                    <div className="min-w-0">
                      <p className="text-[12.5px] text-ink">{channel.label}</p>
                      <p className="mt-1 text-[10.5px] leading-relaxed text-ink-3">{channel.audience}</p>
                    </div>
                    <button
                      type="button"
                      onClick={() => void toggleChannel(channel)}
                      disabled={busy === channel.platform}
                      aria-pressed={channel.enabled}
                      aria-label={`${channel.enabled ? "Disable" : "Enable"} ${channel.label}`}
                      className={cn(
                        "relative h-5 w-9 shrink-0 border transition-colors",
                        channel.enabled ? "border-accent bg-accent" : "border-line bg-canvas",
                      )}
                    >
                      <span
                        className={cn(
                          "absolute top-0.5 h-3.5 w-3.5 bg-surface transition-[left]",
                          channel.enabled ? "left-[18px]" : "left-0.5",
                        )}
                      />
                    </button>
                  </div>
                  <div className="mt-3 flex flex-wrap items-center gap-1.5">
                    <Badge tone={channel.mode === "api" ? "solid" : "line"}>
                      {channel.mode === "api" ? "api" : "handoff"}
                    </Badge>
                    {!channel.ready ? (
                      <span className="font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
                        set {channel.env.join(" + ")}
                      </span>
                    ) : null}
                  </div>
                  {channel.mode !== "api" ? (
                    <p className="mt-2 text-[10px] leading-relaxed text-ink-3">
                      Copy/open handoff. No unattended posting or comments.
                    </p>
                  ) : null}
                </div>
              ))}
            </div>
          )}
        </Panel>
      </Reveal>

      <div className="flex flex-wrap items-center gap-2">
        <WarningCircle size={13} className="text-ink-3" aria-hidden />
        <Gutter>
          AI drafts; you approve the week. Dev.to and Hashnode publish through their APIs when their env tokens exist. LinkedIn, X, Reddit, Hacker News, Devpost, Product Hunt and Medium are prepared handoffs. Comments are never automated.
        </Gutter>
      </div>
    </div>
  );
}
