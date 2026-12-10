"use client";

import { useEffect, useRef, useState } from "react";
import { Sparkle } from "@phosphor-icons/react";
import { api, describeError } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { Badge, Button } from "@/components/ui/kit";
import { FormError, FormNotice } from "@/components/ui/form";

/**
 * Second layer under the local (deterministic) trust verdict:
 * "Ask AI about this" runs a Copilot investigation with tool access
 * (domain/source checks, web verification through the agent tools)
 * and reports an honest genuine/suspicious read.
 *
 * Layering contract:
 *  - Layer 1 (always, local: rules + domain signals) decides nothing
 *    here; this box never overrides it. The AI answer is advice shown
 *    beside the local verdict, with its sources.
 *  - No provider configured -> the box says so plainly and points at
 *    Settings. It never fabricates an AI answer.
 *  - The investigated text is truncated before it leaves the machine;
 *    personal-detail sharing still follows the Copilot privacy gate.
 */
export function AskAiAboutThis({
  message,
  url,
  company,
  localVerdict,
}: {
  message: string;
  url?: string;
  company?: string;
  localVerdict?: string;
}) {
  const settings = useResource(() => api.settings());
  const providers = useResource(() => api.providers());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [answer, setAnswer] = useState<string | null>(null);
  const [sources, setSources] = useState<string[]>([]);
  const [runId, setRunId] = useState<string | null>(null);
  const pollRef = useRef<number | null>(null);

  const configured = Boolean(settings.data?.activeProviderId);
  const hasProviderRow = (providers.data?.length ?? 0) > 0;

  useEffect(() => {
    return () => {
      if (pollRef.current !== null) window.clearInterval(pollRef.current);
    };
  }, []);

  async function ask() {
    setBusy(true);
    setError(null);
    setAnswer(null);
    setSources([]);
    const localLine = localVerdict
      ? `The local checker already returned: ${localVerdict}. `
      : "";
    const prompt = [
      "Investigate whether this job offer / message is genuine or a scam.",
      localLine,
      "Use your tools: check the sender/domain against the company claim,",
      "look for the company and role on their real careers pages, and",
      "weigh fee demands, pressure tactics, and process irregularities.",
      "End with one plain verdict line: GENUINE, SUSPICIOUS, or SCAM —",
      "plus the strongest evidence for it. Be honest about what you",
      "could not verify.",
      company ? `\nClaimed company: ${company}` : "",
      url ? `\nLink in the message: ${url}` : "",
      `\n--- message (truncated) ---\n${message.slice(0, 6000)}`,
    ].join(" ");
    try {
      const run = await api.runCopilot(prompt, [], true);
      setRunId(run.id);
      if (run.status === "done") {
        setAnswer(run.output?.content ?? "The investigation finished without an answer.");
        setSources(run.output?.sources ?? []);
        setBusy(false);
        return;
      }
      if (run.status === "error") {
        setError(run.error ?? "The investigation failed.");
        setBusy(false);
        return;
      }
      // Running/waiting: poll until terminal (bounded, ~3 minutes).
      let polls = 0;
      pollRef.current = window.setInterval(async () => {
        polls += 1;
        try {
          const current = await api.run(run.id);
          if (current.status === "done") {
            setAnswer(current.output?.content ?? "The investigation finished without an answer.");
            setSources(current.output?.sources ?? []);
            setBusy(false);
            if (pollRef.current !== null) window.clearInterval(pollRef.current);
          } else if (current.status === "error" || current.status === "cancelled") {
            setError(current.error ?? "The investigation did not complete.");
            setBusy(false);
            if (pollRef.current !== null) window.clearInterval(pollRef.current);
          } else if (polls > 45) {
            setError("Still running — check Copilot for the result.");
            setBusy(false);
            if (pollRef.current !== null) window.clearInterval(pollRef.current);
          }
        } catch {
          /* transient poll failure: keep waiting within the bound */
        }
      }, 4000);
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
      setBusy(false);
    }
  }

  return (
    <div className="border-t border-line px-4 py-4 md:px-5" aria-label="Ask AI, second layer">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <p className="gutter">Second layer · AI investigation</p>
          <p className="mt-1 max-w-[62ch] text-[11.5px] leading-relaxed text-ink-3">
            The verdict above is local and deterministic. This layer asks a
            configured AI provider — with tools to check the company, domain
            and role — for an honest genuine/suspicious read beside it.
          </p>
        </div>
        <Badge tone="quiet">layer 2 · optional</Badge>
      </div>

      {settings.loading || providers.loading ? (
        <p className="mt-3 text-[11.5px] text-ink-3">Checking AI configuration…</p>
      ) : !configured ? (
        <div className="mt-3">
          <FormNotice>
            {hasProviderRow
              ? "No active AI provider is selected. Choose one in Account settings → Providers to enable this layer; the local checker above already ran."
              : "No AI provider is configured, so this layer is off. The local checker above is the default and needs nothing. Add a provider in Settings to enable AI investigations."}
          </FormNotice>
          <p className="mt-2">
            <a href="/settings" className="text-[11.5px] text-accent underline underline-offset-4">
              Open Account settings → Providers
            </a>
          </p>
        </div>
      ) : (
        <div className="mt-3 flex flex-wrap items-center gap-3">
          <Button type="button" variant="primary" onClick={() => void ask()} disabled={busy || !message.trim()}>
            <Sparkle size={13} weight="bold" aria-hidden />
            {busy ? "Investigating…" : "Ask AI about this"}
          </Button>
          <span className="text-[10.5px] text-ink-3">
            Uses your active provider and its tools. The local verdict is not changed by this.
          </span>
        </div>
      )}

      {error ? (
        <div className="mt-3">
          <FormError>{error}</FormError>
        </div>
      ) : null}
      {answer ? (
        <div className="mt-3 border border-line-strong bg-canvas-2/40 p-3">
          <p className="gutter mb-2">AI investigation{runId ? "" : ""}</p>
          <p className="whitespace-pre-wrap text-[12.5px] leading-relaxed text-ink-2">{answer}</p>
          {sources.length > 0 ? (
            <p className="mt-2 text-[10.5px] text-ink-3">
              Sources: {sources.join(" · ")}
            </p>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
