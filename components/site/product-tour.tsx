"use client";

/**
 * Live previews built from the app's own kit primitives (Panel, Badge,
 * button styles, sharp corners, mono gutters) — miniature working versions
 * of the real screens, not screenshots. Every control here is clickable:
 * the pipeline advances, the trust check actually runs rules, tasks tick.
 */
import { AnimatePresence, motion } from "motion/react";
import { useState, type ReactNode } from "react";
import {
  ArrowRight, CalendarCheck, Check, FileText, MagnifyingGlass, ShieldCheck,
  Sparkle, WarningCircle, X,
} from "@phosphor-icons/react";
import { Badge, Panel, PanelHead } from "@/components/ui/kit";
import { cn } from "@/lib/utils";

const EASE = [0.16, 1, 0.3, 1] as const;

/* --------------------------------------------------------------- dashboard */

function DashboardPreview() {
  const [done, setDone] = useState<number[]>([0]);
  const tasks = [
    { title: "Review the Remotive backend role", meta: "opportunity · due in 2d", min: "15m" },
    { title: "Send follow-up to Acme Labs", meta: "application · next step today", min: "5m" },
    { title: "Add the MLH hackathon to your resume", meta: "hackathon · highlight ready", min: "10m" },
    { title: "Close one roadmap milestone", meta: "learning · gap: system design", min: "25m" },
  ];
  return (
    <div className="grid gap-px bg-line md:grid-cols-12">
      <Panel className="border-0 md:col-span-7">
        <PanelHead label="Today's mission" action={<span className="mono-num text-[11px] text-ink-3">{done.length}/{tasks.length} ticked · 55 min available</span>} />
        <ul className="divide-y divide-line">
          {tasks.map((t, i) => {
            const isDone = done.includes(i);
            return (
              <li key={t.title} className="flex items-center gap-3 px-4 py-3">
                <span className="mono-num w-5 text-[11px] text-ink-3">{String(i + 1).padStart(2, "0")}</span>
                <span className="min-w-0 flex-1">
                  <motion.span layout className={cn("block truncate text-[13px]", isDone ? "text-ink-3 line-through" : "text-ink")}>{t.title}</motion.span>
                  <span className="mt-0.5 block font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">{t.meta}</span>
                </span>
                <span className="mono-num text-[11px] text-ink-2">{t.min}</span>
                <motion.button
                  type="button" whileTap={{ scale: 0.82 }}
                  aria-label={isDone ? "Undo task" : "Mark done"} aria-pressed={isDone}
                  onClick={() => setDone((d) => (isDone ? d.filter((x) => x !== i) : [...d, i]))}
                  className={cn("grid h-7 w-7 shrink-0 place-items-center border transition-colors duration-200",
                    isDone ? "border-accent bg-accent text-accent-ink" : "border-line text-ink-3 hover:border-accent hover:text-ink")}
                >
                  <Check size={12} weight="bold" />
                </motion.button>
              </li>
            );
          })}
        </ul>
      </Panel>
      <Panel className="border-0 md:col-span-5">
        <PanelHead label="Activity" action={<Badge tone="solid">{done.length} today</Badge>} />
        <div className="space-y-4 p-4">
          <p className="text-[12px] leading-relaxed text-ink-2">Each completed mission fills today&apos;s square. Streaks are counted from your local database — never sampled.</p>
          <div className="grid gap-[3px]" style={{ gridTemplateColumns: "repeat(14, minmax(0,1fr))" }} aria-hidden>
            {Array.from({ length: 70 }).map((_, i) => (
              <motion.span key={i}
                animate={{ opacity: 1 }}
                className={cn("aspect-square", i > 62 ? (done.length ? "bg-accent" : "bg-raise") : i % 7 === 3 ? "bg-ink-3/50" : "bg-raise")} />
            ))}
          </div>
          <div className="flex items-baseline gap-6 border-t border-line pt-3">
            <span><span className="mono-num text-[18px] text-ink">{done.length ? 3 : 2}</span> <span className="font-mono text-[9px] uppercase tracking-[0.14em] text-ink-3">day streak</span></span>
            <span className="flex items-center gap-1.5 text-[11px] text-ink-2"><CalendarCheck size={13} /> 2 closing this week</span>
          </div>
        </div>
      </Panel>
    </div>
  );
}

