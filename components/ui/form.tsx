import { useState, type ComponentProps, type ReactNode } from "react";
import { Eye, EyeSlash } from "@phosphor-icons/react";
import { cn } from "@/lib/utils";

const control =
  "w-full border border-line bg-canvas px-2.5 text-[16px] sm:text-[12.5px] text-ink placeholder:text-ink-3 transition-colors focus:border-accent focus:outline-none disabled:opacity-50";

export function Field({
  label,
  hint,
  children,
  className,
}: {
  label: string;
  hint?: string;
  children: ReactNode;
  className?: string;
}) {
  return (
    <label className={cn("flex min-w-0 flex-col gap-1.5", className)}>
      <span className="font-mono text-[9.5px] uppercase tracking-[0.14em] text-ink-3">
        {label}
      </span>
      {children}
      {hint ? <span className="text-[10.5px] leading-relaxed text-ink-3">{hint}</span> : null}
    </label>
  );
}

export function Input({ className, ...props }: ComponentProps<"input">) {
  return <input className={cn(control, "h-11 sm:h-9", className)} {...props} />;
}

/**
 * Password/PIN field with an eye toggle. `numeric` hints a touch keypad
 * for 4-6 digit PINs without forcing digits on longer passwords.
 */
export function PasswordInput({
  label,
  numeric = false,
  className,
  ...props
}: ComponentProps<"input"> & { label: string; numeric?: boolean }) {
  const [show, setShow] = useState(false);
  return (
    <label className="flex min-w-0 flex-col gap-1.5">
      <span className="font-mono text-[9.5px] uppercase tracking-[0.14em] text-ink-3">{label}</span>
      <span className="relative block">
        <input
          {...props}
          type={show ? "text" : "password"}
          inputMode={numeric ? "numeric" : props.inputMode}
          autoComplete={props.autoComplete ?? "current-password"}
          className={cn(control, "h-11 sm:h-9 pr-10", className)}
        />
        <button
          type="button"
          aria-label={show ? "Hide password" : "Show password"}
          aria-pressed={show}
          onClick={() => setShow((v) => !v)}
          className="absolute right-1 top-1/2 grid h-8 w-8 -translate-y-1/2 place-items-center text-ink-3 transition-colors hover:text-ink"
        >
          {show ? <EyeSlash size={16} aria-hidden /> : <Eye size={16} aria-hidden />}
        </button>
      </span>
    </label>
  );
}

export function Textarea({ className, ...props }: ComponentProps<"textarea">) {
  return <textarea className={cn(control, "min-h-24 resize-y py-2 leading-relaxed", className)} {...props} />;
}

export function Select({ className, ...props }: ComponentProps<"select">) {
  return <select className={cn(control, "h-11 sm:h-9 pr-7", className)} {...props} />;
}

export function Checkbox({
  label,
  className,
  ...props
}: ComponentProps<"input"> & { label: string }) {
  return (
    <label className={cn("uiverse-check", className)}>
      <input type="checkbox" {...props} />
      <span className="checkmark" aria-hidden />
      <span className="checklist-label">{label}</span>
    </label>
  );
}

export function FormError({ children }: { children: ReactNode }) {
  return (
    <p role="alert" className="border border-line-strong px-3 py-2 text-[11.5px] leading-relaxed text-ink">
      {children}
    </p>
  );
}

export function FormNotice({ children }: { children: ReactNode }) {
  return (
    <p role="status" className="border border-line px-3 py-2 text-[11.5px] leading-relaxed text-ink-2">
      {children}
    </p>
  );
}

export function FormActions({ children }: { children: ReactNode }) {
  return <div className="flex flex-wrap items-center gap-2">{children}</div>;
}
