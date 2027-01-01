"use client";

/**
 * Deterministic trust-check demo. Runs the same kinds of rules the real
 * Trust page runs (domain/company match, contact pattern, fee demand,
 * deadline plausibility) in the open, one check at a time, with the reason
 * printed next to every verdict. Nothing here is a black-box score.
 */
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { useEffect, useRef, useState } from "react";
import { ArrowClockwise, Check, ShieldCheck, WarningCircle } from "@phosphor-icons/react";
import { Badge, Panel, PanelHead } from "@/components/ui/kit";
import { cn } from "@/lib/utils";

const EASE = [0.22, 1, 0.36, 1] as const;

type Verdict = "pass" | "flag";
type Rule = { label: string; detail: string; verdict: Verdict };

const SCAM_RULES: Rule[] = [
  { label: "Domain matches company", detail: "Listing claims “Nimbus Labs”, but the application domain is unknown-sender.xyz — no match found.", verdict: "flag" },
  { label: "No fee demanded upfront", detail: "The post asks you to pay a “processing fee” before applying. Real employers never charge applicants.", verdict: "flag" },
  { label: "Contact is a company channel", detail: "Replies go to a personal messaging handle, not a company domain.", verdict: "flag" },
  { label: "Salary is plausible", detail: "“₹50,000/week, no experience” for an entry role is far outside the band these feeds report.", verdict: "flag" },
];

const REAL_RULES: Rule[] = [
  { label: "Domain matches company", detail: "Posted via Remotive’s public API; the role links back to the employer’s own careers page.", verdict: "pass" },
  { label: "No fee demanded upfront", detail: "No payment, deposit or “training fee” mentioned anywhere in the listing.", verdict: "pass" },
  { label: "Contact is a company channel", detail: "Applications route to the employer’s tracked application link.", verdict: "pass" },
  { label: "Deadline is stated", detail: "Closes in 3 days — specific, and consistent with the source feed.", verdict: "pass" },
];

export function TrustDemo() {
  const reduce = useReducedMotion();
  const [mode, setMode] = useState<"scam" | "real">("scam");
  const [running, setRunning] = useState(false);
  const [shown, setShown] = useState(0);
  const timer = useRef<number | null>(null);
  const rules = mode === "scam" ? SCAM_RULES : REAL_RULES;
  const flagged = rules.slice(0, shown).some((r) => r.verdict === "flag");
  const done = shown === rules.length;

  useEffect(() => () => { if (timer.current) window.clearInterval(timer.current); }, []);

  function run(nextMode = mode) {
    if (timer.current) window.clearInterval(timer.current);
    setMode(nextMode);
    setShown(0);
    setRunning(true);
    let n = 0;
    const step = reduce ? 60 : 520;
    timer.current = window.setInterval(() => {
      n += 1;
      setShown(n);
      if (n >= 4) {
        if (timer.current) window.clearInterval(timer.current);
        setRunning(false);
      }
    }, step);
  }

  return (
    <Panel>
      <PanelHead label="Trust check · runs in your browser"
        action={<span className="flex gap-1">
          {(["scam", "real"] as const).map((m) => (
            <button key={m} type="button" onClick={() => run(m)} aria-pressed={mode === m}
              className={cn("border px-2.5 py-1.5 font-mono text-[9.5px] uppercase tracking-[0.1em] transition-colors duration-200",
                mode === m ? "border-accent bg-accent text-accent-ink" : "border-line text-ink-3 hover:text-ink")}>
              {m === "scam" ? "Suspicious listing" : "Clean listing"}
            </button>
          ))}
        </span>} />
      <div className="grid md:grid-cols-12">
        <div className="border-b border-line p-4 md:col-span-5 md:border-b-0 md:border-r">
          <p className="gutter">Listing under review</p>
          <p className="mt-3 text-[15px] text-ink">
            {mode === "scam" ? "Earn ₹50,000/week — pay processing fee, start today" : "Backend Engineer Intern"}
          </p>
          <p className="mt-1 font-mono text-[10px] uppercase tracking-[0.12em] text-ink-3">
            {mode === "scam" ? "unknown-sender.xyz · remote" : "Remotive · remote · closes in 3d"}
          </p>
          <motion.button type="button" whileTap={{ scale: 0.97 }} onClick={() => run()} disabled={running}
            className="mt-5 inline-flex h-10 items-center gap-2 border border-accent bg-accent px-4 font-mono text-[11px] uppercase tracking-[0.12em] text-accent-ink transition-transform duration-150 hover:-translate-y-px disabled:opacity-50">
            <ShieldCheck size={14} weight="bold" /> {running ? "Checking…" : "Run trust check"}
          </motion.button>
          <AnimatePresence>
            {done ? (
              <motion.p key={mode + "verdict"} initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} transition={{ duration: 0.3, ease: EASE }}
                className="mt-4 flex items-start gap-2 border border-line bg-raise/60 p-3 text-[12px] leading-relaxed text-ink-2">
                {flagged
                  ? <><WarningCircle size={15} weight="bold" className="mt-0.5 shrink-0 text-ink" /> Verdict: <strong className="text-ink">quarantined.</strong>&nbsp;Flagged listings wait in the review queue — they never reach your pipeline silently.</>
                  : <><Check size={15} weight="bold" className="mt-0.5 shrink-0 text-ink" /> Verdict: <strong className="text-ink">passed every rule.</strong>&nbsp;You can track it, match your documents, and apply with the facts on the table.</>}
              </motion.p>
            ) : null}
          </AnimatePresence>
        </div>
        <ul className="divide-y divide-line md:col-span-7" aria-live="polite">
          {rules.map((rule, i) => {
            const visibleRule = i < shown;
            return (
              <motion.li key={mode + rule.label}
                initial={false}
                animate={{ opacity: visibleRule ? 1 : 0.32, y: visibleRule ? 0 : 4 }}
                transition={{ duration: 0.25, ease: EASE }}
                className="flex items-start gap-3 px-4 py-3.5">
                <span className={cn("mt-0.5 grid h-6 w-6 shrink-0 place-items-center border transition-colors duration-300",
                  visibleRule ? (rule.verdict === "pass" ? "border-accent bg-accent text-accent-ink" : "border-ink bg-ink text-canvas") : "border-line text-ink-3")}>
                  {visibleRule
                    ? (rule.verdict === "pass" ? <Check size={12} weight="bold" /> : <WarningCircle size={12} weight="bold" />)
                    : <span className="mono-num text-[10px]">{i + 1}</span>}
                </span>
                <span className="min-w-0">
                  <span className={cn("block text-[13px]", visibleRule ? "text-ink" : "text-ink-3")}>{rule.label}</span>
                  {visibleRule ? <span className="mt-0.5 block text-[12px] leading-relaxed text-ink-2">{rule.detail}</span> : null}
                </span>
                {visibleRule ? <Badge tone={rule.verdict === "pass" ? "solid" : "line"} className="ml-auto shrink-0">{rule.verdict === "pass" ? "pass" : "flag"}</Badge> : null}
              </motion.li>
            );
          })}
          {!done ? (
            <li className="flex items-center gap-2 px-4 py-3 font-mono text-[10px] uppercase tracking-[0.12em] text-ink-3">
              <ArrowClockwise size={12} className={running && !reduce ? "animate-spin" : undefined} />
              {running ? "rules running in order — no model involved" : "press run — every rule explains itself"}
            </li>
          ) : null}
        </ul>
      </div>
    </Panel>
  );
}
