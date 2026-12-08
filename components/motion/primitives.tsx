"use client";

import { motion, useInView, useReducedMotion, useSpring, useTransform } from "motion/react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { cn } from "@/lib/utils";

/**
 * Reduced-motion preference, safe for hydration.
 *
 * `useReducedMotion` reads `window.matchMedia` after mount, so the first
 * client render differs from server HTML for reduced-motion readers —
 * React error #418. Gating on `mounted` keeps the first client render
 * identical to the server's, then applies the preference.
 */
function useMountedReducedMotion() {
  const reduce = useReducedMotion();
  const [mounted, setMounted] = useState(false);
  useEffect(() => setMounted(true), []);
  return mounted && reduce;
}
const EASE = [0.16, 1, 0.3, 1] as const;

/**
 * Content that arrives on load, in sequence.
 *
 * Deliberately NOT `whileInView`: content below the fold would stay at opacity
 * 0 until scrolled, which reads as a broken page in a full-page capture and is
 * worse for anyone who lands mid-document. Pages here are short; loading the
 * whole thing once is the honest animation.
 */
export function Reveal({
  children,
  delay = 0,
  y = 14,
  className,
}: {
  children: ReactNode;
  delay?: number;
  y?: number;
  className?: string;
}) {
  const reduce = useMountedReducedMotion();
  return (
    <motion.div
      className={className}
      initial={reduce ? false : { opacity: 0, y }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: 0.32, delay, ease: EASE }}
    >
      {children}
    </motion.div>
  );
}

/** Parent for a sequenced list. Children must be `StaggerItem`. */
export function Stagger({
  children,
  className,
  step = 0.03,
}: {
  children: ReactNode;
  className?: string;
  step?: number;
}) {
  const reduce = useMountedReducedMotion();
  return (
    <motion.div
      className={cn("min-w-0", className)}
      initial={reduce ? false : "hidden"}
      animate="show"
      variants={{
        hidden: {},
        show: { transition: { staggerChildren: step, delayChildren: 0.02 } },
      }}
    >
      {children}
    </motion.div>
  );
}

export function StaggerItem({
  children,
  className,
  y = 12,
}: {
  children: ReactNode;
  className?: string;
  y?: number;
}) {
  const reduce = useMountedReducedMotion();
  return (
    <motion.div
      className={cn("min-w-0", className)}
      variants={{
        hidden: reduce ? { opacity: 0 } : { opacity: 0, y },
        show: { opacity: 1, y: 0, transition: { duration: 0.3, ease: EASE } },
      }}
    >
      {children}
    </motion.div>
  );
}

/**
 * A number that rolls to its value on first view.
 *
 * Only ever fed a value that already came from the API — it animates a real
 * figure, it does not invent one.
 */
export function CountUp({ value, className }: { value: number; className?: string }) {
  const reduce = useMountedReducedMotion();
  const ref = useRef<HTMLSpanElement>(null);
  const inView = useInView(ref, { once: true, amount: 0.6 });
  const spring = useSpring(0, { stiffness: 90, damping: 22, mass: 0.6 });
  const text = useTransform(spring, (n) => Math.round(n).toLocaleString("en-US"));

  useEffect(() => {
    if (reduce) {
      spring.set(value);
      return;
    }
    if (inView) spring.set(value);
  }, [inView, reduce, spring, value]);

  if (reduce) {
    return <span className={className}>{value.toLocaleString("en-US")}</span>;
  }
  return (
    <span ref={ref} className={className}>
      <motion.span>{text}</motion.span>
    </span>
  );
}

/** A hairline that draws itself, left to right, once. */
export function Sweep({ className }: { className?: string }) {
  const reduce = useMountedReducedMotion();
  return (
    <motion.div
      className={cn("h-px w-full origin-left bg-line-strong", className)}
      initial={reduce ? false : { scaleX: 0 }}
      whileInView={reduce ? undefined : { scaleX: 1 }}
      viewport={{ once: true }}
      transition={{ duration: 0.6, ease: EASE }}
    />
  );
}

/** Adds a physical press and a 1px lift on pointer devices. */
export function PressableCard({
  children,
  className,
  onClick,
  ariaLabel,
}: {
  children: ReactNode;
  className?: string;
  onClick?: () => void;
  ariaLabel?: string;
}) {
  const reduce = useMountedReducedMotion();
  return (
    <motion.div
      role={onClick ? "button" : undefined}
      tabIndex={onClick ? 0 : undefined}
      aria-label={ariaLabel}
      onClick={onClick}
      onKeyDown={(event) => {
        if (onClick && (event.key === "Enter" || event.key === " ")) {
          event.preventDefault();
          onClick();
        }
      }}
      whileHover={reduce || !onClick ? undefined : { y: -2 }}
      whileTap={onClick && !reduce ? { scale: 0.99 } : undefined}
      transition={{ duration: 0.18, ease: EASE }}
      className={cn(onClick && "cursor-pointer", className)}
    >
      {children}
    </motion.div>
  );
}
