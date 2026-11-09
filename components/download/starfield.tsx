"use client";

import { useEffect, useRef } from "react";

type Star = { x: number; y: number; r: number; a: number; vy: number; vx: number };
type Packet = { x: number; y: number; s: number; v: number; hue: boolean };

export function Starfield() {
  const ref = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const canvas = ref.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    let raf = 0;
    let W = 0, H = 0;
    let stars: Star[] = [];
    let packets: Packet[] = [];

    const resize = () => {
      W = canvas.width = window.innerWidth;
      H = canvas.height = window.innerHeight;
      const count = Math.min(190, Math.floor((W * H) / 9000));
      stars = Array.from({ length: count }, () => ({
        x: Math.random() * W,
        y: Math.random() * H,
        r: Math.random() * 1.4 + 0.2,
        a: Math.random() * 0.55 + 0.15,
        vy: Math.random() * 0.16 + 0.03,
        vx: (Math.random() - 0.5) * 0.05,
      }));
      packets = Array.from({ length: 26 }, () => ({
        x: Math.random() * W,
        y: Math.random() * H,
        s: Math.random() * 1.6 + 0.5,
        v: Math.random() * 0.6 + 0.15,
        hue: Math.random() > 0.82,
      }));
    };

    const draw = () => {
      ctx.clearRect(0, 0, W, H);
      const g = ctx.createRadialGradient(W * 0.72, H * 0.22, 0, W * 0.72, H * 0.22, Math.max(W, H) * 0.55);
      g.addColorStop(0, "rgba(255,255,255,.10)");
      g.addColorStop(0.35, "rgba(120,120,120,.05)");
      g.addColorStop(1, "rgba(0,0,0,0)");
      ctx.fillStyle = g;
      ctx.fillRect(0, 0, W, H);
      for (const s of stars) {
        s.y += s.vy;
        s.x += s.vx;
        if (s.y > H + 4) { s.y = -4; s.x = Math.random() * W; }
        if (s.x > W + 4) s.x = -4;
        if (s.x < -4) s.x = W + 4;
        ctx.beginPath();
        ctx.arc(s.x, s.y, s.r, 0, Math.PI * 2);
        ctx.fillStyle = `rgba(255,255,255,${s.a})`;
        ctx.fill();
      }
      for (const p of packets) {
        p.y += p.v;
        p.x += Math.sin(p.y * 0.01) * 0.15;
        if (p.y > H + 10) { p.y = -10; p.x = Math.random() * W; }
        ctx.fillStyle = p.hue ? "rgba(255,255,255,.75)" : "rgba(255,255,255,.22)";
        ctx.fillRect(p.x, p.y, p.s, p.s * 7);
      }
      raf = requestAnimationFrame(draw);
    };

    resize();
    window.addEventListener("resize", resize);
    raf = requestAnimationFrame(draw);
    return () => {
      cancelAnimationFrame(raf);
      window.removeEventListener("resize", resize);
    };
  }, []);

  return <canvas ref={ref} aria-hidden className="pointer-events-none fixed inset-0 -z-10 h-full w-full" />;
}
