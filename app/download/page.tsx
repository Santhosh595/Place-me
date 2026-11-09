"use client";

import { Suspense } from "react";
import { Starfield } from "@/components/download/starfield";
import { InstallPopup } from "@/components/download/install-popup";

export default function DownloadPage() {
  return (
    <div className="relative grid min-h-[100dvh] place-items-center overflow-hidden bg-black px-5 py-10 text-white">
      <Starfield />
      <Suspense fallback={null}>
        <InstallPopup />
      </Suspense>
      <p className="pointer-events-none absolute bottom-5 left-0 right-0 text-center font-mono text-[11px] tracking-[0.08em] text-white/40">
        Local first · nothing uploaded
      </p>
    </div>
  );
}
