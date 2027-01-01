"use client";

/**
 * Pencil-sketch scenes for the slide deck. Graphite strokes on paper, drawn
 * with a turbulence displacement filter so lines wobble like a hand held
 * them, plus hatch fills and red-pencil annotations. Strokes draw themselves
 * in (pathLength) when their slide mounts.
 */
import { motion } from "motion/react";
import type { ReactNode } from "react";

const INK = "var(--sketch-ink)";
const SOFT = "var(--sketch-soft)";
const RED = "var(--sketch-red)";
const FONT = "ui-monospace, 'Geist Mono', monospace";

function P({ d, w = 2.4, delay = 0, color = INK, dash }: { d: string; w?: number; delay?: number; color?: string; dash?: string }) {
  return (
    <motion.path d={d} fill="none" style={{ stroke: color }} strokeWidth={w} strokeLinecap="round" strokeLinejoin="round"
      strokeDasharray={dash}
      initial={{ pathLength: 0 }} animate={{ pathLength: 1 }}
      transition={{ duration: 0.9, delay, ease: [0.4, 0, 0.2, 1] }} />
  );
}

function Grain({ children }: { children: ReactNode }) {
  return (
    <>
      <defs>
        <filter id="pencil-rough" x="-5%" y="-5%" width="110%" height="110%">
          <feTurbulence type="fractalNoise" baseFrequency="0.035" numOctaves="3" seed="7" result="n" />
          <feDisplacementMap in="SourceGraphic" in2="n" scale="3.2" />
        </filter>
        <pattern id="hatch" width="7" height="7" patternTransform="rotate(35)" patternUnits="userSpaceOnUse">
          <line x1="0" y1="0" x2="0" y2="7" stroke="#9a9a8f" strokeWidth="1.1" />
        </pattern>
      </defs>
      <g filter="url(#pencil-rough)">{children}</g>
    </>
  );
}

function Label({ x, y, children, color = SOFT, rotate = 0, size = 12, anchor = "middle" }: {
  x: number; y: number; children: string; color?: string; rotate?: number; size?: number; anchor?: "start" | "middle" | "end";
}) {
  return (
    <motion.text x={x} y={y} textAnchor={anchor} fontFamily={FONT} fontSize={size} style={{ fill: color }}
      transform={`rotate(${rotate} ${x} ${y})`}
      initial={{ opacity: 0 }} animate={{ opacity: 1 }} transition={{ delay: 0.7, duration: 0.5 }}>
      {children}
    </motion.text>
  );
}

/* ---------------------------------------------------------- 1 · workspace */

export function WorkspaceSketch() {
  return (
    <svg viewBox="0 0 440 320" className="w-full" role="img" aria-label="Pencil sketch of a laptop workspace with sticky notes">
      <Grain>
        {/* sticky notes */}
        <P d="M52 58 L112 52 L116 104 L56 110 Z" w={2} delay={0.5} />
        <P d="M66 72 L102 68 M68 86 L104 82 M70 98 L96 95" w={1.6} color={SOFT} delay={0.8} />
        <P d="M330 44 L388 50 L384 100 L326 94 Z" w={2} delay={0.6} />
        <P d="M340 62 L374 66 M342 76 L372 79" w={1.6} color={SOFT} delay={0.9} />
        {/* laptop */}
        <P d="M96 92 L350 86 L354 244 L100 250 Z" w={3} />
        <P d="M110 106 L340 101 L343 230 L113 235 Z" w={1.8} />
        <P d="M84 252 L368 246 L384 272 L68 278 Z" w={2.6} />
        {/* screen content: sidebar + rows */}
        <P d="M126 118 L172 117 L173 218 L127 219 Z" w={1.6} color={SOFT} />
        <P d="M192 122 L322 118 M192 142 L300 139 M192 162 L322 158 M192 182 L286 179 M192 202 L322 198" w={1.8} color={SOFT} delay={0.4} />
        <P d="M232 252 L232 258 M220 252 L220 258" w={2} color={INK} delay={1} />
        {/* coffee */}
        <P d="M392 196 L426 194 L422 238 L396 240 Z M426 206 Q442 214 420 226" w={2.2} delay={0.7} />
        <P d="M400 182 Q406 170 400 160 M414 180 Q420 168 414 158" w={1.6} color={SOFT} delay={1} />
        {/* desk scribble */}
        <P d="M40 292 Q220 282 400 290" w={1.4} color={SOFT} delay={0.3} />
      </Grain>
      <Label x={84} y={40} rotate={-3}>one desk</Label>
            <Label x={222} y={306} color={RED} rotate={-1}>your machine only →</Label>
    </svg>
  );
}

