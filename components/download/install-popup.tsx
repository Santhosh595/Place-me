"use client";

import { motion, useReducedMotion } from "motion/react";
import { useEffect, useState } from "react";

type Stage = { from: number; label: string };

const STAGES: Stage[] = [
  { from: 0, label: "Installing Git…" },
  { from: 1, label: "Installing Node.js…" },
  { from: 2, label: "Installing Rust…" },
  { from: 3, label: "Cloning Place Me…" },
  { from: 3.5, label: "Installing frontend deps…" },
  { from: 4, label: "Building the backend…" },
  { from: 4.5, label: "Building the frontend…" },
  { from: 5, label: "Starting the backend…" },
  { from: 5.5, label: "Starting the frontend…" },
  { from: 6, label: "Starting Place Me…" },
  { from: 7, label: "Waiting for backend…" },
  { from: 8, label: "Waiting for frontend…" },
  { from: 9, label: "Ready." },
];

function labelFor(stage: number): string {
  let current = STAGES[0];
  for (const s of STAGES) {
    if (s.from <= stage) current = s;
    else break;
  }
  return current.label;
}

export function InstallPopup() {
  const reduce = useReducedMotion();
  const [stage, setStage] = useState(() => {
    if (typeof window === "undefined") return 0;
    const v = Number(new URLSearchParams(window.location.search).get("stage"));
    return Number.isFinite(v) ? v : 0;
  });
  const [elapsed, setElapsed] = useState(0);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    const sync = () => {
      const v = Number(new URLSearchParams(window.location.search).get("stage"));
      if (Number.isFinite(v) && v >= 0) setStage(v);
      setAttempt((a) => a + 1);
    };
    window.addEventListener("pm:stage", sync as EventListener);
    return () => window.removeEventListener("pm:stage", sync as EventListener);
  }, []);

  useEffect(() => {
    const t = setInterval(() => setElapsed((s) => s + 1), 1000);
    return () => clearInterval(t);
  }, []);

  const label = labelFor(stage);
  const pct = Math.min(100, Math.round((stage / 9) * 100));

  return (
    <motion.div
      initial={reduce ? false : { opacity: 0, y: 16, scale: 0.98 }}
      animate={{ opacity: 1, y: 0, scale: 1 }}
      transition={{ duration: 0.6, ease: [0.16, 1, 0.3, 1] }}
      className="relative mx-auto w-full max-w-[560px] border border-white/12 bg-black/60 text-white shadow-[0_24px_80px_rgba(0,0,0,0.6)] backdrop-blur-xl"
    >
      <div className="flex items-center justify-between gap-4 border-b border-white/10 px-5 py-3">
        <div className="flex items-center gap-2">
          <span className="h-2 w-2 rounded-full bg-white/80" />
          <span className="h-2 w-2 rounded-full bg-white/25" />
          <span className="h-2 w-2 rounded-full bg-white/25" />
        </div>
        <span className="font-mono text-[11px] tracking-[0.2em] text-white/50">INSTALLING</span>
        <span className="font-mono text-[11px] text-white/60">
          {pct}% · {elapsed}s
        </span>
      </div>

      <div className="px-6 py-8 text-center sm:px-8">
        <div className="mx-auto grid h-14 w-14 place-items-center border border-white/15 bg-white/5">
          <span className="grid h-7 w-7 place-items-center rounded-full border border-white/25">
            <span className={`h-2.5 w-2.5 rounded-full bg-white ${reduce ? "" : "animate-ping"}`} />
          </span>
        </div>

        <h1 className="mt-5 text-[22px] font-semibold tracking-[-0.02em]">Place Me is installing</h1>
        <p aria-live="polite" className="mt-2 min-h-[22px] text-[14px] text-white/75" data-attempt={attempt}>
          {label}
        </p>

        <div className="mt-6 h-[3px] w-full overflow-hidden bg-white/10" role="progressbar" aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100}>
          <motion.div
            className="h-full bg-white"
            animate={{ width: `${pct}%` }}
            transition={{ duration: 0.5, ease: [0.16, 1, 0.3, 1] }}
          />
        </div>

        <p className="mt-4 font-mono text-[11px] tracking-[0.08em] text-white/45">Your files stay on this computer.</p>
      </div>
    </motion.div>
  );
}
