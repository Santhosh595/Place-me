"use client";

/**
 * Place Me — marketing site + slide deck. Route: /site
 *
 * Design read: premium product landing for students & developers, in Place
 * Me's own monochrome Geist system (sharp corners, hairline rules, one
 * accent = contrast itself). Variance 8 / Motion 8 / Density 4.
 * Skills applied: design-taste-frontend, high-end-visual-design,
 * apple-design (springs, velocity handoff, reduced motion), slides,
 * ui-ux-pro-max, impeccable (persuade mode), emil-design-eng /
 * animate / choreograph, hallmark floor, unslop monochrome.
 * One CTA intent everywhere: "Install Place Me".
 */
import {
  AnimatePresence, motion, useMotionValue, useReducedMotion, useScroll,
  useSpring, useTransform, useMotionValueEvent,
} from "motion/react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  ArrowDown, ArrowUpRight, Check, Copy, Database, DeviceMobile, FileText,
  Lock, MagnifyingGlass, MapTrifold, Play, ShieldCheck, Sparkle, X,
} from "@phosphor-icons/react";
import { ProductTour } from "@/components/site/product-tour";
import { TrustDemo } from "@/components/site/trust-demo";
import { CavemanCorner } from "@/components/site/caveman";
import { SlideDeck } from "@/components/site/slide-deck";
import { SiteCursor } from "@/components/site/cursor";
import { ThemeToggle } from "@/components/site/theme-toggle";
import { Badge } from "@/components/ui/kit";
import { cn } from "@/lib/utils";
import Link from "next/link";

const EASE = [0.16, 1, 0.3, 1] as const;
const INSTALL_LINUX = "curl -fsSL https://raw.githubusercontent.com/Santhosh595/place-me/main/install.sh | bash";
const INSTALL_WIN = 'powershell -NoProfile -ExecutionPolicy Bypass -Command "iwr -useb https://raw.githubusercontent.com/Santhosh595/place-me/main/install.ps1 | iex"';

/* ------------------------------------------------------------ primitives */

function Reveal({ children, delay = 0, className }: { children: ReactNode; delay?: number; className?: string }) {
  const reduce = useReducedMotion();
  return (
    <motion.div className={className}
      initial={reduce ? false : { opacity: 0, y: 28, filter: "blur(6px)" }}
      whileInView={{ opacity: 1, y: 0, filter: "blur(0px)" }}
      viewport={{ once: true, amount: 0.25 }}
      transition={{ duration: reduce ? 0.15 : 0.7, delay, ease: EASE }}>
      {children}
    </motion.div>
  );
}

/** Magnetic press: follows the pointer on motion values, springs home. */
function Magnetic({ children }: { children: ReactNode }) {
  const reduce = useReducedMotion();
  const ref = useRef<HTMLDivElement>(null);
  const mx = useMotionValue(0);
  const my = useMotionValue(0);
  const sx = useSpring(mx, { stiffness: 180, damping: 16, mass: 0.4 });
  const sy = useSpring(my, { stiffness: 180, damping: 16, mass: 0.4 });
  function onMove(e: React.PointerEvent) {
    if (reduce || !ref.current) return;
    const r = ref.current.getBoundingClientRect();
    mx.set(((e.clientX - r.left) / r.width - 0.5) * 10);
    my.set(((e.clientY - r.top) / r.height - 0.5) * 8);
  }
  return (
    <motion.div ref={ref} style={{ x: sx, y: sy }} onPointerMove={onMove}
      onPointerLeave={() => { mx.set(0); my.set(0); }} className="inline-block">
      {children}
    </motion.div>
  );
}

function PrimaryCta({ href = "#install", label = "Install Place Me" }: { href?: string; label?: string }) {
  return (
    <Magnetic>
      <motion.a href={href} whileTap={{ scale: 0.96 }}
        className="group inline-flex h-12 items-center gap-3 border border-accent bg-accent pl-5 pr-2 font-mono text-[12px] uppercase tracking-[0.14em] text-accent-ink transition-transform duration-200 hover:-translate-y-0.5">
        {label}
        <span className="grid h-8 w-8 place-items-center bg-accent-ink/10 transition-transform duration-300 group-hover:translate-x-0.5 group-hover:-translate-y-px">
          <ArrowUpRight size={14} weight="bold" />
        </span>
      </motion.a>
    </Magnetic>
  );
}

/** Handwritten margin note with a curved red-pencil arrow. */
function MarginNote({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <div aria-hidden className={cn("pointer-events-none flex items-center gap-2 text-(--sketch-red)", className)}>
      <svg viewBox="0 0 54 24" className="h-5 w-11 shrink-0 -scale-x-100" fill="none">
        <motion.path d="M4 4 Q26 20 46 10 M40 4 L47 10 L41 17" stroke="var(--sketch-red)" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round"
          initial={{ pathLength: 0 }} whileInView={{ pathLength: 1 }} viewport={{ once: true }} transition={{ duration: 0.7, ease: "easeOut" }} />
      </svg>
      <span className="font-hand -rotate-2 text-[22px] leading-none">{children}</span>
    </div>
  );
}

