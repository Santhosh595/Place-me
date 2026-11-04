"use client";

import { useEffect, useState } from "react";

export function ThemeToggle() {
  const [theme, setTheme] = useState<"dark" | "light">("dark");

  useEffect(() => {
    function sync() {
      const current = document.documentElement.dataset.theme;
      if (current === "light" || current === "dark") setTheme(current);
    }
    sync();
    const observer = new MutationObserver(sync);
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    window.addEventListener("storage", sync);
    return () => {
      observer.disconnect();
      window.removeEventListener("storage", sync);
    };
  }, []);

  function toggle(next: "dark" | "light") {
    setTheme(next);
    document.documentElement.dataset.theme = next;
    try {
      localStorage.setItem("career-theme", next);
    } catch {
      /* storage can be blocked; the theme still applies for this session */
    }
  }

  return (
    <label className="theme-switch" title={theme === "dark" ? "Switch to light background" : "Switch to dark background"}>
      <input
        type="checkbox"
        checked={theme === "light"}
        onChange={(event) => toggle(event.target.checked ? "light" : "dark")}
        aria-label={theme === "dark" ? "Use light background" : "Use dark background"}
      />
      <span className="switch-slider" aria-hidden />
    </label>
  );
}
