"use client";

/**
 * Caveman Corner: the whole project explained in very simple words, with
 * pencil sketches. A story stepper (click panels or Next/Back) plus voice
 * narration via the Web Speech API — "Hear this rock" speaks one panel,
 * "Tell whole story" speaks all eight in order, highlighting each panel
 * as it is read. No audio files ship; the browser's own voice does it.
 */
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { ArrowLeft, ArrowRight, SpeakerHigh, SpeakerSlash, Stop } from "@phosphor-icons/react";
import { cn } from "@/lib/utils";

const INK = "var(--sketch-ink)";
const SOFT = "var(--sketch-soft)";
const RED = "var(--sketch-red)";
const FONT = "ui-monospace, 'Geist Mono', monospace";
const EASE = [0.22, 1, 0.36, 1] as const;

function P({ d, w = 2.6, delay = 0, color = INK }: { d: string; w?: number; delay?: number; color?: string }) {
  return (
    <motion.path d={d} fill="none" style={{ stroke: color }} strokeWidth={w} strokeLinecap="round" strokeLinejoin="round"
      initial={{ pathLength: 0 }} animate={{ pathLength: 1 }}
      transition={{ duration: 0.8, delay, ease: "easeOut" }} />
  );
}

function Cave({ children }: { children: ReactNode }) {
  return (
    <svg viewBox="0 0 440 300" className="w-full" role="img" aria-label="Caveman pencil sketch">
      <defs>
        <filter id="cave-rough" x="-5%" y="-5%" width="110%" height="110%">
          <feTurbulence type="fractalNoise" baseFrequency="0.04" numOctaves="3" seed="11" result="n" />
          <feDisplacementMap in="SourceGraphic" in2="n" scale="3" />
        </filter>
      </defs>
      <g filter="url(#cave-rough)">{children}</g>
    </svg>
  );
}

function Txt({ x, y, children, color = SOFT, rotate = 0, size = 12 }: { x: number; y: number; children: string; color?: string; rotate?: number; size?: number }) {
  return (
    <motion.text x={x} y={y} textAnchor="middle" fontFamily={FONT} fontSize={size} style={{ fill: color }}
      transform={`rotate(${rotate} ${x} ${y})`}
      initial={{ opacity: 0 }} animate={{ opacity: 1 }} transition={{ delay: 0.75, duration: 0.4 }}>
      {children}
    </motion.text>
  );
}

/** stick caveman: round head, fur body, spear */
function Caveman({ x = 0, y = 0, flip = false, delay = 0.2 }: { x?: number; y?: number; flip?: boolean; delay?: number }) {
  const d = (p: string) => p;
  return (
    <g transform={`translate(${x} ${y}) ${flip ? "scale(-1 1)" : ""}`}>
      <P d={d("M0 -52 Q14 -52 14 -38 Q14 -24 0 -24 Q-14 -24 -14 -38 Q-14 -52 0 -52")} w={2.6} delay={delay} />
      <P d={d("M-5 -34 L-2 -31 M3 -34 L6 -31")} w={2} delay={delay + 0.2} />
      <P d={d("M-3 -26 Q1 -23 5 -26")} w={1.8} delay={delay + 0.25} />
      <P d={d("M0 -24 L-2 8 L-10 34 M-2 8 L12 30")} w={2.6} delay={delay + 0.1} />
      <P d={d("M-2 -16 L-20 0 M-1 -14 L16 -4")} w={2.4} delay={delay + 0.15} />
      <P d={d("M16 -4 L34 -34 M29 -40 L34 -34 L28 -28")} w={2.4} delay={delay + 0.2} />
      <P d={d("M-8 -20 Q0 -10 8 -20 L6 2 L-6 2 Z")} w={1.8} color={SOFT} delay={delay + 0.3} />
    </g>
  );
}

/* --------------------------------------------------------------- the story */

type Panel = { title: string; simple: string; speak: string; art: ReactNode };

