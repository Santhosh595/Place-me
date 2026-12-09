"use client";

import { useEffect, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { ArrowRight, X } from "@phosphor-icons/react";
import { Button } from "@/components/ui/kit";

const SEEN_KEY = "place-me:tour-seen:v1";

const STEPS = [
  {
    title: "One workspace, everything local",
    body: "Place Me runs on this machine. Your profile, opportunities, applications and documents stay in a local database — nothing is sent anywhere unless you enable a source or a notification channel.",
  },
  {
    title: "Find, then verify",
    body: "Sources collect roles (Settings → Sources). Anything suspicious lands in Scam Shield quarantine for your call. Pasted offers and uploaded letters get the same local check, with an optional AI second look.",
  },
  {
    title: "Track every application",
    body: "Applications move through stages with next steps and reminders. Today’s Mission ticks off on Overview and stays ticked. Documents and resume material live in Workspace and Resume.",
  },
  {
    title: "Your keys, your rules",
    body: "Settings holds providers, the app lock (PIN or password, eye toggle included), phone access over your tailnet, and updates. Notepad is one tap away (Meta/Ctrl+N) on every page.",
  },
];

/**
 * First-run tour: shown once, skippable, never again.
 * The seen flag lives in localStorage; skipping or finishing sets it.
 */
export function FirstRunTour() {
  const [open, setOpen] = useState(false);
  const [step, setStep] = useState(0);

  useEffect(() => {
    try {
      if (!window.localStorage.getItem(SEEN_KEY)) setOpen(true);
    } catch {
      /* storage blocked: show nothing rather than every load */
    }
  }, []);

  function dismiss() {
    try {
      window.localStorage.setItem(SEEN_KEY, "1");
    } catch {
      /* ignore */
    }
    setOpen(false);
  }

  const current = STEPS[step];
  const last = step === STEPS.length - 1;

  return (
    <AnimatePresence>
      {open ? (
        <motion.div
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          className="fixed inset-0 z-[90] grid place-items-center bg-canvas/85 p-4 backdrop-blur-sm"
          role="dialog"
          aria-modal="true"
          aria-label="Welcome tour"
        >
          <motion.div
            initial={{ y: 16, opacity: 0 }}
            animate={{ y: 0, opacity: 1 }}
            exit={{ y: 8, opacity: 0 }}
            transition={{ duration: 0.3, ease: [0.16, 1, 0.3, 1] }}
            className="w-full max-w-md border border-line-strong bg-surface p-6 shadow-[0_24px_80px_rgba(0,0,0,0.35)]"
          >
            <div className="flex items-start justify-between gap-4">
              <p className="font-mono text-[9.5px] uppercase tracking-[0.14em] text-ink-3">
                Welcome · {step + 1} of {STEPS.length}
              </p>
              <button
                type="button"
                onClick={dismiss}
                aria-label="Skip tour"
                className="grid h-8 w-8 shrink-0 place-items-center text-ink-3 transition-colors hover:text-ink"
              >
                <X size={15} aria-hidden />
              </button>
            </div>
            <h2 className="mt-3 text-[20px] font-semibold tracking-[-0.02em] text-ink">{current.title}</h2>
            <p className="mt-2 text-[12.5px] leading-relaxed text-ink-2">{current.body}</p>
            <div className="mt-5 flex items-center justify-between gap-3">
              <div className="flex gap-1.5" aria-hidden>
                {STEPS.map((_, i) => (
                  <span
                    key={i}
                    className={`h-1.5 w-6 ${i === step ? "bg-accent" : "bg-line-strong"}`}
                  />
                ))}
              </div>
              <div className="flex gap-2">
                <Button type="button" variant="quiet" onClick={dismiss}>
                  Skip tour
                </Button>
                {last ? (
                  <Button type="button" variant="primary" onClick={dismiss}>
                    Start using Place Me <ArrowRight size={12} aria-hidden />
                  </Button>
                ) : (
                  <Button type="button" variant="primary" onClick={() => setStep((v) => v + 1)}>
                    Next <ArrowRight size={12} aria-hidden />
                  </Button>
                )}
              </div>
            </div>
          </motion.div>
        </motion.div>
      ) : null}
    </AnimatePresence>
  );
}
