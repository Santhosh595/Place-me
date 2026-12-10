export type AccentId = "mono" | "green" | "blue" | "violet" | "amber" | "rose" | "cyan" | "custom";
export type BackgroundId = "default" | "black" | "navy" | "warm" | "paper";
export type FontId = "geist" | "grotesk" | "editorial" | "terminal" | "rounded";
export type RadiusId = "sharp" | "soft" | "round";
export type TextSizeId = "small" | "medium" | "large" | "xlarge";
export type WallpaperId = "none" | "graphite" | "navy" | "warm" | "paper" | "custom";
export type WallpaperFitId = "cover" | "contain" | "tile";
export type WallpaperPositionId = "center" | "top" | "bottom" | "left" | "right";

export type Appearance = {
  accent: AccentId;
  customAccent: string;
  background: BackgroundId;
  font: FontId;
  radius: RadiusId;
  textSize: TextSizeId;
  grid: boolean;
  grain: boolean;
  showAnimations: boolean;
  showDiagrams: boolean;
  showSources: boolean;
  /** Background image layer. "none" keeps today's solid canvas. */
  wallpaper: WallpaperId;
  wallpaperFit: WallpaperFitId;
  wallpaperPosition: WallpaperPositionId;
  /** 0..100 — surface opacity for glass panels (100 = current solid). */
  glassOpacity: number;
  /** 0..32px backdrop blur on glass panels. */
  glassBlur: number;
  /** 0..100 — wallpaper dimming scrim strength for readability. */
  wallpaperDim: number;
  /** Selected custom wallpaper id (library), when wallpaper="custom". */
  customWallpaperId: string | null;
  /** Panel border + soft shadow on glass surfaces. */
  glassBorders: boolean;
  glassShadows: boolean;
};

export const DEFAULT_APPEARANCE: Appearance = {
  accent: "mono",
  customAccent: "#4ade80",
  background: "default",
  font: "geist",
  radius: "sharp",
  textSize: "medium",
  grid: true,
  grain: true,
  showAnimations: true,
  showDiagrams: true,
  showSources: true,
  wallpaper: "none",
  wallpaperFit: "cover",
  wallpaperPosition: "center",
  glassOpacity: 100,
  glassBlur: 0,
  wallpaperDim: 55,
  customWallpaperId: null,
  glassBorders: true,
  glassShadows: false,
};

export const ACCENTS: { id: AccentId; label: string; swatch: string }[] = [
  { id: "mono", label: "Monochrome", swatch: "#fafafa" },
  { id: "green", label: "Signal green", swatch: "#4ade80" },
  { id: "blue", label: "Cobalt", swatch: "#60a5fa" },
  { id: "violet", label: "Violet", swatch: "#a78bfa" },
  { id: "amber", label: "Amber", swatch: "#fbbf24" },
  { id: "rose", label: "Rose", swatch: "#fb7185" },
  { id: "cyan", label: "Cyan", swatch: "#22d3ee" },
];

export const BACKGROUNDS: { id: BackgroundId; label: string; swatch: string }[] = [
  { id: "default", label: "Graphite", swatch: "#0a0a0b" },
  { id: "black", label: "Black", swatch: "#000000" },
  { id: "navy", label: "Navy", swatch: "#070b12" },
  { id: "warm", label: "Warm", swatch: "#0c0a08" },
  { id: "paper", label: "Paper", swatch: "#f4f0e8" },
];

export const FONTS: { id: FontId; label: string; sample: string }[] = [
  { id: "geist", label: "Geist", sample: "Aa" },
  { id: "grotesk", label: "Grotesk", sample: "Aa" },
  { id: "editorial", label: "Editorial", sample: "Aa" },
  { id: "terminal", label: "Terminal", sample: "Aa" },
  { id: "rounded", label: "Rounded", sample: "Aa" },
];

