"use client";

import { useEffect, useId, useRef, useState } from "react";
import Link from "next/link";
import { AnimatePresence, motion } from "motion/react";
import { ArrowRight, Sparkle, X } from "@phosphor-icons/react";
import {
  api,
  describeError,
  type AgentSettings,
  type PageAssistReply,
  type Provider,
} from "@/lib/api";
import { Button } from "@/components/ui/kit";
import { cn } from "@/lib/utils";

type Availability =
  | { state: "loading" }
  | { state: "error"; message: string }
  | { state: "no-provider" }
  | { state: "consent"; label: string }
  | { state: "ready"; label: string; model: string };

function isLocal(provider: Provider): boolean {
  return Boolean(provider.isLocal ?? provider.is_local);
}

export function PageAssistant({
  page,
  label,
  context,
  getContext,
  suggestions,
}: {
  page: string;
  label: string;
  context: string;
  getContext?: () => string;
  suggestions: string[];
}) {
  const [open, setOpen] = useState(false);
  const [liveContext, setLiveContext] = useState(context);
  const [availability, setAvailability] = useState<Availability>({ state: "loading" });
  const [question, setQuestion] = useState("");
  const [answer, setAnswer] = useState<PageAssistReply | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [asking, setAsking] = useState(false);
  const titleId = useId();
  const questionRef = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    if (!open) return;
    function onKey(event: KeyboardEvent) {
      if (event.key === "Escape") setOpen(false);
    }
    window.addEventListener("keydown", onKey);
    const previous = document.body.style.overflow;
    document.body.style.overflow = "hidden";
    const timer = window.setTimeout(() => questionRef.current?.focus(), 160);
    return () => {
      window.removeEventListener("keydown", onKey);
      document.body.style.overflow = previous;
      window.clearTimeout(timer);
    };
  }, [open]);

  useEffect(() => {
    if (!open) return;
    setLiveContext(getContext ? getContext() : context);
  }, [open, context, getContext]);

  useEffect(() => {
    if (!open) return;
    let alive = true;
    setAvailability({ state: "loading" });
    Promise.all([api.settings(), api.providers()])
      .then(([settings, providers]: [AgentSettings, Provider[]]) => {
        if (!alive) return;
        const active = providers.find((provider) => provider.id === settings.activeProviderId);
        if (!active) {
          setAvailability({ state: "no-provider" });
          return;
        }
        const name = active.label || active.model;
        if (!isLocal(active) && !settings.externalConsent) {
          setAvailability({ state: "consent", label: name });
          return;
        }
        setAvailability({ state: "ready", label: name, model: active.model });
      })
      .catch((cause: unknown) => {
        if (!alive) return;
        setAvailability({
          state: "error",
          message: describeError(cause instanceof Error ? cause : new Error(String(cause))),
        });
      });
    return () => {
      alive = false;
    };
  }, [open]);

  async function ask(event: React.FormEvent) {
    event.preventDefault();
    const message = question.trim();
    if (!message || asking) return;
    setAsking(true);
    setError(null);
    setAnswer(null);
    try {
      setAnswer(await api.pageAgentAsk({ page, message, context: liveContext }));
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setAsking(false);
    }
  }

  const disabled = availability.state !== "ready";

  return (
    <>
      <button
        type="button"
        onClick={() => setOpen(true)}
        className="fixed bottom-5 right-5 z-40 inline-flex h-10 items-center gap-2 border border-ink bg-ink px-3.5 font-mono text-[10px] uppercase tracking-[0.13em] text-canvas shadow-[0_14px_36px_-18px_rgba(0,0,0,0.65)] transition-colors hover:border-accent hover:bg-accent print:hidden"
        aria-haspopup="dialog"
      >
        <Sparkle size={13} weight="bold" aria-hidden />
        Ask this page
      </button>

      <AnimatePresence>
        {open ? (
          <motion.div
            className="fixed inset-0 z-50 print:hidden"
            role="dialog"
            aria-modal="true"
            aria-labelledby={titleId}
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.16 }}
          >
            <button
              type="button"
              aria-label="Close page assistant"
              onClick={() => setOpen(false)}
              className="absolute inset-0 bg-canvas/75 backdrop-blur-[2px]"
            />
            <motion.aside
              initial={{ x: "100%" }}
              animate={{ x: 0 }}
              exit={{ x: "100%" }}
              transition={{ duration: 0.3, ease: [0.16, 1, 0.3, 1] }}
              className="absolute right-0 top-0 flex h-full w-full max-w-[440px] flex-col border-l border-line bg-canvas shadow-2xl"
            >
              <header className="flex items-start justify-between gap-4 border-b border-line px-5 py-4">
                <div>
                  <p className="gutter">Page assistant</p>
                  <h2 id={titleId} className="mt-1 text-[20px] font-semibold tracking-[-0.03em] text-ink">
                    {label}
                  </h2>
                </div>
                <button
                  type="button"
                  onClick={() => setOpen(false)}
                  aria-label="Close page assistant"
                  className="grid h-8 w-8 shrink-0 place-items-center border border-line text-ink-2 transition-colors hover:border-line-strong hover:text-ink"
                >
                  <X size={14} weight="bold" aria-hidden />
                </button>
              </header>

              <div className="flex-1 overflow-y-auto px-5 py-4">
                <div
                  className={cn(
                    "border px-3 py-2.5 text-[11px] leading-relaxed",
                    availability.state === "ready"
                      ? "border-line text-ink-2"
                      : "border-line-strong text-ink-2",
                  )}
                >
                  {availability.state === "loading" ? (
                    "Checking the configured model…"
                  ) : availability.state === "error" ? (
                    availability.message
                  ) : availability.state === "no-provider" ? (
                    <>
                      No model is configured. The assistant needs one before it can answer.{" "}
                      <Link href="/settings" className="underline underline-offset-2">
                        Open Account settings
                      </Link>
                    </>
                  ) : availability.state === "consent" ? (
                    <>
                      {availability.label} is a hosted model, and external consent is off.{" "}
                      <Link href="/settings" className="underline underline-offset-2">
                        Review consent in Account settings
                      </Link>
                    </>
                  ) : (
                    <>
                      Using {availability.label} ·{" "}
                      <span className="font-mono text-[10px]">{availability.model}</span>
                    </>
                  )}
                </div>

                <div className="mt-3 border border-line bg-surface/60 px-3 py-2.5">
                  <div className="flex items-center justify-between gap-3">
                    <span className="gutter">Context sent</span>
                    <span className="font-mono text-[9px] text-ink-3">
                      {liveContext.length.toLocaleString()} chars
                    </span>
                  </div>
                  <p className="mt-1.5 text-[10.5px] leading-relaxed text-ink-3">
                    Only your question and the page context below leave this machine. Nothing is
                    saved, and the assistant cannot change a record.
                  </p>
                  <details className="mt-2">
                    <summary className="cursor-pointer font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-2">
                      Preview context
                    </summary>
                    <pre className="mt-2 max-h-40 overflow-auto whitespace-pre-wrap break-words border border-line bg-canvas p-2 font-mono text-[9.5px] leading-relaxed text-ink-2">
                      {liveContext || "No page context."}
                    </pre>
                  </details>
                </div>

                <form onSubmit={ask} className="mt-4">
                  <label htmlFor="page-assistant-question" className="gutter">
                    Your question
                  </label>
                  <textarea
                    id="page-assistant-question"
                    ref={questionRef}
                    value={question}
                    onChange={(event) => setQuestion(event.target.value)}
                    rows={3}
                    maxLength={4000}
                    disabled={disabled || asking}
                    placeholder="What needs attention first?"
                    className="mt-2 w-full resize-y border border-line bg-surface px-3 py-2 text-[12.5px] leading-relaxed text-ink placeholder:text-ink-3 focus:border-accent focus:outline-none disabled:opacity-50"
                  />
                  <div className="mt-2 flex items-center justify-between gap-3">
                    <span className="font-mono text-[9px] text-ink-3">
                      {question.length}/4000
                    </span>
                    <Button
                      type="submit"
                      variant="primary"
                      disabled={disabled || asking || question.trim().length === 0}
                    >
                      {asking ? "Asking…" : "Ask"}
                    </Button>
                  </div>
                </form>

                {suggestions.length > 0 ? (
                  <div className="mt-3 flex flex-wrap gap-1.5">
                    {suggestions.map((suggestion) => (
                      <button
                        key={suggestion}
                        type="button"
                        disabled={disabled || asking}
                        onClick={() => setQuestion(suggestion)}
                        className="border border-line px-2 py-1 text-left text-[10px] text-ink-2 transition-colors hover:border-line-strong hover:text-ink disabled:opacity-40"
                      >
                        {suggestion}
                      </button>
                    ))}
                  </div>
                ) : null}

                {error ? (
                  <p role="alert" className="mt-4 border border-line-strong px-3 py-2 text-[11px] leading-relaxed text-ink-2">
                    {error}
                  </p>
                ) : null}

                {answer ? (
                  <div className="mt-5 border-t border-line pt-4">
                    <div className="flex items-center justify-between gap-3">
                      <span className="gutter">Answer</span>
                      <span className="font-mono text-[9px] text-ink-3">{answer.model}</span>
                    </div>
                    <p className="mt-2 whitespace-pre-wrap text-[13px] leading-relaxed text-ink">
                      {answer.reply}
                    </p>
                    {answer.finishReason && answer.finishReason !== "stop" ? (
                      <p className="mt-2 font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">
                        finish: {answer.finishReason}
                      </p>
                    ) : null}
                  </div>
                ) : (
                  <div className="mt-5 flex items-start gap-2 border-t border-line pt-4 text-[11px] leading-relaxed text-ink-3">
                    <ArrowRight size={12} weight="bold" className="mt-0.5 shrink-0" aria-hidden />
                    <p>
                      The assistant answers only from the context above. If a fact is missing, it
                      should say so rather than guess.
                    </p>
                  </div>
                )}
              </div>
            </motion.aside>
          </motion.div>
        ) : null}
      </AnimatePresence>
    </>
  );
}