const PANELS: Panel[] = [
  {
    title: "Job hunt hard",
    simple: "Man want job. Job hide in many caves. Man knock, knock, knock all day. Legs tired. Head confused. Paper everywhere.",
    speak: "Job hunt hard. Man want job. Job hide in many caves. Man knock knock knock all day. Legs tired. Head confused. Paper everywhere.",
    art: (<Cave>
      <P d="M30 240 Q110 150 190 240 M330 240 Q390 170 420 240" />
      <P d="M96 240 Q96 196 118 196 Q140 196 140 240" />
      <P d="M352 240 Q352 204 372 204 Q392 204 392 240" />
      <P d="M180 240 Q180 210 198 210 Q216 210 216 240" />
      <Caveman x={272} y={212} delay={0.4} />
      <P d="M20 252 Q220 242 420 250" color={SOFT} delay={0.3} />
      <Txt x={118} y={178} rotate={-3}>cave 1?</Txt>
      <Txt x={374} y={186} rotate={2}>cave 2?</Txt>
      <Txt x={250} y={120} color={RED} rotate={-2}>ugh. so many caves.</Txt>
    </Cave>),
  },
  {
    title: "Fake door. Bad door.",
    simple: "Some doors not real. Door painted on rock! Fake door say: “Give food stones, get job!” Lie! Man lose food. Man go hungry.",
    speak: "Fake door. Bad door. Some doors not real. Door painted on rock. Fake door say, give food stones, get job. Lie! Man lose food. Man go hungry.",
    art: (<Cave>
      <P d="M120 60 L300 52 L308 240 L128 248 Z" />
      <P d="M196 150 L196 240 M196 118 A24 24 0 0 1 220 142" />
      <P d="M168 88 L252 82 M168 106 L238 101" color={SOFT} delay={0.5} />
      <P d="M86 96 L130 140 M130 96 L86 140" color={RED} delay={0.8} />
      <P d="M316 180 L352 176 L350 208 L318 212 Z" delay={0.6} />
      <P d="M322 190 L346 187" color={SOFT} delay={0.9} />
      <Caveman x={76} y={196} delay={0.4} />
      <Txt x={210} y={38} color={RED} rotate={-2}>“pay stones first!!”</Txt>
      <Txt x={340} y={232} rotate={3}>food stones… gone</Txt>
    </Cave>),
  },
  {
    title: "Place Me sniff door",
    simple: "Place Me look at door close-close. Name match cave? Door ask money? Door close soon? If door fake, Place Me paint big NO on wall. Happy man.",
    speak: "Place Me sniff door. Place Me look at door close close. Name match cave? Door ask money? Door close soon? If door fake, Place Me paint big NO on wall. Happy man.",
    art: (<Cave>
      <P d="M90 70 L250 62 L258 244 L98 252 Z" />
      <P d="M116 104 L228 99 M116 128 L206 123 M116 152 L228 147" color={SOFT} delay={0.4} />
      <motion.circle cx={196} cy={148} r={44} fill="none" style={{ stroke: INK }} strokeWidth={3}
        initial={{ pathLength: 0 }} animate={{ pathLength: 1 }} transition={{ delay: 0.6, duration: 0.7 }} />
      <P d="M228 180 L262 216" w={4} delay={1} />
      <P d="M292 96 L338 108 L334 166 L296 162 L290 120 Z" delay={0.7} />
      <P d="M304 128 L314 140 L330 116" color={RED} delay={1.1} />
      <Txt x={170} y={44} rotate={-2}>sniff sniff… real!</Txt>
      <Txt x={314} y={192} color={RED} rotate={2} size={11}>reason painted here</Txt>
    </Cave>),
  },
  {
    title: "One wall. All pictures.",
    simple: "Before: paper here, paper there, paper lost. Now: paint EVERYTHING on one big wall. Doors. Hunts. Papers. All in one place. Man see all. Man happy.",
    speak: "One wall. All pictures. Before, paper here, paper there, paper lost. Now, paint everything on one big wall. Doors. Hunts. Papers. All in one place. Man see all. Man happy.",
    art: (<Cave>
      <P d="M60 60 L380 52 L388 244 L68 252 Z" />
      <P d="M88 96 L160 92 L162 140 L90 144 Z M186 92 L258 88 L260 140 L188 144 Z M284 92 L352 88 L354 140 L286 144 Z" color={SOFT} delay={0.4} />
      <P d="M88 168 L160 164 L162 212 L90 216 Z M186 168 L258 164 L260 212 L188 216 Z M284 168 L352 164 L354 212 L286 216 Z" color={SOFT} delay={0.6} />
      <P d="M108 108 L140 105 M108 122 L132 119 M206 108 L238 105 M206 122 L230 119 M304 108 L336 105 M304 122 L328 119" delay={0.8} />
      <Caveman x={220} y={250} delay={0.9} />
      <Txt x={220} y={36} color={RED} rotate={-1}>one wall. everything.</Txt>
    </Cave>),
  },
  {
    title: "Carve resume rock",
    simple: "Resume = your story carved on flat rock. “I build fire. I catch fish.” Tool check rock: good words? Missing words? Then send rock-copy to cave, fast.",
    speak: "Carve resume rock. Resume is your story carved on flat rock. I build fire. I catch fish. Tool check rock. Good words? Missing words? Then send rock copy to cave. Fast.",
    art: (<Cave>
      <P d="M130 56 L300 48 L308 216 L138 224 Z" />
      <P d="M162 92 L276 86 M162 114 L252 109 M162 136 L276 131 M162 158 L238 153" color={SOFT} delay={0.4} />
      <P d="M162 186 L196 182" color={RED} delay={0.9} />
      <P d="M196 176 L208 190 L232 162" color={RED} delay={1.1} />
      <P d="M314 150 L356 146 L358 188 L316 192 Z" delay={0.6} />
      <P d="M314 150 L292 128 M292 128 L300 122 M292 128 L299 136" color={RED} delay={1} />
      <Txt x={214} y={34} rotate={-2}>my story-rock!</Txt>
      <Txt x={336} y={212} rotate={2} size={11}>copy → cave</Txt>
    </Cave>),
  },
  {
    title: "Sun go down. Shout!",
    simple: "Door close when sun go down. Miss sun, miss job. Place Me watch sun all day. Sun low? Place Me shout: “GO NOW!” Man never late. Man never miss.",
    speak: "Sun go down. Shout! Door close when sun go down. Miss sun, miss job. Place Me watch sun all day. Sun low? Place Me shout, go now! Man never late. Man never miss.",
    art: (<Cave>
      <motion.circle cx={310} cy={92} r={40} fill="none" style={{ stroke: INK }} strokeWidth={2.8}
        initial={{ pathLength: 0 }} animate={{ pathLength: 1 }} transition={{ delay: 0.3, duration: 0.8 }} />
      <P d="M310 60 L310 78 M310 106 L310 124 M278 92 L296 92 M324 92 L342 92" color={SOFT} delay={0.7} />
      <P d="M40 248 Q220 226 400 244" />
      <P d="M120 248 L120 196 Q140 176 160 196 L160 248" delay={0.4} />
      <P d="M168 210 L196 196" color={RED} delay={0.9} />
      <Caveman x={232} y={214} delay={0.5} />
      <Txt x={310} y={160} rotate={-2} color={RED}>sun low!! GO NOW!</Txt>
      <Txt x={110} y={272}>door closing…</Txt>
    </Cave>),
  },
  {
    title: "Fire safe. No strangers.",
    simple: "Cave fire burn only for you. Stranger cannot see wall. Talk-stone may look at pictures to help — but no name, no home cave, no secrets. Talk-stone only look. Never touch. Safe.",
    speak: "Fire safe. No strangers. Cave fire burn only for you. Stranger cannot see wall. Talk stone may look at pictures to help, but no name, no home cave, no secrets. Talk stone only look. Never touch. Safe.",
    art: (<Cave>
      <P d="M60 240 Q60 90 170 84 Q280 90 280 240" />
      <P d="M120 240 Q120 150 170 146 Q220 150 220 240" color={SOFT} delay={0.4} />
      <P d="M152 214 Q166 176 158 158 Q176 182 182 196 Q196 168 188 150 Q208 184 196 214 Q184 230 170 228 Q156 230 152 214" color={RED} delay={0.6} />
      <P d="M300 96 L348 92 L352 140 L304 144 Z" delay={0.7} />
      <P d="M315 118 L315 108 Q315 96 326 96 Q337 96 337 108 L337 118" delay={0.9} />
      <P d="M326 128 L326 134" color={RED} delay={1.1} />
      <Txt x={170} y={66} color={RED} rotate={-2}>your fire. your cave.</Txt>
      <Txt x={326} y={166} size={11} rotate={2}>locked tight</Txt>
    </Cave>),
  },
  {
    title: "Light fire. Hunt begin!",
    simple: "Ready? One short magic line. Fire light. Wall appear. Doors real. Sun watched. Wall safe. Hunt begin! All free. All yours. Ug! Uggity ug!",
    speak: "Light fire. Hunt begin! Ready? One short magic line. Fire light. Wall appear. Doors real. Sun watched. Wall safe. Hunt begin! All free. All yours. Ug! Uggity ug!",
    art: (<Cave>
      <P d="M80 80 L340 72 L348 220 L88 228 Z" />
      <P d="M104 112 L316 107 M104 138 L286 133 M104 164 L316 159" color={SOFT} delay={0.4} />
      <P d="M104 190 L124 196 L118 218" color={RED} delay={0.9} />
      <P d="M150 110 Q220 60 330 96" color={RED} delay={0.7} />
      <P d="M322 86 L332 96 L318 100" color={RED} delay={1.1} />
      <Caveman x={392} y={228} delay={0.5} />
      <Txt x={210} y={258} color={RED} rotate={-1} size={13}>fire lit! hunt begin! ug!</Txt>
    </Cave>),
  },
];

