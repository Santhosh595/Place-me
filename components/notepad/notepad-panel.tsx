"use client";

import { AnimatePresence, motion } from "motion/react";
import { useEffect, useRef, useState } from "react";
import {
  CaretDown,
  CaretLeft,
  CaretRight,
  CornersIn,
  CornersOut,
  FloppyDisk,
  Microphone,
  Plus,
  Square,
  Trash,
  X,
} from "@phosphor-icons/react";
import { cn } from "@/lib/utils";

const EASE = [0.16, 1, 0.3, 1] as const;
type Note = { id: string; title: string; body: string; updatedAt: number };
const KEY = "placeme-notepad:v2";
const LEGACY_KEY = "career-notepad:v2";
const SETTINGS_KEY = "placeme-notepad-settings:v1";
const LEGACY_SETTINGS_KEY = "career-notepad-settings:v1";

export function appendSpokenText(body: string, spoken: string): string {
  const text = spoken.trim();
  if (!text) return body;
  if (!body) return text;
  return `${body}${/\s$/.test(body) ? "" : " "}${text}`;
}

export type VoiceState = {
  enabled: boolean;
  provider: "local" | "api";
  apiKeyHint: string | null;
  baseUrl: string;
  model: string;
};

const DEFAULT_VOICE: VoiceState = {
  enabled: false,
  provider: "local",
  apiKeyHint: null,
  baseUrl: "http://127.0.0.1:8080/v1",
  model: "small-local",
};

function loadNotes(): Note[] {
  try {
    const raw = localStorage.getItem(KEY);
    if (raw) {
      const parsed = JSON.parse(raw);
      if (Array.isArray(parsed)) return parsed;
    }
    const legacy = localStorage.getItem(LEGACY_KEY) ?? localStorage.getItem("career-scratchpad");
    if (legacy) return [{ id: "legacy", title: "Scratchpad", body: legacy, updatedAt: Date.now() }];
  } catch { /* ignore */ }
  return [{ id: "n1", title: "Quick note", body: "", updatedAt: Date.now() }];
}

function loadVoice(): VoiceState {
  try {
    const raw = localStorage.getItem(SETTINGS_KEY) ?? localStorage.getItem(LEGACY_SETTINGS_KEY);
    if (raw) return { ...DEFAULT_VOICE, ...JSON.parse(raw) };
  } catch { /* ignore */ }
  return DEFAULT_VOICE;
}