/** Torn-paper divider: a wobbly pencil line that draws itself in. */
function TornDivider() {
  return (
    <div aria-hidden className="mx-auto w-full max-w-[1400px] px-5 sm:px-8">
      <svg viewBox="0 0 1200 18" preserveAspectRatio="none" className="h-[14px] w-full">
        <motion.path d="M2 10 Q90 3 180 9 T360 8 T540 11 T720 7 T900 10 T1080 8 T1198 10" fill="none"
          stroke="var(--sketch-ink)" strokeWidth="1.6" opacity="0.35" strokeLinecap="round"
          initial={{ pathLength: 0 }} whileInView={{ pathLength: 1 }} viewport={{ once: true, amount: 0.8 }} transition={{ duration: 1.1, ease: "easeOut" }} />
      </svg>
    </div>
  );
}

/** Translucent tape strip holding a corner down, sketchbook-style. */
function Tape({ className }: { className?: string }) {
  return <span aria-hidden className={cn("absolute z-10 h-6 w-20 opacity-70 backdrop-blur-[1px]", className)}
    style={{ backgroundColor: "rgba(216,201,90,0.38)", clipPath: "polygon(3% 8%, 97% 0%, 100% 88%, 0% 100%)" }} />;
}

function SectionHead({ title, body }: { title: ReactNode; body: string }) {
  return (
    <Reveal>
      <h2 className="font-hand max-w-[20ch] text-5xl font-semibold leading-[1.05] tracking-[-0.01em] text-ink sm:text-6xl">{title}</h2>
      <p className="mt-4 max-w-[62ch] text-base leading-relaxed text-ink-2">{body}</p>
    </Reveal>
  );
}

/* ------------------------------------------------------------------ page */