/* ------------------------------------------------------------------- voice */

function voiceScore(v: SpeechSynthesisVoice): number {
  const n = v.name.toLowerCase();
  let score = 0;
  if (/google us english|google uk english male|google uk english female/.test(n)) score += 100;
  if (/microsoft (aria|jenny|guy|christopher|eric| builds|natural)/.test(n)) score += 90;
  if (/natural|neural|online/.test(n)) score += 50;
  if (/(samantha|daniel|alex|karen|moira|tessa|fiona|arthur|brian)/.test(n)) score += 35;
  if (/espeak|festival|flite/.test(n)) score -= 120; // the robotic defaults
  if (v.lang === "en-US") score += 20;
  else if (v.lang.startsWith("en")) score += 10;
  if (v.localService === false) score += 15; // cloud voices sound human
  return score;
}

function useCavemanVoice(onPanelDone: (i: number) => void) {
  const [supported, setSupported] = useState(false);
  const [speaking, setSpeaking] = useState(false);
  const [voices, setVoices] = useState<SpeechSynthesisVoice[]>([]);
  const [voiceURI, setVoiceURI] = useState<string>("");
  const voiceRef = useRef<string>("");

  useEffect(() => { voiceRef.current = voiceURI; }, [voiceURI]);

  useEffect(() => {
    if (!("speechSynthesis" in window)) return;
    setSupported(true);
    const load = () => {
      const list = window.speechSynthesis.getVoices().filter((v) => v.lang.startsWith("en"));
      if (list.length) {
        setVoices(list);
        setVoiceURI((cur) => cur || [...list].sort((a, b) => voiceScore(b) - voiceScore(a))[0]?.voiceURI || "");
      }
    };
    load();
    window.speechSynthesis.addEventListener("voiceschanged", load);
    const retry = window.setTimeout(load, 400); // voices often arrive late
    return () => {
      window.speechSynthesis.removeEventListener("voiceschanged", load);
      window.clearTimeout(retry);
      window.speechSynthesis.cancel();
    };
  }, []);

  function stop() {
    window.speechSynthesis?.cancel();
    setSpeaking(false);
  }

  function speakPanel(i: number, thenNext: boolean) {
    if (!supported) return;
    window.speechSynthesis.cancel();
    const u = new SpeechSynthesisUtterance(PANELS[i].speak);
    u.rate = 0.98;
    u.pitch = 1.0; // natural pitch — shifting it down made the robot voice worse
    const all = window.speechSynthesis.getVoices();
    const chosen =
      all.find((v) => v.voiceURI === voiceRef.current) ??
      [...all].sort((a, b) => voiceScore(b) - voiceScore(a)).find((v) => v.lang.startsWith("en"));
    if (chosen) u.voice = chosen;
    u.onend = () => {
      if (thenNext && i < PANELS.length - 1) {
        onPanelDone(i + 1);
        window.setTimeout(() => speakPanel(i + 1, true), 450);
      } else setSpeaking(false);
    };
    u.onerror = () => setSpeaking(false);
    setSpeaking(true);
    window.speechSynthesis.speak(u);
  }

  return { supported, speaking, speakPanel, stop, voices, voiceURI, setVoiceURI };
}