/* ------------------------------------------------------------ 2 · scatter */

export function ScatterSketch() {
  return (
    <svg viewBox="0 0 440 320" className="w-full" role="img" aria-label="Pencil sketch of tangled browser tabs and scattered notes">
      <Grain>
        <P d="M70 70 L220 58 L226 150 L76 162 Z" w={2.2} />
        <P d="M170 120 L330 108 L336 210 L176 222 Z" w={2.2} />
        <P d="M96 196 L250 186 L254 272 L100 282 Z" w={2.2} />
        <P d="M210 60 Q260 140 210 210 T250 280" w={2} color={RED} delay={0.5} />
        <P d="M90 90 L200 80 M92 112 L180 104" w={1.6} color={SOFT} delay={0.7} />
        <P d="M196 150 L300 142 M198 172 L286 165" w={1.6} color={SOFT} delay={0.8} />
        <P d="M120 222 L226 214 M122 244 L206 238" w={1.6} color={SOFT} delay={0.9} />
        {/* scribbled-out bits */}
        <P d="M300 84 L352 78 M326 70 L326 116 M306 104 L348 100" w={2} color={RED} delay={1} />
        <P d="M348 238 L398 232 M352 254 L392 250" w={1.8} color={SOFT} delay={1.1} />
        <P d="M58 150 Q40 190 66 210" w={1.8} color={SOFT} delay={0.6} />
      </Grain>
      <Label x={148} y={48} rotate={-4} color={RED}>which tab was it??</Label>
      <Label x={352} y={222} rotate={3}>spreadsheet #9</Label>
      <Label x={172} y={306} rotate={-2}>40 tabs open…</Label>
    </svg>
  );
}

/* ------------------------------------------------------------- 3 · hub feeds */

export function HubSketch() {
  const srcs: [number, number, string][] = [
    [70, 60, "Remotive"], [320, 52, "Arbeitnow"], [56, 250, "Remote OK"],
    [326, 244, "Jobicy"], [196, 30, "Himalayas"], [196, 286, "Working Nomads"],
  ];
  return (
    <svg viewBox="0 0 440 320" className="w-full" role="img" aria-label="Pencil sketch of job feeds flowing into one database">
      <Grain>
        {srcs.map(([x, y], i) => (
          <g key={i}>
            <P d={`M${x} ${y} L${x + 86} ${y + 4} L${x + 84} ${y + 30} L${x - 2} ${y + 26} Z`} w={2} delay={i * 0.12} />
            <P d={`M${x + 43} ${y + 27} Q220 ${160} 220 168`} w={1.7} color={SOFT} delay={0.3 + i * 0.1} />
          </g>
        ))}
        {/* database cylinder */}
        <P d="M176 168 Q220 148 264 168 L264 246 Q220 266 176 246 Z" w={2.8} delay={0.5} />
        <P d="M176 168 Q220 188 264 168 M176 206 Q220 226 264 206" w={1.8} color={SOFT} delay={0.8} />
        <path d="M182 176 L258 176 L258 240 L182 240 Z" fill="url(#hatch)" opacity="0.35" />
      </Grain>
      {srcs.map(([x, y, name]) => <Label key={name} x={x + 42} y={y + 20} size={11}>{name}</Label>)}
      <Label x={220} y={212} size={13} color={INK}>SQLite</Label>
      <Label x={332} y={304} color={RED} rotate={-2}>unreachable? it says so ↓</Label>
    </svg>
  );
}

/* ---------------------------------------------------------------- 4 · trust */

