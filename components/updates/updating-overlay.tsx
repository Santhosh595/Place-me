"use client";

import { motion } from "motion/react";
import { ArrowClockwise, CheckCircle } from "@phosphor-icons/react";
import { cn } from "@/lib/utils";

export type UpdatePhase = {
  id: string;
  label: string;
  state: "done" | "active" | "pending";
};

/**
 * Full-screen updating takeover.
 *
 * While an update runs, the whole app is covered: nothing underneath
 * is clickable, focusable, or scrollable. The overlay names the real
 * phase, animates progress, and — on completion — hands back to the
 * app shell, which lands the user on Overview. On failure it stays
 * until dismissed, because the honest state is "update failed".
 */
export function UpdatingOverlay({
  title,
  phases,
  pct,
  detail,
  failed,
  onDismiss,
}: {
  title: string;
  phases: UpdatePhase[];
  pct: number;
  detail?: string;
  failed?: boolean;
  onDismiss?: () => void;
}) {
  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label={title}
      className="fixed inset-0 z-[100] flex items-center justify-center bg-canvas/95 backdrop-blur-sm"
    >
      <div className="w-full max-w-md px-6 py-10 text-center">
        <motion.div
          animate={{ rotate: failed ? 0 : 360 }}
          transition={{ duration: 2.2, repeat: failed ? 0 : Infinity, ease: "linear" }}
          className="mx-auto grid h-16 w-16 place-items-center rounded-full border border-line-strong bg-surface"
          aria-hidden
        >
          <ArrowClockwise size={26} className="text-accent" />
        </motion.div>

        <h2 className="mt-6 text-[22px] font-semibold tracking-[-0.02em] text-ink">{title}</h2>
        {detail ? (
          <p className="mx-auto mt-2 max-w-[42ch] text-[12px] leading-relaxed text-ink-2">{detail}</p>
        ) : null}

        <div className="mt-7 h-1.5 w-full overflow-hidden bg-line" role="progressbar" aria-valuenow={Math.round(pct)} aria-valuemin={0} aria-valuemax={100} aria-label="Update progress">
          <motion.div
            className="h-full bg-accent"
            initial={{ width: "0%" }}
            animate={{ width: `${Math.min(100, Math.max(0, pct))}%` }}
            transition={{ duration: 0.5, ease: "easeOut" }}
          />
        </div>
        <p className="mono-num mt-2 text-[11px] text-ink-3">{Math.round(pct)}%</p>

        <ol className="mx-auto mt-6 flex max-w-xs flex-col gap-2 text-left">
          {phases.map((phase) => (
            <li key={phase.id} className="flex items-center gap-2.5 text-[12px]">
              <span
                aria-hidden
                className={cn(
                  "grid h-5 w-5 shrink-0 place-items-center rounded-full border text-[9px]",
                  phase.state === "done" && "border-accent bg-accent text-accent-ink",
                  phase.state === "active" && "animate-pulse border-accent text-accent",
                  phase.state === "pending" && "border-line text-ink-3",
                )}
              >
                {phase.state === "done" ? <CheckCircle size={11} weight="bold" /> : phase.state === "active" ? "•" : ""}
              </span>
              <span className={phase.state === "pending" ? "text-ink-3" : "text-ink-2"}>{phase.label}</span>
            </li>
          ))}
        </ol>

        {failed && onDismiss ? (
          <button
            type="button"
            onClick={onDismiss}
            className="mt-8 border border-line-strong bg-surface px-4 py-2 font-mono text-[10px] uppercase tracking-[0.14em] text-ink hover:border-accent"
          >
            Back to the app
          </button>
        ) : (
          <p className="mt-8 text-[10.5px] text-ink-3">
            Updating… the app returns automatically when this finishes.
          </p>
        )}
      </div>
    </div>
  );
}