export function NotepadPanel() {
  const [open, setOpen] = useState(false);
  const [notes, setNotes] = useState<Note[]>([]);
  const [current, setCurrent] = useState(0);
  const [enabled, setEnabled] = useState(true);
  const [overlay, setOverlay] = useState(false);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const loadedRef = useRef(false);
  const [savedFlash, setSavedFlash] = useState(false);
  const [autoHide, setAutoHide] = useState(false);
  const [maximized, setMaximized] = useState(false);
  const [minimized, setMinimized] = useState(false);

  type Pos = { x: number; y: number; w: number; h: number };
  const [pos, setPos] = useState<Pos | null>(null);
  const panelRef = useRef<HTMLElement>(null);
  const dragRef = useRef<{ dx: number; dy: number } | null>(null);
  const [cursor, setCursor] = useState("default");

  useEffect(() => {
    try {
      const raw = localStorage.getItem("career-notepad-pos");
      if (raw) {
        const p = JSON.parse(raw);
        if (Number.isFinite(p.x) && Number.isFinite(p.y) && Number.isFinite(p.w) && Number.isFinite(p.h)) {
          setPos({ x: p.x, y: p.y, w: p.w, h: p.h });
        }
      }
    } catch { /* ignore */ }
  }, []);

  useEffect(() => {
    if (pos) {
      try { localStorage.setItem("career-notepad-pos", JSON.stringify(pos)); } catch { /* ignore */ }
    }
  }, [pos]);

  function clampPos(x: number, y: number, w: number, h: number): Pos {
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const mw = Math.min(w, vw);
    const mh = Math.min(h, vh);
    return {
      x: Math.min(Math.max(0, x), vw - mw),
      y: Math.min(Math.max(0, y), vh - mh),
      w: mw,
      h: mh,
    };
  }

  function startDrag(e: React.PointerEvent) {
    if (maximized || minimized) return;
    e.preventDefault();
    const rect = panelRef.current?.getBoundingClientRect();
    if (!rect) return;
    dragRef.current = { dx: e.clientX - rect.left, dy: e.clientY - rect.top };
    const w = rect.width;
    const h = rect.height;
    function move(ev: PointerEvent) {
      const d = dragRef.current;
      if (!d) return;
      setPos(clampPos(ev.clientX - d.dx, ev.clientY - d.dy, w, h));
    }
    function up() {
      dragRef.current = null;
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    }
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  }

  function handleDblClick(e: React.MouseEvent) {
    e.preventDefault();
    setPos(null);
    setMaximized(false);
    setMinimized(false);
  }

  function startResize(e: React.PointerEvent) {
    e.preventDefault();
    const startY = e.clientY;
    const startX = e.clientX;
    const rect = panelRef.current?.getBoundingClientRect();
    const startH = rect?.height ?? (window.innerHeight / 3);
    const startW = rect?.width ?? (window.innerWidth / 3);
    const startL = rect?.left ?? 0;
    const startT = rect?.top ?? 0;
    if (cursor === "nwse") {
      function move(ev: PointerEvent) {
        const w = Math.min(window.innerWidth - startL, Math.max(280, startW + (ev.clientX - startX)));
        const h = Math.min(window.innerHeight - startT, Math.max(200, startH + (ev.clientY - startY)));
        setPos(clampPos(startL, startT, w, h));
      }
      function up() {
        window.removeEventListener("pointermove", move);
        window.removeEventListener("pointerup", up);
      }
      window.addEventListener("pointermove", move);
      window.addEventListener("pointerup", up);
    } else {
      function move(ev: PointerEvent) {
        const h = Math.min(window.innerHeight - startT, Math.max(200, startH + (ev.clientY - startY)));
        setPos(clampPos(startL, startT, startW, h));
      }
      function up() {
        window.removeEventListener("pointermove", move);
        window.removeEventListener("pointerup", up);
      }
      window.addEventListener("pointermove", move);
      window.addEventListener("pointerup", up);
    }
  }

  useEffect(() => {
    setNotes(loadNotes());
    loadedRef.current = true;
    function reload() {
      try {
        const raw = (localStorage.getItem("placeme-notepad-enabled") ?? localStorage.getItem("career-notepad-enabled"));
        if (raw !== null) setEnabled(raw === "1");
        const ov = (localStorage.getItem("placeme-notepad-overlay") ?? localStorage.getItem("career-notepad-overlay"));
        if (ov !== null) setOverlay(ov === "1");
        const ah = (localStorage.getItem("placeme-notepad-autohide") ?? localStorage.getItem("career-notepad-autohide"));
        if (ah !== null) setAutoHide(ah === "1");
      } catch { /* ignore */ }
    }
    reload();
    window.addEventListener("career-notepad-settings", reload);
    window.addEventListener("storage", reload);
    return () => {
      window.removeEventListener("career-notepad-settings", reload);
      window.removeEventListener("storage", reload);
    };
  }, []);

  useEffect(() => {
    function onPointerDown(e: PointerEvent) {
      if (!open || !autoHide) return;
      if (panelRef.current && !panelRef.current.contains(e.target as Node)) setOpen(false);
    }
    document.addEventListener("pointerdown", onPointerDown);
    return () => document.removeEventListener("pointerdown", onPointerDown);
  }, [open, autoHide]);

  useEffect(() => {
    if (!loadedRef.current) return;
    try { localStorage.setItem(KEY, JSON.stringify(notes)); } catch { /* ignore */ }
    setSavedFlash(true);
    const timer = window.setTimeout(() => setSavedFlash(false), 900);
    return () => window.clearTimeout(timer);
  }, [notes]);

  // Global toggle: Win (meta) + N. Save: Win/Ctrl + S. Close on Escape.
  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      const key = e.key.toLowerCase();
      const mod = e.metaKey || e.ctrlKey;
      if (mod && !e.altKey && key === "n") {
        e.preventDefault();
        setOpen(v => !v);
        return;
      }
      if (mod && !e.altKey && key === "s") {
        e.preventDefault();
        // Save is automatic (effect above) — flash open briefly as feedback.
        try { localStorage.setItem(KEY, JSON.stringify(notes)); } catch { /* ignore */ }
        return;
      }
      if (key === "escape" && open) setOpen(false);
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, notes]);

  useEffect(() => {
    if (open) textareaRef.current?.focus();
  }, [open]);

  const note = notes[current];
  const updateBody = (body: string) =>
    setNotes(prev => prev.map((n, i) => (i === current ? { ...n, body, updatedAt: Date.now() } : n)));

  const appendTranscript = (spoken: string) => {
    setNotes(prev => prev.map((n, i) => (
      i === current ? { ...n, body: appendSpokenText(n.body, spoken), updatedAt: Date.now() } : n
    )));
    const focusEnd = () => {
      const el = textareaRef.current;
      if (!el) return;
      el.focus();
      el.setSelectionRange(el.value.length, el.value.length);
    };
    if (typeof requestAnimationFrame === "function") requestAnimationFrame(focusEnd);
    else focusEnd();
  };

  const addNote = () => {
    setNotes(prev => [...prev, { id: String(Date.now()), title: `Note ${prev.length + 1}`, body: "", updatedAt: Date.now() }]);
    setCurrent(notes.length);
  };

  const deleteNote = () => {
    if (notes.length <= 1) { updateBody(""); return; }
    const next = notes.filter((_, i) => i !== current);
    setNotes(next);
    setCurrent(c => Math.max(0, c - 1));
  };

  if (!enabled) return null;

  return (
    <>
      {savedFlash ? (
        <span className="pointer-events-none fixed bottom-5 right-5 z-[60] border border-accent bg-accent px-3 py-1.5 font-mono text-[10px] uppercase tracking-[0.14em] text-accent-ink shadow-lg">
          Saved
        </span>
      ) : null}
      {/* floating edge tab — hidden when open */}
      <AnimatePresence>
        {!open && (
          <motion.button
            key="tab"
            type="button"
            aria-label="Open notepad (Win+N)"
            title="Win+N — quick notepad"
            onClick={() => setOpen(true)}
            initial={{ x: 28, opacity: 1 }}
            animate={{ x: 0, opacity: 1 }}
            exit={{ x: 32, opacity: 0 }}
            transition={{ duration: 0.28, ease: EASE }}
            className="fixed right-0 top-1/2 z-40 -translate-y-1/2 border border-r-0 border-line bg-surface px-1.5 py-5 font-mono text-[9px] uppercase tracking-[0.2em] text-ink-2 shadow-[-8px_0_24px_rgba(0,0,0,0.30)] transition-colors hover:bg-raise hover:text-ink print:hidden"
          >
            <span className="[writing-mode:vertical-rl]">Notes · Win+N</span>
          </motion.button>
        )}
      </AnimatePresence>

      <AnimatePresence>
        {open && (
          <motion.aside
            key="panel"
            role="dialog"
            aria-label="Quick notepad"
            ref={panelRef}
            onDoubleClick={handleDblClick}
            initial={{ x: "100%", opacity: 1 }}
            animate={{ x: 0, opacity: 1 }}
            exit={{ x: "100%", opacity: 1 }}
            transition={{ duration: 0.38, ease: EASE }}
            style={
              maximized
                ? { top: 0, left: 0, width: "100vw", height: "100dvh" }
                : minimized
                  ? { top: 0, left: undefined, right: 0, width: pos?.w ?? 480, height: 44 }
                  : pos
                    ? { left: pos.x, top: pos.y, width: pos.w, height: pos.h }
                    : undefined
            }
            className={cn(
              "fixed z-50 flex flex-col border border-line bg-canvas shadow-[-18px_0_50px_rgba(0,0,0,0.30)] print:hidden",
              maximized
                ? "border-x border-y-0"
                : "w-[33.333vw] min-w-[300px] max-w-[480px]",
              !pos && !maximized && !minimized ? "top-[33.333dvh] h-[33.333dvh] min-h-[260px] max-h-[480px]" : "",
              overlay && !maximized && !minimized && !pos ? "top-[calc(33.333vh+3.5rem)]" : "",
              !maximized && !minimized ? "cursor-grab active:cursor-grabbing" : "",
            )}
          >
            <div
              role="separator"
              aria-orientation="horizontal"
              aria-label="Resize notepad"
              onPointerDown={startResize}
              onMouseEnter={() => setCursor("ns-resize")}
              onMouseLeave={() => setCursor("default")}
              className="h-1.5 w-full cursor-ns-resize touch-none bg-transparent transition-colors hover:bg-accent/40"
            />
            <div
              className="flex items-center justify-between border-b border-line px-3 py-2.5"
              onPointerDown={startDrag}
            >
              <span className="gutter">Quick notepad</span>
              <div className="flex items-center gap-1" onPointerDown={e => e.stopPropagation()}>
              <button type="button" aria-label={minimized ? "Restore" : "Minimise"} onClick={() => { setMinimized(m => !m); }} className="grid h-7 w-7 place-items-center border border-line text-ink-2 hover:text-ink">
                  {minimized ? <CornersIn size={12} /> : <CaretDown size={12} weight="bold" />}
                </button>
                <button type="button" aria-label={maximized ? "Restore size" : "Maximise"} onClick={() => setMaximized(m => !m)} className="grid h-7 w-7 place-items-center border border-line text-ink-2 hover:text-ink">
                  {maximized ? <CornersIn size={12} /> : <CornersOut size={12} />}
                </button>
                <button type="button" aria-label="Previous note" onClick={() => setCurrent(c => Math.max(0, c - 1))} disabled={current === 0} className="grid h-7 w-7 place-items-center border border-line text-ink-2 disabled:opacity-40"><CaretLeft size={12} /></button>
                <span className="mono-num min-w-8 text-center text-[10px] text-ink-3">{current + 1}/{notes.length}</span>
                <button type="button" aria-label="Next note" onClick={() => setCurrent(c => Math.min(notes.length - 1, c + 1))} disabled={current >= notes.length - 1} className="grid h-7 w-7 place-items-center border border-line text-ink-2 disabled:opacity-40"><CaretRight size={12} /></button>
                <button type="button" aria-label="New note" onClick={addNote} className="grid h-7 w-7 place-items-center border border-line text-ink-2 hover:text-ink"><Plus size={12} weight="bold" /></button>
                <button type="button" aria-label="Delete note" onClick={deleteNote} className="grid h-7 w-7 place-items-center border border-line text-ink-2 hover:text-ink"><Trash size={12} /></button>
                <button type="button" aria-label="Save (Ctrl+S)" onClick={() => { try { localStorage.setItem(KEY, JSON.stringify(notes)); } catch { /* ignore */ } }} className="grid h-7 w-7 place-items-center border border-line text-ink-2 hover:text-ink"><FloppyDisk size={12} /></button>
                <button type="button" aria-label="Close notepad" onClick={() => setOpen(false)} className="grid h-7 w-7 place-items-center border border-line text-ink-2 hover:text-ink"><X size={13} weight="bold" /></button>
              </div>
            </div>
            {minimized ? null : (<>
            <VoiceBar onTranscript={appendTranscript} />
            <textarea
              ref={textareaRef}
              value={note?.body ?? ""}
              onChange={e => updateBody(e.target.value)}
              placeholder="Write… (Ctrl+S / Win+S saves)"
              aria-label="Note text"
              className="min-h-0 flex-1 resize-none bg-transparent px-3 py-3 text-[13px] leading-relaxed text-ink outline-none placeholder:text-ink-3"
            />
            <div className="flex items-center justify-between border-t border-line px-3 py-2 font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3">
              <span>auto-saves locally</span>
              <span>esc to hide</span>
            </div>
            <div
              role="separator"
              aria-orientation="horizontal"
              aria-label="Resize notepad corner"
              onPointerDown={e => { setCursor("nwse"); startResize(e); }}
              onMouseEnter={() => setCursor("nwse")}
              onMouseLeave={() => setCursor("default")}
              className="flex h-4 items-center justify-end px-2 cursor-nwse-resize touch-none bg-transparent transition-colors hover:bg-accent/40"
            >
              <CornersOut className="rotate-45 text-ink-3" size={10} />
            </div>
            </>)}
          </motion.aside>
        )}
      </AnimatePresence>
    </>
  );
}