export function TrustSketch() {
  return (
    <svg viewBox="0 0 440 320" className="w-full" role="img" aria-label="Pencil sketch of a listing under a magnifying glass next to a shield">
      <Grain>
        {/* listing doc */}
        <P d="M84 52 L232 46 L238 252 L90 258 Z" w={2.6} />
        <P d="M106 84 L214 80 M106 108 L196 104 M106 140 L218 136 M106 164 L186 160 M106 196 L214 192" w={1.8} color={SOFT} delay={0.4} />
        <P d="M106 224 L176 220" w={2} color={RED} delay={0.9} />
        {/* magnifier */}
        <motion.circle cx={196} cy={150} r={58} fill="none" style={{ stroke: INK }} strokeWidth={3.2} strokeLinecap="round"
          initial={{ pathLength: 0 }} animate={{ pathLength: 1 }} transition={{ duration: 0.9, delay: 0.5 }} />
        <P d="M238 194 L286 248" w={5} delay={1} />
        {/* shield */}
        <P d="M322 84 Q374 64 396 96 Q400 168 356 226 Q312 172 318 104 Z" w={2.6} delay={0.7} />
        <P d="M338 138 L354 156 L384 118" w={3} color={RED} delay={1.2} />
      </Grain>
      <Label x={150} y={34} rotate={-2}>check every listing</Label>
      <Label x={356} y={262} rotate={2} color={RED}>reasons, in writing</Label>
      <Label x={120} y={274} rotate={-3} size={11}>domain ≠ company?</Label>
    </svg>
  );
}

/* ------------------------------------------------------------- 5 · pipeline */

export function PipelineSketch() {
  const cols = ["saved", "applied", "interview", "offer"];
  return (
    <svg viewBox="0 0 440 320" className="w-full" role="img" aria-label="Pencil sketch of an application pipeline board">
      <Grain>
        {cols.map((_, i) => {
          const x = 28 + i * 104;
          return (
            <g key={i}>
              <P d={`M${x} 78 L${x + 92} 74 L${x + 94} 262 L${x + 2} 266 Z`} w={2.2} delay={i * 0.15} />
              <P d={`M${x + 10} ${104 + (i % 2) * 8} L${x + 82} ${102 + (i % 2) * 8} L${x + 84} ${136 + (i % 2) * 8} L${x + 12} ${138 + (i % 2) * 8} Z`} w={1.8} color={SOFT} delay={0.5 + i * 0.15} />
              {i < 3 ? <P d={`M${x + 96} 150 L${x + 112} 152 M${x + 106} 144 L${x + 113} 152 L${x + 106} 160`} w={2} color={RED} delay={0.8 + i * 0.2} /> : null}
            </g>
          );
        })}
        <P d="M40 282 Q220 272 400 280" w={1.5} color={SOFT} delay={0.4} />
      </Grain>
      {cols.map((c, i) => <Label key={c} x={76 + i * 104} y={66} size={11.5}>{c}</Label>)}
      <Label x={220} y={304} color={RED} rotate={-1}>click a card → it moves. really.</Label>
    </svg>
  );
}

/* --------------------------------------------------------- 6 · architecture */

export function ArchSketch() {
  return (
    <svg viewBox="0 0 440 320" className="w-full" role="img" aria-label="Pencil sketch of browser, frontend, Rust API and database connected">
      <Grain>
        {/* browser */}
        <P d="M28 110 L132 104 L136 210 L32 216 Z" w={2.6} />
        <P d="M28 132 L134 127" w={1.8} color={SOFT} />
        <P d="M44 118 L52 118 M64 117 L72 117" w={2.4} color={RED} delay={0.6} />
        {/* frontend */}
        <P d="M168 96 L262 92 L266 224 L172 228 Z" w={2.6} delay={0.2} />
        <P d="M186 124 L248 121 M186 146 L236 143 M186 168 L248 165 M186 192 L224 189" w={1.8} color={SOFT} delay={0.5} />
        {/* arrows */}
        <P d="M140 162 L162 160 M154 152 L163 160 L154 168" w={2.2} delay={0.7} />
        <P d="M270 162 L296 160 M288 152 L297 160 L288 168" w={2.2} delay={0.9} />
        {/* api + db stack */}
        <P d="M302 108 L372 104 L376 150 L306 154 Z" w={2.4} delay={0.4} />
        <P d="M302 168 Q340 154 376 168 L376 216 Q340 230 302 216 Z" w={2.4} delay={0.6} />
        <P d="M302 192 Q340 206 376 192" w={1.7} color={SOFT} delay={0.9} />
        <P d="M28 252 Q220 238 412 250" w={1.5} color={SOFT} delay={0.5} />
      </Grain>
      <Label x={82} y={94} size={11.5}>browser / phone</Label>
      <Label x={217} y={82} size={11.5}>Next.js :3000</Label>
      <Label x={340} y={92} size={11.5}>Rust API :4000</Label>
      <Label x={340} y={196} size={11.5}>SQLite</Label>
      <Label x={220} y={278} color={RED} rotate={-1}>all on your machine. loopback.</Label>
    </svg>
  );
}