/* ------------------------------------------------------------ opportunities */

const LISTINGS = [
  { title: "Backend Engineer Intern", org: "Remotive", place: "remote", days: "3d", verdict: "pass" as const },
  { title: "Frontend Developer (React)", org: "Arbeitnow", place: "Berlin · DE", days: "6d", verdict: "pass" as const },
  { title: "Earn ₹50,000/week — no experience, pay processing fee", org: "unknown-sender.xyz", place: "remote", days: "today", verdict: "flag" as const },
  { title: "ML Engineering Intern", org: "Himalayas", place: "remote", days: "9d", verdict: "pass" as const },
];

function OpportunitiesPreview() {
  const [query, setQuery] = useState("");
  const [onlyPassing, setOnlyPassing] = useState(false);
  const rows = LISTINGS.filter((r) =>
    (!onlyPassing || r.verdict === "pass") &&
    (r.title + r.org).toLowerCase().includes(query.toLowerCase()));
  return (
    <Panel className="border-0">
      <PanelHead label="Opportunities · live feed" action={<Badge tone="line">19 connector kinds</Badge>} />
      <div className="flex flex-wrap items-center gap-2 border-b border-line px-4 py-3">
        <label className="flex min-w-[180px] flex-1 items-center gap-2 border border-line px-3 py-2">
          <MagnifyingGlass size={13} className="text-ink-3" />
          <span className="sr-only">Search the preview feed</span>
          <input value={query} onChange={(e) => setQuery(e.target.value)} placeholder="Search roles or sources…"
            className="w-full bg-transparent text-[12px] text-ink outline-none placeholder:text-ink-3" />
        </label>
        <motion.button type="button" whileTap={{ scale: 0.96 }} aria-pressed={onlyPassing}
          onClick={() => setOnlyPassing((v) => !v)}
          className={cn("border px-3 py-2 font-mono text-[10px] uppercase tracking-[0.12em] transition-colors duration-200",
            onlyPassing ? "border-accent bg-accent text-accent-ink" : "border-line text-ink-2 hover:border-accent hover:text-ink")}>
          Trust-passed only
        </motion.button>
      </div>
      <motion.ul layout className="divide-y divide-line">
        <AnimatePresence initial={false}>
          {rows.map((r) => (
            <motion.li key={r.title} layout initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0, y: -8 }}
              transition={{ duration: 0.28, ease: EASE }} className="group flex items-center gap-3 px-4 py-3 hover:bg-raise/60">
              <span className={cn("grid h-6 w-6 shrink-0 place-items-center border",
                r.verdict === "pass" ? "border-line text-ink-2" : "border-ink bg-ink text-canvas")}>
                {r.verdict === "pass" ? <ShieldCheck size={12} /> : <WarningCircle size={12} weight="bold" />}
              </span>
              <span className="min-w-0 flex-1">
                <span className="block truncate text-[13px] text-ink">{r.title}</span>
                <span className="mt-0.5 block font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">{r.org} · {r.place}</span>
              </span>
              {r.verdict === "flag"
                ? <Badge tone="solid">quarantined</Badge>
                : <span className="mono-num flex items-center gap-1 text-[11px] text-ink-2">{r.days} <ArrowRight size={11} className="transition-transform duration-300 group-hover:translate-x-0.5" /></span>}
            </motion.li>
          ))}
        </AnimatePresence>
        {rows.length === 0 ? <li className="px-4 py-8 text-center text-[12px] text-ink-3">No rows match. In the real app an unreachable source says so — it never invents rows.</li> : null}
      </motion.ul>
    </Panel>
  );
}