type SpeechResult = { results: ArrayLike<ArrayLike<{ transcript: string }>> };
type Recognition = {
  lang: string;
  continuous: boolean;
  interimResults: boolean;
  onresult: ((e: SpeechResult) => void) | null;
  onerror: (() => void) | null;
  onend: (() => void) | null;
  start: () => void;
  stop: () => void;
};
type RecognitionCtor = new () => Recognition;

function speechRecognitionCtor(): RecognitionCtor | null {
  const w = window as unknown as {
    SpeechRecognition?: RecognitionCtor;
    webkitSpeechRecognition?: RecognitionCtor;
  };
  return w.SpeechRecognition ?? w.webkitSpeechRecognition ?? null;
}

function VoiceBar({ onTranscript }: { onTranscript: (text: string) => void }) {
  const [voice, setVoice] = useState<VoiceState>(DEFAULT_VOICE);
  const [listening, setListening] = useState(false);
  const [supported, setSupported] = useState(false);
  const recogRef = useRef<Recognition | null>(null);

  useEffect(() => {
    setVoice(loadVoice());
    setSupported(speechRecognitionCtor() !== null);
  }, []);

  useEffect(() => {
    try { localStorage.setItem(SETTINGS_KEY, JSON.stringify(voice)); } catch { /* ignore */ }
  }, [voice]);

  useEffect(() => () => recogRef.current?.stop(), []);

  if (!voice.enabled) return null;

  function stop() {
    recogRef.current?.stop();
    recogRef.current = null;
    setListening(false);
  }

  function toggle() {
    if (listening) {
      stop();
      return;
    }
    const SR = speechRecognitionCtor();
    if (!SR) return;
    const r = new SR();
    r.lang = "en-US";
    r.continuous = true;
    r.interimResults = false;
    r.onresult = e => {
      let text = "";
      for (let i = 0; i < e.results.length; i++) {
        text += e.results[i]?.[0]?.transcript ?? "";
      }
      if (text.trim()) onTranscript(text);
    };
    r.onerror = stop;
    r.onend = stop;
    recogRef.current = r;
    r.start();
    setListening(true);
  }

  return (
    <div className="flex items-center gap-2 border-b border-line px-3 py-2">
      <button type="button" onClick={toggle} disabled={!supported} aria-pressed={listening} aria-label={listening ? "Stop voice input" : "Start voice input"} className={cn("grid h-7 w-7 place-items-center border disabled:opacity-40", listening ? "border-accent bg-accent text-accent-ink" : "border-line text-ink-2")}>
        {listening ? <Square size={11} weight="fill" /> : <Microphone size={12} />}
      </button>
      <span className="font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3">
        {!supported ? "voice input unavailable in this browser" : listening ? "listening…" : voice.provider === "local" ? `local · ${voice.model}` : `api · ${voice.model}`}
      </span>
    </div>
  );
}

export { loadVoice, DEFAULT_VOICE };