/* ----------------------------------------------------------------- 7 · MCP */

export function McpSketch() {
  return (
    <svg viewBox="0 0 440 320" className="w-full" role="img" aria-label="Pencil sketch of a chat bubble, a lock, and a crossed-out eye">
      <Grain>
        {/* chat bubble */}
        <P d="M56 84 L210 76 L216 168 L140 172 L104 208 L108 170 L60 172 Z" w={2.6} />
        <P d="M80 108 L192 102 M82 130 L174 125 M84 150 L150 147" w={1.8} color={SOFT} delay={0.5} />
        {/* lock */}
        <P d="M262 140 L322 136 L326 196 L266 200 Z" w={2.6} delay={0.6} />
        <P d="M280 138 Q282 104 308 106 Q328 108 326 136" w={2.6} delay={0.8} />
        <motion.circle cx={294} cy={166} r={7} fill="none" style={{ stroke: RED }} strokeWidth={2.4}
          initial={{ pathLength: 0 }} animate={{ pathLength: 1 }} transition={{ delay: 1.1, duration: 0.4 }} />
        <P d="M294 170 L294 184" w={2.4} color={RED} delay={1.3} />
        {/* crossed-out eye */}
        <P d="M300 236 Q340 216 382 236 Q342 258 300 236 Z" w={2.2} delay={1} />
        <motion.circle cx={341} cy={237} r={10} fill="none" style={{ stroke: INK }} strokeWidth={2.2}
          initial={{ pathLength: 0 }} animate={{ pathLength: 1 }} transition={{ delay: 1.2, duration: 0.4 }} />
        <P d="M308 222 L376 254" w={2.6} color={RED} delay={1.4} />
      </Grain>
      <Label x={136} y={64} rotate={-2}>“help me prep”</Label>
      <Label x={294} y={92} rotate={2} size={11.5}>read-only</Label>
      <Label x={341} y={196} rotate={-2} size={11.5}>no name · no email</Label>
      <Label x={150} y={262} rotate={1} color={RED}>12 tools · 0 writes</Label>
    </svg>
  );
}

/* -------------------------------------------------------------- 8 · install */

export function InstallSketch() {
  return (
    <svg viewBox="0 0 440 320" className="w-full" role="img" aria-label="Pencil sketch of a terminal window installing Place Me">
      <Grain>
        {/* terminal */}
        <P d="M52 62 L392 54 L398 232 L58 240 Z" w={2.8} />
        <P d="M54 92 L396 86" w={2} color={SOFT} />
        <motion.circle cx={78} cy={75} r={6} fill="none" style={{ stroke: INK }} strokeWidth={2} initial={{ pathLength: 0 }} animate={{ pathLength: 1 }} transition={{ delay: 0.5, duration: 0.3 }} />
        <motion.circle cx={102} cy={74} r={6} fill="none" style={{ stroke: INK }} strokeWidth={2} initial={{ pathLength: 0 }} animate={{ pathLength: 1 }} transition={{ delay: 0.7, duration: 0.3 }} />
        <motion.circle cx={126} cy={73} r={6} fill="none" style={{ stroke: RED }} strokeWidth={2} initial={{ pathLength: 0 }} animate={{ pathLength: 1 }} transition={{ delay: 0.9, duration: 0.3 }} />
        <P d="M78 122 L84 142 L76 162" w={2.6} delay={0.8} />
        <P d="M96 128 L330 122 M96 152 L282 147" w={1.9} color={SOFT} delay={1} />
        <P d="M84 186 L120 183 M132 182 L300 178" w={1.9} color={SOFT} delay={1.2} />
        {/* download arrow into box */}
        <P d="M196 248 L198 282 M186 270 L198 284 L210 268" w={2.6} color={RED} delay={1.3} />
        <P d="M164 286 L236 284 L234 306 L166 308 Z" w={2.2} delay={1.4} />
      </Grain>
      <Label x={222} y={44} rotate={-1}>one line. really.</Label>
      <Label x={200} y={112} size={11} anchor="start" color={INK}>curl …install.sh | bash</Label>
      <Label x={316} y={300} color={RED} rotate={2} size={11.5}>checksum ✓</Label>
    </svg>
  );
}