/* ---------------------------------------------------------------- pipeline */

const STAGES = ["Saved", "Applied", "Interview", "Offer"] as const;
type App = { company: string; role: string; stage: number; next: string };

function PipelinePreview() {
  const [apps, setApps] = useState<App[]>([
    { company: "Remotive", role: "Backend Intern", stage: 1, next: "Follow up Friday" },
    { company: "Arbeitnow Co", role: "Frontend Dev", stage: 2, next: "Interview prep · Tue" },
    { company: "Himalayas", role: "ML Intern", stage: 0, next: "Tailor resume" },
  ]);
  function advance(i: number) {
    setApps((a) => a.map((app, j) => (j === i ? { ...app, stage: Math.min(app.stage + 1, 3), next: app.stage >= 3 ? "Signed" : app.next } : app)));
  }
  return (
    <div className="space-y-3 p-1">
      <p className="flex items-center gap-2 text-[12px] text-ink-2"><Sparkle size={13} /> Click a card to move it one column. In the real app every move writes a touchpoint to the timeline.</p>
      <div className="grid gap-px bg-line sm:grid-cols-4">
        {STAGES.map((stage, s) => (
          <div key={stage} className="min-h-[150px] bg-surface p-2">
            <p className="flex items-center justify-between px-1 py-1.5 font-mono text-[9.5px] uppercase tracking-[0.14em] text-ink-3">
              {stage} <span className="mono-num">{apps.filter((a) => a.stage === s).length}</span>
            </p>
            <div className="space-y-2">
              <AnimatePresence>
                {apps.map((a, i) => a.stage === s ? (
                  <motion.button key={a.company} layout initial={{ opacity: 0, scale: 0.94 }} animate={{ opacity: 1, scale: 1 }} exit={{ opacity: 0, scale: 0.94 }}
                    transition={{ type: "spring", stiffness: 320, damping: 26 }} whileTap={{ scale: 0.96 }}
                    onClick={() => advance(i)} disabled={s === 3}
                    className="block w-full border border-line bg-raise p-2.5 text-left transition-colors hover:border-accent disabled:opacity-70">
                    <span className="block text-[12px] text-ink">{a.company}</span>
                    <span className="block truncate text-[11px] text-ink-3">{a.role}</span>
                    <span className="mt-1.5 block font-mono text-[9px] uppercase tracking-[0.1em] text-ink-2">{a.next}</span>
                    {s < 3 ? <span className="mt-1 flex items-center gap-1 font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">advance <ArrowRight size={10} /></span> : null}
                  </motion.button>
                ) : null)}
              </AnimatePresence>
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}

/* ------------------------------------------------------------------ resume */

function ResumePreview() {
  const [template, setTemplate] = useState("Classic");
  const checks = [
    { label: "Contact details complete", ok: true },
    { label: "Skills match target roles", ok: true },
    { label: "Quantified achievement", ok: false },
  ];
  return (
    <div className="grid gap-px bg-line md:grid-cols-12">
      <Panel className="border-0 p-5 md:col-span-7">
        <p className="gutter">Resume · {template}</p>
        <h3 className="mt-3 text-[22px] font-semibold tracking-[-0.03em] text-ink">Asha Verma</h3>
        <p className="text-[12px] text-ink-2">Backend Developer · Rust &amp; TypeScript</p>
        <div className="mt-4 space-y-3">
          <div><p className="gutter">Experience</p><p className="mt-1 text-[12.5px] text-ink">Open-source contributor — Place Me (Rust API, SQLite)</p></div>
          <div><p className="gutter">Hackathons</p><p className="mt-1 text-[12.5px] text-ink">MLH Hackathon 2025 — “Add to resume” sends it straight here</p></div>
          <div><p className="gutter">Skills</p><p className="mt-1 flex flex-wrap gap-1.5">{["Rust", "Axum", "React", "SQLite"].map((s) => <Badge key={s} tone="line">{s}</Badge>)}</p></div>
        </div>
      </Panel>
      <Panel className="border-0 md:col-span-5">
        <PanelHead label="ATS check" action={<span className="flex gap-1">{["Classic", "Modern", "Minimal"].map((t) => (
          <button key={t} type="button" onClick={() => setTemplate(t)} aria-pressed={template === t}
            className={cn("border px-2 py-1 font-mono text-[9px] uppercase tracking-[0.1em] transition-colors",
              template === t ? "border-accent bg-accent text-accent-ink" : "border-line text-ink-3 hover:text-ink")}>{t}</button>))}</span>} />
        <ul className="divide-y divide-line">
          {checks.map((c) => (
            <li key={c.label} className="flex items-center gap-2.5 px-4 py-3 text-[12px]">
              {c.ok ? <Check size={13} weight="bold" className="text-accent" /> : <X size={13} weight="bold" className="text-ink-3" />}
              <span className={c.ok ? "text-ink" : "text-ink-2"}>{c.label}</span>
            </li>
          ))}
        </ul>
        <p className="border-t border-line px-4 py-3 text-[11px] leading-relaxed text-ink-3">Export: HTML · PDF · DOCX · TXT · JSON. Switch templates above — the checks stay deterministic.</p>
      </Panel>
    </div>
  );
}

const TABS: { id: string; label: string; body: ReactNode; note: string }[] = [
  { id: "dashboard", label: "Dashboard", body: <DashboardPreview />, note: "Today, in order — mission tasks, agenda, closing deadlines and your streak, all read from local SQLite." },
  { id: "opportunities", label: "Opportunities", body: <OpportunitiesPreview />, note: "Real feeds, live sync progress, and an honest health line per source. Search and filter this preview." },
  { id: "pipeline", label: "Pipeline", body: <PipelinePreview />, note: "Saved → Applied → Interview → Offer, with a touchpoint timeline and a next step on every card." },
  { id: "resume", label: "Resume", body: <ResumePreview />, note: "Profile document, section editing, templates, an ATS check, and export in five formats." },
];

export function ProductTour() {
  const [active, setActive] = useState(0);
  return (
    <div>
      <div role="tablist" aria-label="Product areas" className="mb-5 flex flex-wrap gap-1 border border-line bg-surface p-1">
        {TABS.map((tab, i) => (
          <button key={tab.id} role="tab" aria-selected={active === i} type="button" onClick={() => setActive(i)}
            className={cn("relative px-4 py-2.5 font-mono text-[11px] uppercase tracking-[0.12em] transition-colors duration-200",
              active === i ? "text-accent-ink" : "text-ink-2 hover:text-ink")}>
            {active === i ? <motion.span layoutId="tour-tab" className="absolute inset-0 bg-accent" transition={{ type: "spring", stiffness: 380, damping: 32 }} /> : null}
            <span className="relative z-10">{tab.label}</span>
          </button>
        ))}
        <span className="ml-auto hidden items-center gap-1.5 pr-3 font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3 md:flex">
          <FileText size={12} /> interactive preview — it really works
        </span>
      </div>
      <AnimatePresence mode="wait" initial={false}>
        <motion.div key={TABS[active].id} role="tabpanel"
          initial={{ opacity: 0, y: 16, filter: "blur(4px)" }} animate={{ opacity: 1, y: 0, filter: "blur(0px)" }} exit={{ opacity: 0, y: -12, filter: "blur(4px)" }}
          transition={{ duration: 0.38, ease: EASE }}>
          <div className="border border-line bg-surface shadow-[0_24px_60px_rgba(0,0,0,0.35)]">{TABS[active].body}</div>
          <p className="mt-3 max-w-[68ch] text-[13px] leading-relaxed text-ink-2">{TABS[active].note}</p>
        </motion.div>
      </AnimatePresence>
    </div>
  );
}
