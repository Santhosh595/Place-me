import Link from "next/link";
import { ArrowLeft } from "@phosphor-icons/react/dist/ssr";

export default function NotFound() {
  return (
    <div className="flex min-h-[60dvh] flex-col justify-center">
      <p className="gutter">Error · 404</p>
      <h1 className="mt-4 text-[clamp(2.4rem,7vw,5rem)] font-semibold leading-[0.95] tracking-[-0.05em] text-ink">
        No such
        <br />
        surface.
      </h1>
      <p className="mt-6 max-w-[46ch] text-[14px] leading-relaxed text-ink-2">
        This address is not one of the documented routes. Nothing was guessed or
        rendered in its place.
      </p>
      <Link
        href="/"
        className="mt-8 inline-flex h-9 w-fit items-center gap-2 border border-accent bg-accent px-3.5 font-mono text-[10px] uppercase tracking-[0.14em] text-accent-ink"
      >
        <ArrowLeft size={12} weight="bold" aria-hidden />
        Back to overview
      </Link>
    </div>
  );
}
