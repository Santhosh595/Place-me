"use client";

/**
 * Fullscreen pencil-sketch slide deck. Graphite on paper (#eceae3), ruled
 * margin line, hand-drawn scenes (components/site/sketches.tsx) that draw
 * themselves in. Every slide has a DIFFERENT layout — alternating splits,
 * diagram-first, title-at-foot — so the deck never reads as one template
 * repeated. Directional entry communicates position; keyboard, click
 * zones, dots and progress drive the same state. Esc closes.
 */
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { ArrowLeft, ArrowRight, X } from "@phosphor-icons/react";
import {
  ArchSketch, HubSketch, InstallSketch, McpSketch, PipelineSketch,
  ScatterSketch, TrustSketch, WorkspaceSketch,
} from "@/components/site/sketches";
import { cn } from "@/lib/utils";

const EASE = [0.22, 1, 0.36, 1] as const;
const PAPER = "var(--sketch-paper)";
const INK = "var(--sketch-ink)";
const MUTED = "var(--sketch-soft)";
const RED = "var(--sketch-red)";

type Slide = {
  kicker: string;
  title: ReactNode;
  body: string;
  sketch: ReactNode;
  layout: "split" | "split-rev" | "diagram-first" | "title-foot";
  stamp?: string;
};

const SLIDES: Slide[] = [
  {
    kicker: "place me · a sketchbook tour",
    title: <>Your job search,<br />one private workspace.</>,
    body: "Real opportunities, explainable scam checks, applications, deadlines, documents, a resume builder and a learning plan — on your machine, in one SQLite database.",
    sketch: <WorkspaceSketch />,
    layout: "split",
    stamp: "local-first",
  },
  {
    kicker: "the problem",
    title: <>Scatter is the bug.</>,
    body: "Tabs for feeds. A spreadsheet for applications. Scam listings mixed with real ones. Deadlines kept in your head. Nothing is wrong with your effort — the tools are in forty pieces.",
    sketch: <ScatterSketch />,
    layout: "split-rev",
    stamp: "40 tabs open",
  },
  {
    kicker: "step 01 · find",
    title: <>19 connector kinds.<br />Zero invention.</>,
    body: "One-click setup syncs real public feeds with live per-source progress. If a source can't be reached, Place Me says so — it never fabricates rows to look busy.",
    sketch: <HubSketch />,
    layout: "diagram-first",
  },
  {
    kicker: "step 02 · verify",
    title: <>Trust you can audit.</>,
    body: "Deterministic rules — domain and company match, fee demands, contact channel — with the reason printed next to every verdict. Flagged listings wait in quarantine. No black-box score.",
    sketch: <TrustSketch />,
    layout: "split",
    stamp: "reasons in writing",
  },
  {
    kicker: "step 03 · close",
    title: <>From found to hired,<br />in one pipeline.</>,
    body: "Opportunities feed Applications. Documents match job descriptions before you apply. Hackathons join your resume in one explicit click. The roadmap closes the gaps listings expose.",
    sketch: <PipelineSketch />,
    layout: "split-rev",
  },
  {
    kicker: "under the hood",
    title: <>Two processes.<br />One database.</>,
    body: "A Rust API on 127.0.0.1:4000 and the Next.js UI on :3000, joined by a single /api rewrite. Loopback-first, optional app-lock, encrypted backup only if you ask for it.",
    sketch: <ArchSketch />,
    layout: "diagram-first",
  },
  {
    kicker: "ai, fenced",
    title: <>Models may read.<br />They may not write.</>,
    body: "Twelve read-only MCP tools let Claude or ChatGPT help in your workspace — without your name, college, email, phone or notes, and with no write tool at all.",
    sketch: <McpSketch />,
    layout: "split",
    stamp: "0 writes",
  },
  {
    kicker: "tonight",
    title: <>Install it tonight.<br />Search tomorrow.</>,
    body: "One line on Linux, macOS or Windows. Checksum-verified prebuilt binaries where available, a from-source fallback otherwise. No telemetry. No mock mode. MIT.",
    sketch: <InstallSketch />,
    layout: "title-foot",
    stamp: "one line ↑",
  },
];

function Stamp({ children }: { children: string }) {
  return (
    <motion.span initial={{ opacity: 0, scale: 1.6, rotate: -14 }} animate={{ opacity: 1, scale: 1, rotate: -6 }}
      transition={{ delay: 0.9, type: "spring", stiffness: 260, damping: 18 }}
      className="pointer-events-none absolute -right-2 top-0 border-[2.5px] px-2.5 py-1 font-mono text-[11px] uppercase tracking-[0.18em]"
      style={{ color: RED, borderColor: RED }}>
      {children}
    </motion.span>
  );
}