export const WALLPAPERS: { id: Exclude<WallpaperId, "custom">; label: string; css: string }[] = [
  { id: "none", label: "None (solid)", css: "none" },
  { id: "graphite", label: "Graphite mist", css: "radial-gradient(1200px 800px at 20% 10%, #2a2f3a 0%, #14171d 45%, #0a0a0b 100%)" },
  { id: "navy", label: "Deep navy", css: "radial-gradient(1000px 700px at 80% 0%, #16305e 0%, #0a1526 55%, #070b12 100%)" },
  { id: "warm", label: "Warm dusk", css: "radial-gradient(1000px 700px at 15% 85%, #4a2c17 0%, #1d130b 55%, #0c0a08 100%)" },
  { id: "paper", label: "Paper light", css: "radial-gradient(1000px 700px at 50% 0%, #ffffff 0%, #efe9dc 60%, #e8e1d2 100%)" },
];

export const WALLPAPER_CUSTOM_KEY = "career-wallpaper-custom";
/** Library of user-uploaded wallpapers: id -> data URL (localStorage). */
export type CustomWallpaper = { id: string; name: string; url: string };
export const WALLPAPER_LIBRARY_KEY = "career-wallpaper-library:v1";

export const TEXT_SIZES: { id: TextSizeId; label: string; sample: string; scale: number }[] = [
  { id: "small", label: "Compact", sample: "Aa", scale: 0.9 },
  { id: "medium", label: "Standard", sample: "Aa", scale: 1 },
  { id: "large", label: "Large", sample: "Aa", scale: 1.15 },
  { id: "xlarge", label: "Extra large", sample: "Aa", scale: 1.3 },
];

export const TEXT_SCALES: Record<TextSizeId, number> = {
  small: 0.9,
  medium: 1,
  large: 1.15,
  xlarge: 1.3,
};

export const FONT_STACKS: Record<FontId, string> = {
  geist: "var(--font-geist), ui-sans-serif, system-ui, sans-serif",
  grotesk: '"Helvetica Neue", "Arial Narrow", Arial, sans-serif',
  editorial: 'Georgia, "Times New Roman", ui-serif, serif',
  terminal: "var(--font-geist-mono), ui-monospace, monospace",
  rounded: '"Trebuchet MS", "Avenir Next", ui-rounded, sans-serif',
};

export const ACCENT_VALUES: Record<Exclude<AccentId, "mono" | "custom">, { dark: string; light: string }> = {
  green: { dark: "#4ade80", light: "#15803d" },
  blue: { dark: "#60a5fa", light: "#1d4ed8" },
  violet: { dark: "#a78bfa", light: "#6d28d9" },
  amber: { dark: "#fbbf24", light: "#b45309" },
  rose: { dark: "#fb7185", light: "#be123c" },
  cyan: { dark: "#22d3ee", light: "#0e7490" },
};

type Palette = {
  canvas: string;
  canvas2: string;
  surface: string;
  raise: string;
  line: string;
  lineStrong: string;
  ink: string;
  ink2: string;
  ink3: string;
  grid: string;
};

export const BACKGROUNDS_DARK: Record<BackgroundId, Palette | null> = {
  default: null,
  black: {
    canvas: "#000000", canvas2: "#050506", surface: "#0a0a0c", raise: "#121214",
    line: "rgba(255,255,255,0.10)", lineStrong: "rgba(255,255,255,0.20)",
    ink: "#f5f5f7", ink2: "#a9a9b2", ink3: "#85858f", grid: "rgba(255,255,255,0.025)",
  },
  navy: {
    canvas: "#070b12", canvas2: "#0a1019", surface: "#0d1521", raise: "#142031",
    line: "rgba(190,214,255,0.11)", lineStrong: "rgba(190,214,255,0.23)",
    ink: "#eef4ff", ink2: "#a5b5cc", ink3: "#7f91aa", grid: "rgba(190,214,255,0.035)",
  },
  warm: {
    canvas: "#0c0a08", canvas2: "#100d0a", surface: "#15110d", raise: "#1e1812",
    line: "rgba(255,235,210,0.10)", lineStrong: "rgba(255,235,210,0.21)",
    ink: "#f7f0e8", ink2: "#bfb2a3", ink3: "#96897b", grid: "rgba(255,235,210,0.03)",
  },
  paper: {
    canvas: "#11100e", canvas2: "#171511", surface: "#1d1a15", raise: "#26221b",
    line: "rgba(255,244,220,0.10)", lineStrong: "rgba(255,244,220,0.22)",
    ink: "#f8f1df", ink2: "#c3b8a2", ink3: "#9b907b", grid: "rgba(255,244,220,0.03)",
  },
};