export default function SitePage() {
  const reduce = useReducedMotion();
  const [deckOpen, setDeckOpen] = useState(false);
  const [menuOpen, setMenuOpen] = useState(false);
  const [platform, setPlatform] = useState<"linux" | "windows">("linux");
  const [copied, setCopied] = useState(false);
  const [faq, setFaq] = useState<number | null>(0);
  const [marqueePaused, setMarqueePaused] = useState(false);
  const [showTop, setShowTop] = useState(false);
  const [night, setNight] = useState(false);
  const [themeAnimating, setThemeAnimating] = useState(false);

  useEffect(() => {
    try { setNight(window.localStorage.getItem("place-me-site-mode") === "night"); } catch { /* default paper */ }
  }, []);

  function toggleNight(next: boolean) {
    setNight(next);
    setThemeAnimating(true);
    try { window.localStorage.setItem("place-me-site-mode", next ? "night" : "paper"); } catch { /* session-only */ }
    window.setTimeout(() => setThemeAnimating(false), 650);
  }

  const { scrollYProgress } = useScroll();
  const progress = useSpring(scrollYProgress, { stiffness: 90, damping: 26, mass: 0.4 });
  useMotionValueEvent(scrollYProgress, "change", (v) => setShowTop(v > 0.12));
  const heroRef = useRef<HTMLElement>(null);
  const { scrollYProgress: heroP } = useScroll({ target: heroRef, offset: ["start start", "end start"] });
  const videoY = useTransform(heroP, (v) => (reduce ? 0 : v * 60));
  const heroFade = useTransform(heroP, (v) => (reduce ? 1 : 1 - v * 0.55));

  useEffect(() => {
    if (!copied) return;
    const t = window.setTimeout(() => setCopied(false), 2200);
    return () => window.clearTimeout(t);
  }, [copied]);

  async function copyInstall() {
    try {
      await navigator.clipboard.writeText(platform === "linux" ? INSTALL_LINUX : INSTALL_WIN);
      setCopied(true);
    } catch { setCopied(false); }
  }

  const navLinks = [
    ["Caveman", "#caveman"], ["Tour", "#tour"], ["Trust", "#trust"], ["How it works", "#how"], ["Install", "#install"],
  ] as const;

  return (
    <div data-site data-mode={night ? "night" : "paper"} className={cn("min-h-[100dvh] overflow-x-clip bg-canvas text-ink", themeAnimating && "theme-anim")}>
      <SiteCursor night={night} />
      <motion.div style={{ scaleX: progress }} className="fixed inset-x-0 top-0 z-[70] h-[3px] origin-left bg-accent" aria-hidden />

      {/* floating island nav */}
      <motion.header initial={{ y: -32, opacity: 0 }} animate={{ y: 0, opacity: 1 }} transition={{ duration: 0.7, ease: EASE }}
        className="fixed inset-x-0 top-4 z-[60] flex justify-center px-4">
        <nav aria-label="Site" className="flex w-full max-w-4xl items-center gap-1 border border-line bg-canvas/70 px-3 py-2 backdrop-blur-xl sm:px-4">
          <a href="#top" className="flex items-baseline gap-1.5 pr-2" aria-label="Place Me home">
            <span className="text-[15px] font-semibold tracking-[-0.04em]">PLACE</span>
            <span className="font-mono text-[10px] tracking-[0.24em] text-ink-3">ME</span>
          </a>
          <span className="hidden h-4 w-px bg-line sm:block" aria-hidden />
          <div className="hidden items-center md:flex">
            {navLinks.map(([label, href]) => (
              <motion.a key={href} href={href} whileTap={{ scale: 0.94 }}
                className="px-3 py-2 font-mono text-[10.5px] uppercase tracking-[0.12em] text-ink-2 transition-colors hover:text-ink">
                {label}
              </motion.a>
            ))}
          </div>
          <div className="ml-auto flex items-center gap-2">
            <span className="hidden items-center gap-1.5 lg:flex"><span className="font-hand -rotate-3 text-[17px] leading-none text-(--sketch-red)">night?</span><ThemeToggle night={night} onToggle={toggleNight} /></span><span className="lg:hidden"><ThemeToggle night={night} onToggle={toggleNight} /></span>
            <button type="button" onClick={() => setDeckOpen(true)} aria-label="Open slide deck"
              className="hidden h-9 items-center gap-2 border border-line px-3 font-mono text-[10.5px] uppercase tracking-[0.12em] text-ink-2 transition-colors hover:border-accent hover:text-ink sm:flex">
              <Play size={11} weight="fill" /> Slides
            </button>
            <motion.a href="#install" whileTap={{ scale: 0.95 }}
              className="inline-flex h-9 items-center border border-accent bg-accent px-3.5 font-mono text-[10.5px] uppercase tracking-[0.12em] text-accent-ink">
              Install
            </motion.a>
            <button type="button" onClick={() => setMenuOpen((v) => !v)} aria-expanded={menuOpen} aria-label="Toggle menu"
              className="relative grid h-9 w-9 place-items-center border border-line md:hidden">
              <motion.span animate={menuOpen ? { rotate: 45, y: 3 } : { rotate: 0, y: -1 }} className="absolute h-px w-4 bg-ink" />
              <motion.span animate={menuOpen ? { rotate: -45, y: -3 } : { rotate: 0, y: 3 }} className="absolute h-px w-4 bg-ink" />
            </button>
          </div>
        </nav>
      </motion.header>
      <AnimatePresence>
        {menuOpen ? (
          <motion.div initial={{ opacity: 0, y: -8 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0, y: -8 }} transition={{ duration: 0.25, ease: EASE }}
            className="fixed inset-x-4 top-[76px] z-[59] border border-line bg-canvas/95 p-2 backdrop-blur-xl md:hidden">
            {navLinks.map(([label, href], i) => (
              <motion.a key={href} href={href} onClick={() => setMenuOpen(false)}
                initial={{ opacity: 0, y: 10 }} animate={{ opacity: 1, y: 0 }} transition={{ delay: 0.05 * i, duration: 0.3, ease: EASE }}
                className="flex items-center justify-between px-3 py-3 text-[15px] text-ink hover:bg-raise">
                {label} <ArrowUpRight size={14} className="text-ink-3" />
              </motion.a>
            ))}
            <button type="button" onClick={() => { setMenuOpen(false); setDeckOpen(true); }} className="flex w-full items-center justify-between px-3 py-3 text-[15px] text-ink hover:bg-raise">
              Slide deck <Play size={13} weight="fill" className="text-ink-3" />
            </button>
          </motion.div>
        ) : null}
      </AnimatePresence>

      <main id="top">
        {/* ---------------------------------------------------------- hero */}
        <section ref={heroRef} className="relative px-5 pb-16 pt-32 sm:px-8 lg:pt-36">
          <div className="mx-auto grid w-full max-w-[1400px] items-center gap-12 lg:grid-cols-12">
            <motion.div style={{ opacity: heroFade }} className="lg:col-span-5">
              <motion.div initial="hidden" animate="show" variants={{ hidden: {}, show: { transition: { staggerChildren: 0.09 } } }}>
                {[
                  <Badge key="b" tone="line" className="-rotate-2 border-(--sketch-red) font-hand text-[14px] normal-case tracking-normal text-(--sketch-red)"><Sparkle size={11} /> Local-first · No telemetry · MIT</Badge>,
                  <motion.h1 key="h" variants={{ hidden: { opacity: 0, y: 34, filter: "blur(8px)" }, show: { opacity: 1, y: 0, filter: "blur(0px)", transition: { duration: 0.85, ease: EASE } } }}
                    className="font-hand mt-6 text-[52px] font-semibold leading-[1.05] tracking-[-0.01em] sm:text-[72px]">
                    Your job search.<br />One <span className="font-semibold">private</span> workspace.
                  </motion.h1>,
                  <motion.p key="p" variants={{ hidden: { opacity: 0, y: 24 }, show: { opacity: 1, y: 0, transition: { duration: 0.7, ease: EASE } } }}
                    className="mt-5 max-w-[46ch] text-lg leading-relaxed text-ink-2">
                    Real opportunities, an explainable scam check, applications, deadlines, documents, a resume builder and a learning plan — on your machine, in one SQLite database.
                  </motion.p>,
                  <motion.div key="c" variants={{ hidden: { opacity: 0, y: 20 }, show: { opacity: 1, y: 0, transition: { duration: 0.7, ease: EASE } } }} className="mt-8 flex flex-wrap items-center gap-3">
                    <PrimaryCta />
                    <button type="button" onClick={() => setDeckOpen(true)}
                      className="group inline-flex h-12 items-center gap-2.5 border border-line-strong px-5 font-mono text-[12px] uppercase tracking-[0.14em] text-ink transition-colors hover:border-accent active:translate-y-px">
                      <Play size={12} weight="fill" className="transition-transform duration-300 group-hover:scale-125" />
                      Open the slides
                    </button>
                  </motion.div>,
                ]}
              </motion.div>
              <dl className="mt-10 grid max-w-md grid-cols-3 gap-4 border-t border-line pt-6">
                {[["19", "connector kinds"], ["12", "read-only MCP tools"], ["0", "trackers, ever"]].map(([n, l]) => (
                  <div key={l}>
                    <dt className="sr-only">{l}</dt>
                    <dd className="font-hand text-4xl font-semibold leading-none">{n}</dd>
                    <dd className="mt-1 text-[11px] leading-snug text-ink-3">{l}</dd>
                  </div>
                ))}
              </dl>
            </motion.div>

            <motion.div style={{ y: videoY }} className="lg:col-span-7">
              <motion.div initial={{ opacity: 0, y: 48, rotateX: 6 }} animate={{ opacity: 1, y: 0, rotateX: 0 }}
                transition={{ duration: 1, delay: 0.25, ease: EASE }} className="[perspective:1200px]">
                <div className="border border-line bg-surface/60 p-1.5 shadow-[0_40px_90px_rgba(0,0,0,0.45)]">
                  <div className="relative overflow-hidden border border-line">
                    <Tape className="-left-3 -top-1 -rotate-45" />
                    <Tape className="-right-3 -top-1 rotate-45" />
                    <video src="/site/promo-v3.mp4" autoPlay muted loop playsInline preload="metadata"
                      className="aspect-video w-full object-cover" aria-label="Place Me product film" />
                    <span className="absolute bottom-3 left-3 flex items-center gap-2 border border-line bg-canvas/80 px-2.5 py-1.5 font-mono text-[9.5px] uppercase tracking-[0.14em] text-ink backdrop-blur">
                      <span className="h-1.5 w-1.5 animate-pulse bg-accent" aria-hidden /> the real app, filmed
                    </span>
                    <span className="absolute right-3 top-3 border border-line bg-canvas/80 px-2.5 py-1.5 font-mono text-[9.5px] uppercase tracking-[0.14em] text-ink-2 backdrop-blur">127.0.0.1 · local</span>
                  </div>
                </div>
                <motion.p initial={{ opacity: 0 }} animate={{ opacity: 1 }} transition={{ delay: 0.9, duration: 0.6 }}
                  className="mt-3 flex items-center gap-2 font-mono text-[10px] uppercase tracking-[0.14em] text-ink-3">
                  <ArrowDown size={12} className={reduce ? undefined : "animate-bounce"} /> Scroll — or click through the working previews below
                </motion.p>
              </motion.div>
            </motion.div>
          </div>
        </section>

        {/* connector marquee — the one marquee on the page */}
        <section aria-label="Public sources Place Me can sync" className="border-y border-line py-5" onMouseEnter={() => setMarqueePaused(true)} onMouseLeave={() => setMarqueePaused(false)}>
          <div className="relative overflow-hidden [mask-image:linear-gradient(90deg,transparent,black_12%,black_88%,transparent)]">
            <motion.div animate={reduce || marqueePaused ? undefined : { x: ["0%", "-50%"] }} transition={{ duration: 36, repeat: Infinity, ease: "linear" }}
              className="flex w-max items-center gap-10 pr-10">
              {[...["Remotive", "Arbeitnow", "Remote OK", "Jobicy", "Himalayas", "Working Nomads", "Devfolio", "MLH", "Internshala", "8 public RSS feeds"], ...["Remotive", "Arbeitnow", "Remote OK", "Jobicy", "Himalayas", "Working Nomads", "Devfolio", "MLH", "Internshala", "8 public RSS feeds"]]
                .map((name, i) => (
                  <span key={i} className="flex items-center gap-10 whitespace-nowrap text-[15px] font-medium tracking-[-0.01em] text-ink-2">
                    {name} <span className="h-1 w-1 bg-ink-3" aria-hidden />
                  </span>
                ))}
            </motion.div>
          </div>
        </section>

        {/* --------------------------------------------------- funnel steps */}
        <section className="px-5 py-24 sm:px-8 sm:py-32">
          <div className="mx-auto max-w-[1400px]">
            <SectionHead title={<>Scatter is the bug.<br />Place Me is the fix.</>} body="Students do not lose offers because they lack talent. They lose them in forty browser tabs, a spreadsheet nobody trusts, and a scam listing that looked real. Three moves fix it." />
            <div className="mt-12 grid gap-px border border-line bg-line md:grid-cols-3">
              {[
                { n: "01", icon: <MagnifyingGlass size={18} />, t: "Find, from real feeds", b: "One-click setup creates the public student feeds and syncs them with live per-source progress. If a source fails, you see the failure and its consecutive count — never invented rows." },
                { n: "02", icon: <ShieldCheck size={18} />, t: "Verify, deterministically", b: "Every listing passes explainable rules: domain and company match, fee demands, contact channel, deadline plausibility. Failures wait in a quarantine queue instead of your pipeline." },
                { n: "03", icon: <MapTrifold size={18} />, t: "Close the gaps", b: "Openings expose skill gaps. The roadmap turns them into milestones, resources into a plan, and hackathons into resume lines — with one explicit “Add to resume” click." },
              ].map((s, i) => (
                <Reveal key={s.n} delay={i * 0.08} className="bg-surface">
                  <motion.article whileHover={reduce ? undefined : { y: -4 }} transition={{ type: "spring", stiffness: 260, damping: 22 }} className="group h-full p-6 sm:p-8" data-cursor>
                    <div className="flex items-start justify-between">
                      <span className="grid h-11 w-11 place-items-center border border-line text-ink transition-colors duration-300 group-hover:border-accent group-hover:bg-accent group-hover:text-accent-ink">{s.icon}</span>
                      <span className="mono-num text-[13px] text-ink-3">{s.n}</span>
                    </div>
                    <h3 className="font-hand mt-6 text-[28px] font-semibold leading-tight tracking-[-0.01em]">{s.t}</h3>
                    <p className="mt-2.5 text-[14px] leading-relaxed text-ink-2">{s.b}</p>
                  </motion.article>
                </Reveal>
              ))}
            </div>
          </div>
        </section>

        {/* --------------------------------------------------- caveman corner */}
        <section id="caveman" className="scroll-mt-24 border-t border-line px-5 py-24 sm:px-8 sm:py-32">
          <div className="mx-auto max-w-[1400px]">
            <SectionHead title={<>Caveman explain.<br />No hard words.</>} body="Everything Place Me does, retold the simple way — eight rocks, eight pictures. Tap through the story, or let the caveman read it out loud. If you understand the rocks, you understand the whole product." />
            <MarginNote className="mb-4 ml-2 mt-8">listen mode: sound on. ug.</MarginNote>
            <Reveal><CavemanCorner /></Reveal>
          </div>
        </section>

        {/* ------------------------------------------------------- product tour */}
        <section id="tour" className="scroll-mt-24 border-t border-line px-5 py-24 sm:px-8 sm:py-32">
          <div className="mx-auto max-w-[1400px]">
            <SectionHead title="Touch the real screens." body="These are working miniatures of the actual product, built from its own components. Tick tasks, search the feed, advance the pipeline, switch resume templates — then open the real app and it behaves the same way." />
            <MarginNote className="mb-4 ml-2">try clicking everything — it all works ↓</MarginNote>
            <Reveal className="mt-10"><ProductTour /></Reveal>
            <Reveal delay={0.1}>
              <p className="mt-4 font-mono text-[10px] uppercase tracking-[0.14em] text-ink-3">
                Also inside: Calendar · Workspace documents · Learning &amp; gap analysis · Insights · Copilot · Doctor · Updates
              </p>
            </Reveal>
          </div>
        </section>

        {/* ---------------------------------------------------- sticky stack */}
        <section className="border-t border-line px-5 py-24 sm:px-8 sm:py-32" aria-label="Your whole search, one place">
          <div className="mx-auto max-w-[1400px]">
            <SectionHead title="Your whole search, one place." body="Keep scrolling — each area stacks and hands over to the next, the way the pipeline does." />
            <div className="mt-14">
              {[
                { icon: <FileText size={16} />, t: "Documents that match", b: "Upload documents, keep extracted text, and see exactly which job-description requirements each file satisfies — before you apply, not after a rejection.", tag: "Workspace" },
                { icon: <Sparkle size={16} />, t: "A resume that exports anywhere", b: "Profile document, section editing, templates, a deterministic ATS check, and export to HTML, PDF, DOCX, TXT or JSON. Hackathons join it with one deliberate click.", tag: "Resume" },
                { icon: <MapTrifold size={16} />, t: "A roadmap built from gaps", b: "Skills, evidence links and gap analysis become milestones and templates. Resources — courses, articles, videos, repos, books — sit beside the plan they serve.", tag: "Learning" },
                { icon: <Database size={16} />, t: "Insights from real runs", b: "An activity heatmap and totals computed from actual source runs and completed missions. If nothing has happened yet, the panel says so.", tag: "Insights" },
              ].map((c, i, arr) => (
                <div key={c.t} className="sticky" style={{ top: `calc(96px + ${i * 14}px)` }}>
                  <Reveal>
                    <motion.article
                      whileHover={reduce ? undefined : { y: -3 }}
                      className="relative mb-8 flex flex-col gap-4 border border-line bg-canvas p-6 sm:flex-row sm:items-center sm:gap-8 sm:p-8"
                      style={{ rotate: [-0.5, 0.4, -0.3, 0.5][i % 4], marginBottom: i === arr.length - 1 ? 0 : undefined }} data-cursor>
                      <Tape className="-top-2 left-8 -rotate-3" />
                      <span className="font-hand text-[26px] font-semibold leading-none text-(--sketch-red)">{i + 1}.</span>
                      <span className="grid h-12 w-12 shrink-0 place-items-center border border-line">{c.icon}</span>
                      <div className="min-w-0 flex-1">
                        <h3 className="font-hand text-[32px] font-semibold leading-tight tracking-[-0.01em]">{c.t}</h3>
                        <p className="mt-1.5 max-w-[62ch] text-[14px] leading-relaxed text-ink-2">{c.b}</p>
                      </div>
                      <Badge tone="line">{c.tag}</Badge>
                    </motion.article>
                  </Reveal>
                </div>
              ))}
            </div>
          </div>
        </section>

        {/* ------------------------------------------------------------ trust */}
        <section id="trust" className="scroll-mt-24 border-t border-line px-5 py-24 sm:px-8 sm:py-32">
          <div className="mx-auto grid max-w-[1400px] gap-10 lg:grid-cols-12">
            <div className="lg:col-span-4">
              <SectionHead title="No black-box score. Ever." body="The trust check is deterministic rules with written reasons. Run it on a suspicious listing and a clean one — same rules, opposite verdicts, every reason printed." />
              <Reveal delay={0.1}>
                <ul className="mt-8 space-y-3 text-[14px] leading-relaxed text-ink-2">
                  {[
                    "Domain and company mismatch checks",
                    "A quarantine queue you review by hand",
                    "Failures reported per source, never hidden",
                    "No model call until you configure a provider and consent",
                  ].map((line) => (
                    <li key={line} className="flex gap-2.5"><Check size={15} weight="bold" className="mt-1 shrink-0" />{line}</li>
                  ))}
                </ul>
              </Reveal>
            </div>
            <div><MarginNote className="mb-4 ml-2">no black box, promise — run it ↑</MarginNote><Reveal className="lg:col-span-8"><TrustDemo /></Reveal></div>
          </div>
        </section>

        {/* -------------------------------------------------------- how it works */}
        <section id="how" className="scroll-mt-24 border-t border-line px-5 py-24 sm:px-8 sm:py-32">
          <div className="mx-auto max-w-[1400px]">
            <SectionHead title="Two processes. One database." body="A Rust backend and a Next.js frontend on your machine. Nothing leaves the loopback boundary unless you enable it." />
            <Reveal className="mt-12">
              <div className="grid items-stretch gap-px border border-line bg-line lg:grid-cols-[1fr_auto_1fr_auto_1fr_auto_1fr]">
                {[
                  { icon: <DeviceMobile size={18} />, t: "Browser / phone PWA", b: "The interface. Phone access is opt-in, through Tailscale Serve on your own tailnet — never a public funnel." },
                  { icon: <Sparkle size={18} />, t: "Next.js frontend :3000", b: "The production UI, talking to the backend through one /api/* rewrite. No mock transport ships." },
                  { icon: <Database size={18} />, t: "Rust API :4000 · SQLite", b: "Axum API, connectors, trust rules, scheduling, resume rendering and agent tools. One local file, mode 600." },
                  { icon: <Lock size={18} />, t: "MCP, read-only", b: "12 tools for Claude or ChatGPT. No write tool, no outbound request, and your identity fields are never sent." },
                ].map((node, i, a) => (
                  <div key={node.t} className="contents">
                    <motion.div initial={{ opacity: 0, y: 18 }} whileInView={{ opacity: 1, y: 0 }} viewport={{ once: true, amount: 0.4 }}
                      transition={{ delay: i * 0.12, duration: 0.55, ease: EASE }}
                      className="bg-surface p-5" data-cursor>
                      <span className="grid h-10 w-10 place-items-center border border-line">{node.icon}</span>
                      <h3 className="mt-4 text-[15px] font-medium tracking-[-0.01em]">{node.t}</h3>
                      <p className="mt-1.5 text-[12.5px] leading-relaxed text-ink-2">{node.b}</p>
                    </motion.div>
                    {i < a.length - 1 ? (
                      <div className="hidden items-center justify-center bg-line lg:flex" aria-hidden>
                        <motion.span animate={reduce ? undefined : { x: [0, 6, 0] }} transition={{ duration: 1.6, repeat: Infinity, ease: "easeInOut" }} className="bg-line px-0">
                          <ArrowUpRight size={16} className="rotate-45 text-ink-3" />
                        </motion.span>
                      </div>
                    ) : null}
                  </div>
                ))}
              </div>
              <p className="mt-4 text-[12.5px] leading-relaxed text-ink-3">
                Public connectors run only when you enable them. A model provider is called only if you configure one and grant consent. That is the whole outbound list, plus notifications and an optional encrypted Drive backup.
              </p>
            </Reveal>

            {/* privacy bento — exactly the cells the content fills */}
            <div className="mt-16 grid gap-px border border-line bg-line md:grid-cols-3">
              <Reveal className="bg-surface md:col-span-2">
                <div className="h-full p-6 sm:p-8" data-cursor>
                  <Lock size={20} />
                  <h3 className="mt-4 text-2xl tracking-[-0.02em]">Private by design, not by policy page</h3>
                  <p className="mt-2 max-w-[58ch] text-[14px] leading-relaxed text-ink-2">
                    Loopback-first. An optional app-lock password stored as a PBKDF2 hash outside the database. Provider keys sealed with ChaCha20-Poly1305 under a local master key, so a copied database alone reveals nothing. Agent prompts hide your name, college, email, phone and links by default.
                  </p>
                </div>
              </Reveal>
              <Reveal delay={0.06} className="bg-accent text-accent-ink">
                <div className="flex h-full flex-col justify-between p-6 sm:p-8" data-cursor>
                  <p className="mono-num text-5xl leading-none tracking-[-0.04em]">0</p>
                  <p className="mt-6 text-[14px] leading-relaxed"><strong>Telemetry events. Mock rows. Demo data.</strong><br />If a source is unreachable, the UI tells you. That honesty is the feature.</p>
                </div>
              </Reveal>
              {[
                { t: "Encrypted backup, your Drive", b: "Passphrase-encrypted bundles in an app-scoped Drive folder (drive.appdata only). Lose the passphrase and the backup is unrecoverable — by design." },
                { t: "Phone alerts via ntfy", b: "Deadline alerts reach your phone even when Place Me is closed, using a topic you choose. Unguessable topic, or your own server." },
                { t: "Restore that keeps receipts", b: "Restoring stops the stack, keeps timestamped pre-restore copies, swaps the staged database and key, and restarts — rolling back on failure." },
              ].map((c, i) => (
                <Reveal key={c.t} delay={i * 0.06} className="bg-surface">
                  <div className="h-full p-6" data-cursor>
                    <h3 className="text-[16px] font-medium tracking-[-0.01em]">{c.t}</h3>
                    <p className="mt-1.5 text-[13px] leading-relaxed text-ink-2">{c.b}</p>
                  </div>
                </Reveal>
              ))}
            </div>
          </div>
        </section>

        {/* ------------------------------------------------------------ install */}
        <TornDivider />
        <section id="install" className="scroll-mt-24 border-t border-line px-5 py-24 sm:px-8 sm:py-32">
          <div className="mx-auto max-w-[1400px] lg:max-w-4xl">
            <SectionHead title="Install it tonight. Search tomorrow." body="One line. On Linux and macOS the installer opens a live progress page so the download never looks stuck; on Windows it uses winget and creates shortcuts. Prebuilt binaries are checksum-verified against the release SHA256SUMS, with a from-source fallback." />
            <Reveal className="mt-10">
              <div className="border border-line bg-surface">
                <div className="flex flex-wrap items-center gap-1 border-b border-line p-2" role="tablist" aria-label="Platform">
                  {(["linux", "windows"] as const).map((p) => (
                    <button key={p} role="tab" aria-selected={platform === p} type="button" onClick={() => setPlatform(p)}
                      className={cn("relative px-4 py-2.5 font-mono text-[11px] uppercase tracking-[0.12em] transition-colors duration-200",
                        platform === p ? "text-accent-ink" : "text-ink-2 hover:text-ink")}>
                      {platform === p ? <motion.span layoutId="install-tab" className="absolute inset-0 bg-accent" transition={{ type: "spring", stiffness: 380, damping: 32 }} /> : null}
                      <span className="relative z-10">{p === "linux" ? "Linux / macOS" : "Windows"}</span>
                    </button>
                  ))}
                  <motion.button type="button" whileTap={{ scale: 0.95 }} onClick={copyInstall}
                    className="ml-auto inline-flex h-9 items-center gap-2 border border-line px-3 font-mono text-[10.5px] uppercase tracking-[0.12em] text-ink-2 transition-colors hover:border-accent hover:text-ink">
                    {copied ? <Check size={12} weight="bold" /> : <Copy size={12} />} {copied ? "Copied" : "Copy"}
                  </motion.button>
                </div>
                <AnimatePresence mode="wait" initial={false}>
                  <motion.div key={platform} initial={{ opacity: 0, y: 10 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0, y: -8 }}
                    transition={{ duration: 0.25, ease: EASE }} className="p-5 sm:p-6">
                    <code className="block overflow-x-auto whitespace-pre-wrap break-all border border-line bg-canvas p-4 font-mono text-[12.5px] leading-relaxed text-ink">
                      {platform === "linux" ? INSTALL_LINUX : INSTALL_WIN}
                    </code>
                    <p className="mt-3 text-[12.5px] leading-relaxed text-ink-3">
                      {platform === "linux"
                        ? "Then manage it with `place-me status`, `place-me update` and `place-me stop`. Fresh installs start empty on purpose — open Opportunities and choose “Set up & sync”."
                        : "Run it in PowerShell. In Command Prompt, paste the same line (it starts PowerShell for you) or run install.cmd. Unsigned binaries may trigger SmartScreen — verify SHA256SUMS first; the installer does this automatically."}
                    </p>
                  </motion.div>
                </AnimatePresence>
              </div>
            </Reveal>
            <MarginNote className="mt-6 ml-2">copy-paste beats typing, every time</MarginNote>
            <Reveal delay={0.08}>
              <div className="mt-6 flex flex-wrap items-center gap-3">
                <PrimaryCta />
                <button type="button" onClick={() => setDeckOpen(true)}
                  className="inline-flex h-12 items-center gap-2 border border-line-strong px-5 font-mono text-[12px] uppercase tracking-[0.14em] transition-colors hover:border-accent active:translate-y-px">
                  <Play size={12} weight="fill" /> Present the slides
                </button>
                <a href="https://github.com/Santhosh595/place-me" target="_blank" rel="noreferrer"
                  className="group inline-flex h-12 items-center gap-1.5 font-mono text-[12px] uppercase tracking-[0.14em] text-ink-2 transition-colors hover:text-ink">
                  Source on GitHub <ArrowUpRight size={13} className="transition-transform duration-300 group-hover:translate-x-0.5 group-hover:-translate-y-0.5" />
                </a>
              </div>
            </Reveal>
          </div>
        </section>

        {/* --------------------------------------------------------------- FAQ */}
        <TornDivider />
        <section className="border-t border-line px-5 py-24 sm:px-8 sm:py-32" aria-label="Frequently asked questions">
          <div className="mx-auto max-w-[1400px] lg:max-w-4xl">
            <SectionHead title="Asked, answered." body="The short version of the docs, in the open." />
            <div className="mt-10 divide-y divide-line border border-line">
              {[
                { q: "Is there demo data or a mock mode?", a: "No. A fresh install is empty: no sources enabled, no provider configured. If a feed cannot be reached, the Sources page reports the failure and its consecutive count while keeping your last stored rows visible." },
                { q: "What does the AI / MCP access actually see?", a: "Twelve read-only tools over stdio or HTTPS. They can read opportunities, applications, skills and counts to help draft or analyse — but your name, college, email, phone and notes are stripped, and there is no write tool at all." },
                { q: "Can I use it on my phone?", a: "Yes, optionally. Settings → Phone access publishes your install on your own tailnet via Tailscale Serve, behind your app password. Never publish the backend port directly, and never use tailscale funnel for the whole app." },
                { q: "What do I need to install it?", a: "Node.js 20 LTS to run the frontend. Release installs download checksum-verified prebuilt backend and frontend bundles, so no Rust toolchain or C compiler is needed. Building from source needs Rust 1.82+ and a C compiler." },
                { q: "How do updates and backups work?", a: "./update.sh backs up the database, refuses to pull over local changes, then rebuilds and restarts. Backups can also be passphrase-encrypted to your own Google Drive, and restored from Drive or a carried .pmbak file." },
              ].map((item, i) => {
                const open = faq === i;
                return (
                  <div key={item.q}>
                    <button type="button" onClick={() => setFaq(open ? null : i)} aria-expanded={open}
                      className="flex w-full items-center justify-between gap-4 px-5 py-5 text-left transition-colors hover:bg-raise/60">
                      <span className="text-[16px] tracking-[-0.01em]">{item.q}</span>
                      <motion.span animate={{ rotate: open ? 45 : 0 }} transition={{ type: "spring", stiffness: 320, damping: 22 }} className="shrink-0 text-ink-2">
                        <X size={15} className={open ? undefined : "rotate-45"} />
                      </motion.span>
                    </button>
                    <AnimatePresence initial={false}>
                      {open ? (
                        <motion.div initial={{ height: 0, opacity: 0 }} animate={{ height: "auto", opacity: 1 }} exit={{ height: 0, opacity: 0 }}
                          transition={{ duration: 0.35, ease: EASE }} className="overflow-hidden">
                          <p className="max-w-[68ch] px-5 pb-6 text-[14px] leading-relaxed text-ink-2">{item.a}</p>
                        </motion.div>
                      ) : null}
                    </AnimatePresence>
                  </div>
                );
              })}
            </div>
          </div>
        </section>

        {/* ---------------------------------------------------------- final CTA */}
        <section className="border-t border-line px-5 py-28 sm:px-8 sm:py-36">
          <div className="mx-auto max-w-[1400px] text-center">
            <Reveal>
              <p className="font-hand -rotate-1 text-[22px] text-(--sketch-red)">17 surfaces · 19 connector kinds · 1 database · yours ↓</p>
              <h2 className="font-hand mx-auto mt-5 max-w-[18ch] text-6xl font-semibold leading-[1.05] tracking-[-0.01em] sm:text-8xl">
                Stop renting your job search.
              </h2>
              <p className="mx-auto mt-5 max-w-[52ch] text-lg leading-relaxed text-ink-2">
                Run Place Me on your own machine, verify every listing before you trust it, and walk into interviews with the receipts.
              </p>
              <div className="mt-10 flex flex-wrap items-center justify-center gap-3">
                <PrimaryCta />
                <motion.a href="#tour" whileTap={{ scale: 0.97 }}
                  className="inline-flex h-12 items-center border border-line-strong px-5 font-mono text-[12px] uppercase tracking-[0.14em] text-ink transition-colors hover:border-accent">
                  Replay the tour
                </motion.a>
              </div>
            </Reveal>
          </div>
        </section>
      </main>

      <footer className="border-t border-line px-5 py-10 sm:px-8">
        <div className="mx-auto flex max-w-[1400px] flex-wrap items-center justify-between gap-4">
          <p className="flex items-baseline gap-1.5">
            <span className="text-[15px] font-semibold tracking-[-0.04em]">PLACE</span>
            <span className="font-mono text-[10px] tracking-[0.24em] text-ink-3">ME</span>
            <span className="ml-3 font-mono text-[10px] uppercase tracking-[0.14em] text-ink-3">v0.1.6 · MIT · local-first</span>
          </p>
          <nav aria-label="Footer" className="flex flex-wrap gap-1">
            {[["Caveman", "#caveman"], ["Tour", "#tour"], ["Trust", "#trust"], ["How it works", "#how"], ["Install", "#install"]].map(([label, href]) => (
              <a key={href} href={href} className="px-3 py-2 font-mono text-[10.5px] uppercase tracking-[0.12em] text-ink-3 transition-colors hover:text-ink">{label}</a>
            ))}
            <a href="https://github.com/Santhosh595/place-me" target="_blank" rel="noreferrer" className="inline-flex items-center gap-1 px-3 py-2 font-mono text-[10.5px] uppercase tracking-[0.12em] text-ink-3 transition-colors hover:text-ink">
              GitHub <ArrowUpRight size={11} />
            </a>
            <Link href="/" className="inline-flex items-center gap-1 px-3 py-2 font-mono text-[10.5px] uppercase tracking-[0.12em] text-ink-3 transition-colors hover:text-ink">
              Open the app <ArrowUpRight size={11} />
            </Link>
          </nav>
        </div>
      </footer>

      <AnimatePresence>
        {showTop ? (
          <motion.button type="button" aria-label="Back to top"
            initial={{ opacity: 0, y: 16, rotate: 6 }} animate={{ opacity: 1, y: 0, rotate: -3 }} exit={{ opacity: 0, y: 16, rotate: 6 }}
            transition={{ type: "spring", stiffness: 260, damping: 22 }}
            whileHover={{ y: -3 }} whileTap={{ scale: 0.9 }}
            onClick={() => window.scrollTo({ top: 0, behavior: reduce ? "auto" : "smooth" })}
            className="fixed bottom-6 right-6 z-[65] flex flex-col items-center gap-0.5 border-2 border-ink bg-canvas px-3 py-2 shadow-[3px_3px_0_var(--sketch-ink)]">
            <ArrowDown size={15} className="rotate-180" />
            <span className="font-hand text-[15px] leading-none">top</span>
          </motion.button>
        ) : null}
      </AnimatePresence>

      <SlideDeck open={deckOpen} onClose={() => setDeckOpen(false)} />
    </div>
  );
}