function SlideBody({ slide }: { slide: Slide }) {
  const text = (
    <div className="relative">
      <p className="font-mono text-[11px] uppercase tracking-[0.22em]" style={{ color: MUTED }}>{slide.kicker}</p>
      <h2 className="mt-4 text-4xl leading-[1.05] tracking-[-0.03em] sm:text-5xl" style={{ color: INK }}>{slide.title}</h2>
      <svg viewBox="0 0 220 12" className="mt-4 w-44" aria-hidden>
        <path d="M4 8 Q60 2 110 7 T216 6" fill="none" stroke={RED} strokeWidth="2.4" strokeLinecap="round" />
      </svg>
      <p className="mt-4 max-w-[52ch] text-base leading-relaxed sm:text-lg" style={{ color: MUTED }}>{slide.body}</p>
    </div>
  );
  const art = (
    <div className="relative mx-auto w-full max-w-[480px] -rotate-1">
      {slide.stamp ? <Stamp>{slide.stamp}</Stamp> : null}
      {slide.sketch}
    </div>
  );

  if (slide.layout === "diagram-first") {
    return (
      <div className="mx-auto w-full max-w-4xl">
        <div className="mb-2 flex flex-wrap items-end justify-between gap-4">
          <div>
            <p className="font-mono text-[11px] uppercase tracking-[0.22em]" style={{ color: MUTED }}>{slide.kicker}</p>
            <h2 className="mt-3 text-4xl leading-[1.05] tracking-[-0.03em] sm:text-5xl" style={{ color: INK }}>{slide.title}</h2>
          </div>
          <p className="max-w-[38ch] pb-1 text-[15px] leading-relaxed" style={{ color: MUTED }}>{slide.body}</p>
        </div>
        {art}
      </div>
    );
  }
  if (slide.layout === "title-foot") {
    return (
      <div className="mx-auto w-full max-w-3xl">
        <div className="mx-auto max-w-[440px]">{art}</div>
        <div className="mt-2 text-center">
          <p className="font-mono text-[11px] uppercase tracking-[0.22em]" style={{ color: MUTED }}>{slide.kicker}</p>
          <h2 className="mt-3 text-4xl leading-[1.05] tracking-[-0.03em] sm:text-5xl" style={{ color: INK }}>{slide.title}</h2>
          <p className="mx-auto mt-3 max-w-[56ch] text-base leading-relaxed sm:text-lg" style={{ color: MUTED }}>{slide.body}</p>
        </div>
      </div>
    );
  }
  return (
    <div className={cn("mx-auto grid w-full max-w-5xl items-center gap-8 md:grid-cols-2")}>
      {slide.layout === "split" ? <>{text}{art}</> : <>{art}{text}</>}
    </div>
  );
}

