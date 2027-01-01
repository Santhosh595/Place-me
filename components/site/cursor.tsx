"use client";

/**
 * Custom cursor for the marketing site only (Apple-design: pointer-down
 * feedback, 1:1 tracking via motion values, springs inherit velocity).
 * Dot tracks instantly, ring trails on a critically-damped spring, expands
 * over interactive elements, and compresses on press. Disabled entirely on
 * touch / coarse pointers and under prefers-reduced-motion.
 */
import { motion, useMotionValue, useReducedMotion, useSpring } from "motion/react";
import { useEffect, useState } from "react";

export function SiteCursor({ night = false }: { night?: boolean }) {
  const reduce = useReducedMotion();
  const [enabled, setEnabled] = useState(false);
  const [hovering, setHovering] = useState(false);
  const [pressed, setPressed] = useState(false);
  const [visible, setVisible] = useState(false);
  const x = useMotionValue(-100);
  const y = useMotionValue(-100);
  const ringX = useSpring(x, { stiffness: 260, damping: 24, mass: 0.6 });
  const ringY = useSpring(y, { stiffness: 260, damping: 24, mass: 0.6 });

  useEffect(() => {
    if (reduce) return;
    const fine = window.matchMedia("(pointer: fine)").matches;
    if (!fine) return;
    setEnabled(true);
    document.documentElement.classList.add("site-cursor-on");

    function onMove(e: PointerEvent) {
      x.set(e.clientX);
      y.set(e.clientY);
      setVisible(true);
      const t = e.target as HTMLElement | null;
      setHovering(Boolean(t?.closest('a, button, [role="button"], input, select, textarea, [data-cursor]')));
    }
    function onDown() { setPressed(true); }
    function onUp() { setPressed(false); }
    function onLeave() { setVisible(false); }
    window.addEventListener("pointermove", onMove, { passive: true });
    window.addEventListener("pointerdown", onDown);
    window.addEventListener("pointerup", onUp);
    document.documentElement.addEventListener("pointerleave", onLeave);
    return () => {
      document.documentElement.classList.remove("site-cursor-on");
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerdown", onDown);
      window.removeEventListener("pointerup", onUp);
      document.documentElement.removeEventListener("pointerleave", onLeave);
    };
  }, [reduce, x, y]);

  if (!enabled || reduce) return null;
  const ring = pressed ? 0.72 : hovering ? 1.9 : 1;
  return (
    <div aria-hidden className="pointer-events-none fixed inset-0 z-[90] hidden [@media(pointer:fine)]:block">
      <motion.div
        style={{ x: ringX, y: ringY, rotate: night ? 0 : undefined }}
        animate={{ scale: ring, opacity: visible ? 1 : 0, rotate: night ? 360 : 0 }}
        transition={night
          ? { scale: { type: "spring", stiffness: 320, damping: 22 }, rotate: { duration: 5, repeat: Infinity, ease: "linear" } }
          : { type: "spring", stiffness: 320, damping: 22 }}
        className={night
          ? "absolute left-0 top-0 -ml-[18px] -mt-[18px] h-9 w-9 rounded-full border-2 border-dashed border-white/75"
          : "absolute left-0 top-0 -ml-[17px] -mt-[17px] h-[34px] w-[34px] rounded-full border-2 border-ink/60"}
      />
      <motion.div
        style={{ x, y }}
        animate={{ scale: pressed ? 0.5 : 1, opacity: visible ? 1 : 0, rotate: night ? 405 : 0 }}
        transition={{ type: "spring", stiffness: 500, damping: 30 }}
        className={night ? "absolute left-0 top-0 -ml-[4px] -mt-[4px] h-2 w-2 bg-white" : "absolute left-0 top-0 -ml-[3px] -mt-[3px] h-[6px] w-[6px] rounded-full bg-ink"}
      />
      {hovering ? (
        <motion.div
          style={{ x, y }}
          initial={{ opacity: 0 }}
          animate={{ opacity: visible ? 1 : 0 }}
          className="absolute left-0 top-0 ml-[14px] mt-[10px] font-mono text-[9px] uppercase tracking-[0.2em] text-[color:var(--sketch-red)]"
        >
          open
        </motion.div>
      ) : null}
    </div>
  );
}
