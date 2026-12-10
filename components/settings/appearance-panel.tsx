"use client";

import { useEffect, useState } from "react";
import { ArrowCounterClockwise, Check } from "@phosphor-icons/react";
import {
  ACCENTS,
  BACKGROUNDS,
  DEFAULT_APPEARANCE,
  FONTS,
  TEXT_SIZES,
  WALLPAPERS,
  WALLPAPER_CUSTOM_KEY,
  WALLPAPER_LIBRARY_KEY,
  type CustomWallpaper,
  applyAppearance,
  contrastInk,
  loadAppearance,
  saveAppearance,
  type Appearance,
} from "@/lib/appearance";
import { Button, Panel, PanelHead } from "@/components/ui/kit";
import { Field, Input } from "@/components/ui/form";
import { cn } from "@/lib/utils";

function Swatch({
  active,
  swatch,
  label,
  onClick,
}: {
  active: boolean;
  swatch: string;
  label: string;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-pressed={active}
      className={cn(
        "group flex min-h-11 sm:min-h-0 min-w-0 items-center gap-2 border px-2 py-1.5 text-left transition-colors",
        active ? "border-accent bg-raise" : "border-line hover:border-line-strong",
      )}
    >
      <span
        className="grid h-5 w-5 shrink-0 place-items-center border border-black/20"
        style={{ background: swatch, color: contrastInk(swatch) }}
      >
        {active ? <Check size={10} weight="bold" /> : null}
      </span>
      <span className="truncate text-[11px] text-ink-2">{label}</span>
    </button>
  );
}