export function SlideDeck({ open, onClose }: { open: boolean; onClose: () => void }) {
  const reduce = useReducedMotion();
  const [[index, dir], setIndex] = useState<[number, number]>([0, 0]);
  const closeRef = useRef<HTMLButtonElement>(null);

  const go = useCallback((next: number) => {
    setIndex(([i]) => {
      const clamped = Math.max(0, Math.min(SLIDES.length - 1, next));
      return [clamped, clamped > i ? 1 : -1];
    });
  }, []);

  useEffect(() => {
    if (open) setIndex([0, 0]);
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const prevOverflow = document.body.style.overflow;
    document.body.style.overflow = "hidden";
    const t = window.setTimeout(() => closeRef.current?.focus(), 60);
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") onClose();
      else if (e.key === "ArrowRight" || e.key === " ") { e.preventDefault(); go(index + 1); }
      else if (e.key === "ArrowLeft") { e.preventDefault(); go(index - 1); }
    }
    window.addEventListener("keydown", onKey);
    return () => {
      window.clearTimeout(t);
      window.removeEventListener("keydown", onKey);
      document.body.style.overflow = prevOverflow;
    };
  }, [open, index, go, onClose]);

  const slide = SLIDES[index];

  return (
    <AnimatePresence>
      {open ? (
        <motion.div role="dialog" aria-modal="true" aria-label="Place Me pencil-sketch slide deck"
          initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} transition={{ duration: 0.22 }}
          className="fixed inset-0 z-[80] flex flex-col"
          style={{
            backgroundColor: PAPER, color: INK,
            backgroundImage: "radial-gradient(color-mix(in srgb, var(--sketch-ink) 7%, transparent) 1px, transparent 1px)",
            backgroundSize: "22px 22px",
          }}>
          {/* ruled margin line */}
          <div aria-hidden className="absolute inset-y-0 left-6 w-px sm:left-10" style={{ background: "color-mix(in srgb, var(--sketch-red) 40%, transparent)" }} />
          {/* progress, drawn like a pencil stroke */}
          <div className="h-[3px] w-full" style={{ background: "color-mix(in srgb, var(--sketch-ink) 14%, transparent)" }} aria-hidden>
            <motion.div style={{ background: INK, width: "100%" }}
              animate={{ scaleX: (index + 1) / SLIDES.length }} initial={false}
              transition={{ duration: reduce ? 0 : 0.45, ease: EASE }} className="h-full origin-left" />
          </div>

          <div className="relative flex items-center justify-between px-6 py-4 pl-12 sm:px-10 sm:pl-16">
            <span className="font-mono text-[11px] uppercase tracking-[0.2em]" style={{ color: MUTED }}>
              place me · sketched · {String(index + 1).padStart(2, "0")} / {String(SLIDES.length).padStart(2, "0")}
            </span>
            <button ref={closeRef} type="button" onClick={onClose} aria-label="Close slides"
              className="grid h-11 w-11 rotate-2 place-items-center border-2 transition-transform duration-150 hover:-rotate-3 active:scale-90"
              style={{ borderColor: INK, color: INK }}>
              <X size={16} weight="bold" />
            </button>
          </div>

          <div className="relative flex flex-1 items-center overflow-hidden px-6 pl-12 sm:px-10 sm:pl-16">
            <AnimatePresence mode="popLayout" initial={false} custom={dir}>
              <motion.div key={index} custom={dir}
                initial={reduce ? { opacity: 0 } : { opacity: 0, x: dir >= 0 ? 72 : -72, rotate: dir >= 0 ? 1 : -1 }}
                animate={{ opacity: 1, x: 0, rotate: 0 }}
                exit={reduce ? { opacity: 0 } : { opacity: 0, x: dir >= 0 ? -72 : 72, rotate: dir >= 0 ? -1 : 1 }}
                transition={{ duration: reduce ? 0.15 : 0.42, ease: EASE }} className="w-full">
                <SlideBody slide={slide} />
              </motion.div>
            </AnimatePresence>
            <button type="button" aria-label="Previous slide" onClick={() => go(index - 1)} disabled={index === 0}
              className="absolute inset-y-0 left-0 w-1/5 disabled:pointer-events-none" tabIndex={-1} />
            <button type="button" aria-label="Next slide" onClick={() => go(index + 1)} disabled={index === SLIDES.length - 1}
              className="absolute inset-y-0 right-0 w-1/5 disabled:pointer-events-none" tabIndex={-1} />
          </div>

          <div className="relative flex items-center justify-between gap-4 px-6 pb-6 pl-12 sm:px-10 sm:pl-16">
            <div className="flex gap-1.5" role="tablist" aria-label="Slides">
              {SLIDES.map((s, i) => (
                <button key={s.kicker} type="button" role="tab" aria-selected={i === index} aria-label={`Slide ${i + 1}: ${s.kicker}`}
                  onClick={() => go(i)} className="group grid h-11 place-items-center px-1">
                  <motion.span animate={{ scaleY: i === index ? 1.7 : 1, rotate: i === index ? -4 : 0 }}
                    className="block h-[3px] w-7 transition-colors duration-200"
                    style={{ background: i === index ? RED : "color-mix(in srgb, var(--sketch-ink) 35%, transparent)" }} />
                </button>
              ))}
            </div>
            <div className="flex gap-2">
              <button type="button" onClick={() => go(index - 1)} disabled={index === 0} aria-label="Previous slide"
                className="grid h-11 w-11 -rotate-1 place-items-center border-2 transition-transform duration-150 hover:rotate-2 active:scale-90 disabled:opacity-30"
                style={{ borderColor: INK, color: INK }}>
                <ArrowLeft size={15} />
              </button>
              <button type="button" onClick={() => go(index + 1)} disabled={index === SLIDES.length - 1} aria-label="Next slide"
                className="grid h-11 w-11 rotate-1 place-items-center border-2 transition-transform duration-150 hover:-rotate-1 active:scale-90 disabled:opacity-30"
                style={{ borderColor: INK, background: INK, color: PAPER }}>
                <ArrowRight size={15} weight="bold" />
              </button>
            </div>
          </div>
          <p className="sr-only" aria-live="polite">Slide {index + 1} of {SLIDES.length}: {slide.kicker}</p>
        </motion.div>
      ) : null}
    </AnimatePresence>
  );
}
