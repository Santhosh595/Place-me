"use client";

import { useEffect } from "react";
import { applyAppearance, loadAppearance, type Appearance } from "@/lib/appearance";

export function AppearanceRuntime() {
  useEffect(() => {
    function apply(value: Appearance) {
      applyAppearance(value);
    }

    let current = loadAppearance();
    apply(current);

    function onLocal() {
      current = loadAppearance();
      apply(current);
    }
    function onCustom(event: Event) {
      current = (event as CustomEvent<Appearance>).detail ?? loadAppearance();
      apply(current);
    }
    function onStorage(event: StorageEvent) {
      if (event.key === "career-appearance") onLocal();
    }

    const observer = new MutationObserver(() => apply(current));
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });

    window.addEventListener("career-appearance-change", onCustom);
    window.addEventListener("storage", onStorage);
    return () => {
      observer.disconnect();
      window.removeEventListener("career-appearance-change", onCustom);
      window.removeEventListener("storage", onStorage);
    };
  }, []);

  return null;
}