export function AppearancePanel() {
  const [value, setValue] = useState<Appearance>(DEFAULT_APPEARANCE);
  const [ready, setReady] = useState(false);
  const [library, setLibrary] = useState<CustomWallpaper[]>([]);
  const [uploadError, setUploadError] = useState<string | null>(null);
  const [appliedNote, setAppliedNote] = useState<string | null>(null);

  useEffect(() => {
    setValue(loadAppearance());
    try {
      const rawLib = localStorage.getItem(WALLPAPER_LIBRARY_KEY);
      let lib: CustomWallpaper[] = rawLib ? (JSON.parse(rawLib) as CustomWallpaper[]) : [];
      if (!Array.isArray(lib)) lib = [];
      if (lib.length === 0) {
        const legacy = localStorage.getItem(WALLPAPER_CUSTOM_KEY);
        if (legacy) {
          lib = [{ id: "legacy", name: "Your photo", url: legacy }];
          localStorage.setItem(WALLPAPER_LIBRARY_KEY, JSON.stringify(lib));
        }
      }
      setLibrary(lib);
    } catch {
      setLibrary([]);
    }
    setReady(true);
  }, []);

  function update(next: Partial<Appearance>) {
    const merged = { ...value, ...next };
    setValue(merged);
    applyAppearance(merged);
    saveAppearance(merged);
    if (next.wallpaper !== undefined) {
      setAppliedNote(
        next.wallpaper === "none"
          ? "Background off — solid colour restored."
          : next.wallpaper === "custom"
            ? "Your photo applied across Place Me. It stays saved on this device."
            : "Background applied across Place Me.",
      );
    }
  }

  async function uploadWallpaper(file: File | undefined) {
    if (!file) return;
    setUploadError(null);
    if (!file.type.startsWith("image/")) {
      setUploadError("Choose an image file (PNG, JPEG, WebP, or GIF).");
      return;
    }
    if (file.size > 2_500_000) {
      setUploadError("That image is over 2.5 MB. Pick a smaller one so it stays light on phones.");
      return;
    }
    try {
      // Downscale to max 1920px wide via canvas to keep storage + paint cheap.
      const bitmap = await createImageBitmap(file);
      const scale = Math.min(1, 1920 / bitmap.width);
      const canvas = document.createElement("canvas");
      canvas.width = Math.max(1, Math.round(bitmap.width * scale));
      canvas.height = Math.max(1, Math.round(bitmap.height * scale));
      const ctx = canvas.getContext("2d");
      if (!ctx) throw new Error("could not decode image");
      ctx.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
      const dataUrl = canvas.toDataURL("image/jpeg", 0.82);
      const entry: CustomWallpaper = {
        id: `wp-${Date.now()}`,
        name: file.name.replace(/\.[^.]+$/, "") || "Your photo",
        url: dataUrl,
      };
      const nextLib = [entry, ...library].slice(0, 12);
      try {
        localStorage.setItem(WALLPAPER_LIBRARY_KEY, JSON.stringify(nextLib));
        localStorage.setItem(WALLPAPER_CUSTOM_KEY, dataUrl);
      } catch {
        setUploadError("Browser storage is full — delete a saved wallpaper, then upload again.");
        return;
      }
      setLibrary(nextLib);
      update({ wallpaper: "custom", customWallpaperId: entry.id });
    } catch (cause) {
      setUploadError(cause instanceof Error ? cause.message : "Could not read that image.");
    }
  }

  function sliderRow(label: string, display: string, min: number, max: number, val: number, onChange: (n: number) => void) {
    return (
      <label className="flex flex-col gap-1.5">
        <span className="flex items-center justify-between font-mono text-[9.5px] uppercase tracking-[0.14em] text-ink-3">
          <span>{label}</span>
          <span className="text-ink-2">{display}</span>
        </span>
        <input
          type="range"
          min={min}
          max={max}
          value={val}
          onChange={(event) => onChange(Number(event.target.value))}
          className="w-full accent-[var(--accent)]"
          aria-label={label}
        />
      </label>
    );
  }

  if (!ready) return null;

  return (
    <Panel id="settings-appearance">
      <PanelHead
        label="Appearance studio"
        action={
          <Button
            variant="quiet"
            onClick={() => {
              setValue(DEFAULT_APPEARANCE);
              applyAppearance(DEFAULT_APPEARANCE);
              saveAppearance(DEFAULT_APPEARANCE);
              try { localStorage.removeItem(WALLPAPER_CUSTOM_KEY); localStorage.removeItem(WALLPAPER_LIBRARY_KEY); } catch { /* ignore */ }
              setLibrary([]);
            }}
          >
            <ArrowCounterClockwise size={11} weight="bold" aria-hidden />
            Reset
          </Button>
        }
      />
      <div className="flex flex-col gap-5 p-4">
        <div>
          <div className="flex items-baseline justify-between gap-3">
            <p className="gutter">Accent</p>
            <span className="font-mono text-[9px] uppercase tracking-[0.1em] text-ink-3">one colour, every action</span>
          </div>
          <div className="mt-2 grid grid-cols-2 gap-1.5 sm:grid-cols-4">
            {ACCENTS.map((accent) => (
              <Swatch
                key={accent.id}
                active={value.accent === accent.id}
                swatch={accent.swatch}
                label={accent.label}
                onClick={() => update({ accent: accent.id })}
              />
            ))}
          </div>
          <div className="mt-2">
            <Field label="Custom accent" hint="Overrides the accent preset while selected presets stay available.">
              <div className="flex items-center gap-2">
                <Input
                  type="color"
                  value={value.customAccent}
                  onChange={(event) => update({ accent: "custom", customAccent: event.target.value })}
                  className="h-9 w-14 shrink-0 p-1"
                />
                <Input
                  value={value.customAccent}
                  onChange={(event) => update({ accent: "custom", customAccent: event.target.value })}
                  className="font-mono text-[11px]"
                  aria-label="Custom accent hex"
                />
              </div>
            </Field>
          </div>
        </div>

        <div>
          <p className="gutter">Wallpaper & glass</p>
          <p className="mt-1 text-[11px] leading-relaxed text-ink-3">
            A picture layer behind everything; cards stay readable glass above it.
            Uploads are downscaled and stored locally — never sent anywhere.
          </p>
          <div className="mt-2 grid grid-cols-2 gap-1.5 sm:grid-cols-3">
            {WALLPAPERS.map((w) => (
              <Swatch
                key={w.id}
                active={value.wallpaper === w.id}
                swatch={w.id === "none" ? "var(--canvas)" : w.css.includes("radial-gradient") ? "#3a4152" : w.css}
                label={w.label}
                onClick={() => update({ wallpaper: w.id })}
              />
            ))}
            <Swatch
              active={value.wallpaper === "custom"}
              swatch={library.find((w) => w.id === value.customWallpaperId)?.url ?? library[0]?.url ?? "#3a4152"}
              label={library.length > 0 ? "Your photo" : "Your photo (none yet)"}
              onClick={() => {
                const pick = library.find((w) => w.id === value.customWallpaperId) ?? library[0];
                if (pick) update({ wallpaper: "custom", customWallpaperId: pick.id });
              }}
            />
          </div>

          {appliedNote ? (
            <p role="status" className="border border-line bg-raise/60 px-3 py-2 text-[11px] text-ink-2">{appliedNote}</p>
          ) : null}
          <div className="mt-3 flex flex-col gap-3">
            <label className="inline-flex h-10 w-fit cursor-pointer items-center gap-2 border border-line-strong px-3.5 font-mono text-[11px] uppercase tracking-[0.12em] text-ink transition-colors hover:border-accent hover:bg-surface">
              Upload wallpaper
              <input
                type="file"
                accept="image/*"
                className="sr-only"
                onChange={(event) => void uploadWallpaper(event.target.files?.[0])}
              />
            </label>
            {uploadError ? <p role="alert" className="text-[11px] text-ink-2">{uploadError}</p> : null}
            <div>
              <p className="gutter">Saved wallpapers</p>
              {library.length === 0 ? (
                <p className="mt-2 border border-dashed border-line px-3 py-4 text-[11px] leading-relaxed text-ink-3">
                  Nothing saved yet. Upload a photo above — it lands here, gets applied immediately,
                  and you can switch or delete it anytime without re-uploading.
                </p>
              ) : (
                <div className="mt-2 grid grid-cols-2 gap-2 sm:grid-cols-3" role="list" aria-label="Saved wallpapers">
                  {library.map((entry) => {
                    const selected = value.wallpaper === "custom" && value.customWallpaperId === entry.id;
                    return (
                      <div key={entry.id} role="listitem" className={`relative overflow-hidden border ${selected ? "border-accent" : "border-line"}`}>
                        {/* eslint-disable-next-line @next/next/no-img-element -- local data-URL thumbnail */}
                        <img src={entry.url} alt={entry.name} className="h-24 w-full object-cover" />
                        <div className="flex items-center gap-1 border-t border-line bg-surface px-2 py-1.5">
                          <button
                            type="button"
                            onClick={() => update({ wallpaper: "custom", customWallpaperId: entry.id })}
                            aria-pressed={selected}
                            className="min-w-0 flex-1 truncate text-left text-[11px] text-ink-2 hover:text-ink"
                          >
                            {entry.name}{selected ? " · active" : ""}
                          </button>
                          <button
                            type="button"
                            aria-label={`Delete wallpaper ${entry.name}`}
                            onClick={() => {
                              const nextLib = library.filter((w) => w.id !== entry.id);
                              setLibrary(nextLib);
                              try { localStorage.setItem(WALLPAPER_LIBRARY_KEY, JSON.stringify(nextLib)); } catch { /* ignore */ }
                              if (selected) update({ wallpaper: "none", customWallpaperId: null });
                            }}
                            className="shrink-0 px-1.5 py-1 font-mono text-[9px] uppercase tracking-[0.12em] text-ink-3 transition-colors hover:text-ink"
                          >
                            Delete
                          </button>
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
            <div className="grid gap-2 sm:grid-cols-2">
              <Field label="Fit">
                <select
                  value={value.wallpaperFit}
                  onChange={(event) => update({ wallpaperFit: event.target.value as Appearance["wallpaperFit"] })}
                  className="h-9 w-full border border-line bg-canvas px-2 text-[12px] text-ink"
                  aria-label="Wallpaper fit"
                >
                  <option value="cover">Cover (fill)</option>
                  <option value="contain">Contain (fit inside)</option>
                  <option value="tile">Tile</option>
                </select>
              </Field>
              <Field label="Position">
                <select
                  value={value.wallpaperPosition}
                  onChange={(event) => update({ wallpaperPosition: event.target.value as Appearance["wallpaperPosition"] })}
                  className="h-9 w-full border border-line bg-canvas px-2 text-[12px] text-ink"
                  aria-label="Wallpaper position"
                >
                  <option value="center">Center</option>
                  <option value="top">Top</option>
                  <option value="bottom">Bottom</option>
                  <option value="left">Left</option>
                  <option value="right">Right</option>
                </select>
              </Field>
            </div>
            {sliderRow("Panel opacity", `${value.glassOpacity}%`, 35, 100, value.glassOpacity, (n) => update({ glassOpacity: n }))}
            {sliderRow("Glass blur", `${value.glassBlur}px`, 0, 32, value.glassBlur, (n) => update({ glassBlur: n }))}
            {sliderRow("Wallpaper dim (readability scrim)", `${value.wallpaperDim}%`, 0, 90, value.wallpaperDim, (n) => update({ wallpaperDim: n }))}
            <div className="flex flex-wrap gap-4">
              <label className="flex items-center gap-2 text-[11.5px] text-ink-2">
                <input type="checkbox" checked={value.glassBorders} onChange={(e) => update({ glassBorders: e.target.checked })} className="h-3.5 w-3.5 accent-[var(--accent)]" />
                Panel borders
              </label>
              <label className="flex items-center gap-2 text-[11.5px] text-ink-2">
                <input type="checkbox" checked={value.glassShadows} onChange={(event) => update({ glassShadows: event.target.checked })} className="h-3.5 w-3.5 accent-[var(--accent)]" />
                Panel shadows
              </label>
            </div>
            <p className="text-[10.5px] leading-relaxed text-ink-3">
              Rounded corners follow the Radius setting below (Soft or Round).
              Blur is disabled automatically on small screens and when the OS asks for reduced transparency.
            </p>
          </div>
        </div>

        <div>
          <p className="gutter">Background</p>
          <div className="mt-2 grid grid-cols-2 gap-1.5 sm:grid-cols-3">
            {BACKGROUNDS.map((background) => (
              <Swatch
                key={background.id}
                active={value.background === background.id}
                swatch={background.swatch}
                label={background.label}
                onClick={() => update({ background: background.id })}
              />
            ))}
          </div>
          <p className="mt-1.5 text-[10px] leading-relaxed text-ink-3">
            Each background has a dark and light palette. The theme toggle still chooses which one is active.
          </p>
        </div>

        <div>
          <p className="gutter">Typeface</p>
          <div className="mt-2 grid grid-cols-2 gap-1.5 sm:grid-cols-3">
            {FONTS.map((font) => (
              <button
                key={font.id}
                type="button"
                onClick={() => update({ font: font.id })}
                aria-pressed={value.font === font.id}
                className={cn(
                  "flex items-center justify-between border px-2.5 py-2 text-left transition-colors",
                  value.font === font.id ? "border-accent bg-raise" : "border-line hover:border-line-strong",
                )}
              >
                <span className="text-[11px] text-ink-2">{font.label}</span>
                <span
                  className="text-[18px] leading-none text-ink"
                  style={{ fontFamily: font.id === "editorial" ? "Georgia, serif" : font.id === "terminal" ? "var(--font-geist-mono)" : font.id === "rounded" ? '"Trebuchet MS", sans-serif' : font.id === "grotesk" ? '"Helvetica Neue", Arial, sans-serif' : "var(--font-geist)" }}
                >
                  {font.sample}
                </span>
              </button>
            ))}
          </div>
        </div>

        <div>
          <p className="gutter">Text size</p>
          <div className="mt-2 grid grid-cols-2 gap-1.5 sm:grid-cols-4">
            {TEXT_SIZES.map((size) => (
              <button
                key={size.id}
                type="button"
                onClick={() => update({ textSize: size.id })}
                aria-pressed={value.textSize === size.id}
                className={cn(
                  "flex items-center justify-between border px-2.5 py-2 text-left transition-colors",
                  value.textSize === size.id ? "border-accent bg-raise" : "border-line hover:border-line-strong",
                )}
              >
                <span className="text-[10.5px] text-ink-2">{size.label}</span>
                <span
                  className="leading-none text-ink"
                  style={{ fontSize: `${11 * size.scale}px` }}
                  aria-hidden
                >
                  {size.sample}
                </span>
              </button>
            ))}
          </div>
          <p className="mt-1.5 text-[10px] leading-relaxed text-ink-3">
            Scales every text size in the app, not the spacing or the layout. Saved with the rest of the appearance.
          </p>
        </div>

        <div className="grid gap-4 sm:grid-cols-2">
          <Field label="Corners" hint="Sharp is the default; soft rounds controls and panels.">
            <div className="flex gap-1.5">
              {(["sharp", "soft", "round"] as const).map((radius) => (
                <button
                  key={radius}
                  type="button"
                  onClick={() => update({ radius })}
                  aria-pressed={value.radius === radius}
                  className={cn(
                    "h-8 flex-1 border font-mono text-[9px] uppercase tracking-[0.1em] transition-colors",
                    value.radius === radius ? "border-accent bg-accent text-accent-ink" : "border-line text-ink-2 hover:border-line-strong",
                  )}
                >
                  {radius}
                </button>
              ))}
            </div>
          </Field>
          <Field label="Texture">
            <div className="flex gap-1.5">
              <button
                type="button"
                onClick={() => update({ grid: !value.grid })}
                aria-pressed={value.grid}
                className={cn("h-8 flex-1 border font-mono text-[9px] uppercase tracking-[0.1em]", value.grid ? "border-accent bg-accent text-accent-ink" : "border-line text-ink-2")}
              >
                grid
              </button>
              <button
                type="button"
                onClick={() => update({ grain: !value.grain })}
                aria-pressed={value.grain}
                className={cn("h-8 flex-1 border font-mono text-[9px] uppercase tracking-[0.1em]", value.grain ? "border-accent bg-accent text-accent-ink" : "border-line text-ink-2")}
              >
                grain
              </button>
            </div>
          </Field>
        </div>

        <Field label="Copilot display" hint="Controls what the Copilot answer shows. All three default on.">
          <div className="flex flex-wrap gap-1.5">
            {([
              ["showAnimations", "animations"],
              ["showDiagrams", "diagrams"],
              ["showSources", "sources"],
            ] as const).map(([key, label]) => (
              <button
                key={key}
                type="button"
                onClick={() => update({ [key]: !value[key] })}
                aria-pressed={value[key]}
                className={cn("h-8 border px-3 font-mono text-[9px] uppercase tracking-[0.1em]", value[key] ? "border-accent bg-accent text-accent-ink" : "border-line text-ink-2")}
              >
                {label} {value[key] ? "on" : "off"}
              </button>
            ))}
          </div>
        </Field>

        <p className="border-t border-line pt-3 text-[10.5px] leading-relaxed text-ink-3">
          Saved in this browser, not the database. It applies across every page and survives a reload.
        </p>
      </div>
    </Panel>
  );
}