export const BACKGROUNDS_LIGHT: Record<BackgroundId, Palette | null> = {
  default: null,
  black: {
    canvas: "#ffffff", canvas2: "#f4f4f5", surface: "#fafafa", raise: "#ffffff",
    line: "rgba(9,9,11,0.12)", lineStrong: "rgba(9,9,11,0.26)",
    ink: "#09090b", ink2: "#4b4b55", ink3: "#696973", grid: "rgba(9,9,11,0.035)",
  },
  navy: {
    canvas: "#eef3fb", canvas2: "#e6edf8", surface: "#f8fbff", raise: "#ffffff",
    line: "rgba(20,45,90,0.13)", lineStrong: "rgba(20,45,90,0.28)",
    ink: "#0b1728", ink2: "#41556e", ink3: "#5f728a", grid: "rgba(20,45,90,0.04)",
  },
  warm: {
    canvas: "#f7f1e8", canvas2: "#f0e8dc", surface: "#fffaf2", raise: "#ffffff",
    line: "rgba(70,45,20,0.14)", lineStrong: "rgba(70,45,20,0.28)",
    ink: "#1d150c", ink2: "#5e4d39", ink3: "#7a6751", grid: "rgba(70,45,20,0.04)",
  },
  paper: {
    canvas: "#f4f0e8", canvas2: "#ece7dc", surface: "#fbf8f2", raise: "#ffffff",
    line: "rgba(50,40,25,0.14)", lineStrong: "rgba(50,40,25,0.30)",
    ink: "#16130e", ink2: "#5a5245", ink3: "#766d5e", grid: "rgba(50,40,25,0.04)",
  },
};

export function loadAppearance(): Appearance {
  try {
    const raw = localStorage.getItem("career-appearance");
    if (!raw) return DEFAULT_APPEARANCE;
    const parsed = JSON.parse(raw) as Partial<Appearance>;
    return { ...DEFAULT_APPEARANCE, ...parsed };
  } catch {
    return DEFAULT_APPEARANCE;
  }
}

export function saveAppearance(value: Appearance): void {
  try {
    localStorage.setItem("career-appearance", JSON.stringify(value));
  } catch {
    /* storage can be blocked; the preview still applies for this session */
  }
  window.dispatchEvent(new CustomEvent("career-appearance-change", { detail: value }));
}

