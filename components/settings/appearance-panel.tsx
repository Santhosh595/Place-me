"use client";

import { useEffect, useState } from "react";
import { ArrowCounterClockwise, Check } from "@phosphor-icons/react";
import {
  ACCENTS,
  BACKGROUNDS,
  DEFAULT_APPEARANCE,
  FONTS,
  TEXT_SIZES,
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

  useEffect(() => {
    setValue(loadAppearance());
    setReady(true);
  }, []);

  function update(next: Partial<Appearance>) {
    const merged = { ...value, ...next };
    setValue(merged);
    applyAppearance(merged);
    saveAppearance(merged);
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