/* ------------------------------------------------------------------ section */

export function CavemanCorner() {
  const reduce = useReducedMotion();
  const [active, setActive] = useState(0);
  const voice = useCavemanVoice(setActive);
  const panel = PANELS[active];

  function go(i: number, speak = false) {
    const clamped = Math.max(0, Math.min(PANELS.length - 1, i));
    setActive(clamped);
    if (speak) voice.speakPanel(clamped, false);
  }

  return (
    <div>
      {/* storybook stage */}
      <div className="relative border border-line bg-surface p-5 shadow-[5px_6px_0_rgba(35,35,31,0.16)] sm:p-8" data-cursor>
        <span aria-hidden className="absolute -top-2 left-10 z-10 h-6 w-20 -rotate-3 opacity-70"
          style={{ backgroundColor: "rgba(216,201,90,0.38)", clipPath: "polygon(3% 8%, 97% 0%, 100% 88%, 0% 100%)" }} />
        <AnimatePresence mode="wait" initial={false}>
          <motion.div key={active}
            initial={reduce ? { opacity: 0 } : { opacity: 0, y: 14, rotate: -0.6 }}
            animate={{ opacity: 1, y: 0, rotate: 0 }}
            exit={reduce ? { opacity: 0 } : { opacity: 0, y: -10, rotate: 0.6 }}
            transition={{ duration: 0.35, ease: EASE }}
            className="grid items-center gap-6 md:grid-cols-2">
            <div className="mx-auto w-full max-w-[460px] -rotate-1">{panel.art}</div>
            <div>
              <p className="font-mono text-[11px] uppercase tracking-[0.2em] text-(--sketch-red)">
                rock {active + 1} of {PANELS.length}
              </p>
              <h3 className="font-hand mt-2 text-4xl font-semibold leading-tight sm:text-5xl">{panel.title}</h3>
              <p className="mt-3 max-w-[44ch] text-[17px] leading-relaxed text-ink-2">{panel.simple}</p>
              <div className="mt-6 flex flex-wrap items-center gap-2">
                <button type="button" onClick={() => go(active - 1)} disabled={active === 0}
                  className="inline-flex h-11 items-center gap-2 border border-line-strong px-4 font-mono text-[11px] uppercase tracking-[0.12em] transition-colors hover:border-accent disabled:opacity-30 active:translate-y-px">
                  <ArrowLeft size={13} /> Back. Ug.
                </button>
                <button type="button" onClick={() => go(active + 1)} disabled={active === PANELS.length - 1}
                  className="inline-flex h-11 items-center gap-2 border border-accent bg-accent px-4 font-mono text-[11px] uppercase tracking-[0.12em] text-accent-ink transition-transform hover:-translate-y-px active:translate-y-px disabled:opacity-30 disabled:hover:translate-y-0">
                  Next. Ug! <ArrowRight size={13} weight="bold" />
                </button>
                {voice.supported ? (
                  voice.speaking ? (
                    <button type="button" onClick={voice.stop}
                      className="inline-flex h-11 items-center gap-2 border-2 border-(--sketch-red) px-4 font-mono text-[11px] uppercase tracking-[0.12em] text-(--sketch-red) active:translate-y-px">
                      <SpeakerSlash size={14} /> Caveman stop!
                    </button>
                  ) : (
                    <button type="button" onClick={() => go(active, true)}
                      className="inline-flex h-11 items-center gap-2 border border-line-strong px-4 font-mono text-[11px] uppercase tracking-[0.12em] transition-colors hover:border-accent active:translate-y-px">
                      <SpeakerHigh size={14} /> Hear this rock
                    </button>
                  )
                ) : null}
              </div>
              {voice.supported && voice.voices.length > 1 ? (
                <label className="mt-4 flex items-center gap-2 font-mono text-[10px] uppercase tracking-[0.12em] text-ink-3">
                  caveman voice
                  <select value={voice.voiceURI} onChange={(e) => voice.setVoiceURI(e.target.value)}
                    className="max-w-[240px] border border-line-strong bg-surface px-2 py-1.5 text-[11px] normal-case tracking-normal text-ink outline-none">
                    {voice.voices.map((v) => (
                      <option key={v.voiceURI} value={v.voiceURI}>{v.name} ({v.lang})</option>
                    ))}
                  </select>
                </label>
              ) : null}
              {voice.supported ? (
                <button type="button" onClick={() => (voice.speaking ? voice.stop() : voice.speakPanel(0, true))}
                  className="font-hand mt-4 inline-flex -rotate-1 items-center gap-2 text-[22px] leading-none text-(--sketch-red) underline decoration-wavy underline-offset-4 transition-transform hover:-translate-y-px">
                  {voice.speaking ? <Stop size={14} weight="fill" className="mt-1" /> : <SpeakerHigh size={15} className="mt-1" />}
                  {voice.speaking ? "caveman talking… tap to stop" : "caveman tell whole story →"}
                </button>
              ) : (
                <p className="mt-4 font-mono text-[10px] uppercase tracking-[0.12em] text-ink-3">voice not in this browser — rocks still readable</p>
              )}
            </div>
          </motion.div>
        </AnimatePresence>
      </div>

      {/* rock index */}
      <ol className="mt-4 grid grid-cols-2 gap-px border border-line bg-line sm:grid-cols-4 lg:grid-cols-8" aria-label="Story rocks">
        {PANELS.map((p, i) => (
          <li key={p.title} className="contents">
            <button type="button" onClick={() => go(i)} aria-current={i === active} aria-label={`Rock ${i + 1}: ${p.title}`}
              className={cn("px-3 py-3 text-left transition-colors duration-250",
                i === active ? "bg-accent text-accent-ink" : "bg-surface text-ink-2 hover:bg-raise hover:text-ink")}>
              <span className="font-hand block text-[20px] font-semibold leading-none">{i + 1}.</span>
              <span className="mt-1 block text-[11.5px] font-medium leading-tight">{p.title}</span>
            </button>
          </li>
        ))}
      </ol>
      <p className="mt-3 font-mono text-[10px] uppercase tracking-[0.14em] text-ink-3">
        Translation: opportunities → fake listings → trust checks → pipeline → resume → deadlines → privacy → install. Same facts, zero jargon.
      </p>
    </div>
  );
}