function luminance(hex: string): number {
  const value = hex.replace("#", "");
  const full = value.length === 3 ? value.split("").map((c) => c + c).join("") : value;
  const channels = [0, 2, 4].map((index) => {
    const channel = parseInt(full.slice(index, index + 2), 16) / 255;
    return channel <= 0.03928 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * channels[0] + 0.7152 * channels[1] + 0.0722 * channels[2];
}

export function contrastInk(hex: string): string {
  return luminance(hex) > 0.45 ? "#0a0a0b" : "#fafafa";
}

export function applyAppearance(value: Appearance, root = document.documentElement): void {
  const dark = root.dataset.theme !== "light";
  const vars: [string, string | null][] = [];

  if (value.accent === "mono") {
    vars.push(["accent", null], ["accent-ink", null], ["ring", null]);
  } else if (value.accent === "custom") {
    const accent = value.customAccent;
    vars.push(["accent", accent], ["accent-ink", contrastInk(accent)], ["ring", accent]);
  } else {
    const accent = ACCENT_VALUES[value.accent]?.[dark ? "dark" : "light"] ?? value.customAccent;
    vars.push(["accent", accent], ["accent-ink", contrastInk(accent)], ["ring", accent]);
  }

  const palette = (dark ? BACKGROUNDS_DARK : BACKGROUNDS_LIGHT)[value.background];
  if (palette) {
    vars.push(
      ["canvas", palette.canvas], ["canvas-2", palette.canvas2], ["surface", palette.surface],
      ["raise", palette.raise], ["line", palette.line], ["line-strong", palette.lineStrong],
      ["ink", palette.ink], ["ink-2", palette.ink2], ["ink-3", palette.ink3],
      ["grid", value.grid ? palette.grid : "transparent"],
    );
  } else if (!value.grid) {
    vars.push(["grid", "transparent"]);
  } else {
    vars.push(["canvas", null], ["canvas-2", null], ["surface", null], ["raise", null],
      ["line", null], ["line-strong", null], ["ink", null], ["ink-2", null], ["ink-3", null],
      ["grid", null]);
  }

  for (const [name, next] of vars) {
    if (next === null) root.style.removeProperty(`--${name}`);
    else root.style.setProperty(`--${name}`, next);
  }

  // Wallpaper + glass layer variables. The fixed .wallpaper-layer in
  // globals.css reads these; custom images come from WALLPAPER_CUSTOM_KEY
  // (data URL) so they survive reloads without a backend upload.
  const customUrl = (() => {
    if (value.wallpaper !== "custom") return null;
    try {
      const lib = JSON.parse(localStorage.getItem(WALLPAPER_LIBRARY_KEY) || "[]") as CustomWallpaper[];
      const byId = value.customWallpaperId
        ? lib.find((w) => w.id === value.customWallpaperId)?.url
        : null;
      return byId ?? localStorage.getItem(WALLPAPER_CUSTOM_KEY);
    } catch {
      return null;
    }
  })();
  const builtin = WALLPAPERS.find((w) => w.id === value.wallpaper);
  const wallpaperImage =
    value.wallpaper === "custom" && customUrl
      ? `url("${customUrl}")`
      : builtin && builtin.id !== "none"
        ? builtin.css
        : "none";
  root.style.setProperty("--wallpaper-image", wallpaperImage);
  root.style.setProperty("--wallpaper-size", value.wallpaperFit);
  root.style.setProperty(
    "--wallpaper-position",
    value.wallpaperPosition === "center" ? "center" : value.wallpaperPosition,
  );
  root.style.setProperty("--wallpaper-dim", String(Math.max(0, Math.min(100, value.wallpaperDim)) / 100));
  root.style.setProperty("--glass-opacity", String(Math.max(35, Math.min(100, value.glassOpacity)) / 100));
  root.style.setProperty("--glass-blur", `${Math.max(0, Math.min(32, value.glassBlur))}px`);
  root.dataset.wallpaper = value.wallpaper;
  root.dataset.glassBorders = value.glassBorders ? "on" : "off";
  root.dataset.glassShadows = value.glassShadows ? "on" : "off";
  root.style.setProperty("--font-app", FONT_STACKS[value.font] ?? FONT_STACKS.geist);
  root.style.setProperty("--text-scale", String(TEXT_SCALES[value.textSize] ?? 1));
  root.dataset.radius = value.radius;
  root.dataset.textSize = value.textSize;
  root.dataset.grain = value.grain ? "on" : "off";
  document.body.dataset.grain = value.grain ? "on" : "off";
  root.dataset.animations = value.showAnimations ? "on" : "off";
  root.dataset.diagrams = value.showDiagrams ? "on" : "off";
  root.dataset.sources = value.showSources ? "on" : "off";
}
