"use client";

import { useRef, useState } from "react";
import { FileArrowUp, ShieldCheck } from "@phosphor-icons/react";
import { api, describeError, type OfferAnalysis } from "@/lib/api";
import { PageHeader } from "@/components/page-header";
import { Reveal } from "@/components/motion/primitives";
import { Badge, Button, Gutter, Panel, PanelHead, Stat } from "@/components/ui/kit";
import { Field, FormError, Input } from "@/components/ui/form";
import { AskAiAboutThis } from "@/components/trust/ask-ai";

const TONE: Record<string, string> = {
  safe: "border-line-strong text-ink",
  cautious: "border-line-strong text-ink",
  suspicious: "border-accent text-ink",
  scam: "border-accent bg-accent text-accent-ink",
};

export default function OfferPage() {
  const fileRef = useRef<HTMLInputElement>(null);
  const [file, setFile] = useState<File | null>(null);
  const [url, setUrl] = useState("");
  const [company, setCompany] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<OfferAnalysis | null>(null);

  async function analyze(event: React.FormEvent) {
    event.preventDefault();
    if (!file) {
      setError("Choose a PDF or image of the offer letter.");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      setResult(
        await api.offerAnalyze({
          file,
          url: url.trim() || undefined,
          company: company.trim() || undefined,
        }),
      );
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Find · offer check"
        title={
          <>
            Read the offer
            <br />
            before signing it.
          </>
        }
        lede="Upload an offer letter for a trust read. The bytes are analysed in memory and dropped; nothing is written to the database, the filesystem or a backup."
        aside={<Stat value={result ? String(result.score) : "—"} label="risk score" hint="higher is worse" />}
      />

      <div className="grid gap-4 lg:grid-cols-12">
        <div className="min-w-0 lg:col-span-5">
          <Reveal>
            <Panel>
              <PanelHead label="Upload an offer" />
              <form onSubmit={analyze} className="flex flex-col gap-3 p-4">
                <Field label="File" hint="PDF, PNG or JPEG, up to 10 MB. A scanned image with no readable text is reported as low confidence, not as safe.">
                  <input
                    ref={fileRef}
                    type="file"
                    accept=".pdf,.png,.jpg,.jpeg,application/pdf,image/png,image/jpeg"
                    onChange={(event) => setFile(event.target.files?.[0] ?? null)}
                    className="block w-full border border-line bg-canvas px-2.5 py-2 text-[11.5px] text-ink-2 file:mr-3 file:border-0 file:bg-raise file:px-2 file:py-1 file:font-mono file:text-[10px] file:uppercase file:tracking-[0.1em] file:text-ink"
                  />
                </Field>
                <Field label="Company website" hint="Optional. Enables the domain checks.">
                  <Input value={url} onChange={(event) => setUrl(event.target.value)} placeholder="https://company.example" />
                </Field>
                <Field label="Company name" hint="Optional context for the text read.">
                  <Input value={company} onChange={(event) => setCompany(event.target.value)} />
                </Field>
                {error ? <FormError>{error}</FormError> : null}
                <Button type="submit" variant="primary" disabled={busy}>
                  <ShieldCheck size={12} weight="bold" aria-hidden />
                  {busy ? "Reading…" : "Analyse offer"}
                </Button>
                <p className="text-[10.5px] leading-relaxed text-ink-3">
                  The route writes nothing. No upload row, no extracted text, no temp file survives the response.
                </p>
              </form>
            </Panel>
          </Reveal>
        </div>

        <div className="min-w-0 lg:col-span-7">
          {!result ? (
            <Panel>
              <div className="flex flex-col items-start gap-3 px-4 py-10">
                <FileArrowUp size={20} className="text-ink-3" aria-hidden />
                <p className="text-[15px] text-ink">No offer analysed yet.</p>
                <p className="max-w-[52ch] text-[13px] leading-relaxed text-ink-2">
                  The result reports the verdict, the score, every weighted reason, what format was detected, whether the text was readable, and exactly how many characters were read.
                </p>
              </div>
            </Panel>
          ) : (
            <div className="flex flex-col gap-4">
              <Panel>
                <PanelHead
                  label="Verdict"
                  action={<span className={`border px-2 py-1 font-mono text-[10px] uppercase tracking-[0.14em] ${TONE[result.verdict] ?? TONE.cautious}`}>{result.verdict}</span>}
                />
                <div className="grid gap-4 p-4 sm:grid-cols-3">
                  <Stat value={result.score} label="score" />
                  <Stat value={result.charactersRead} label="characters read" />
                  <Stat value={result.detectedType || "unknown"} label="detected type" />
                </div>
                <div className="border-t border-line px-4 py-3">
                  <p className="text-[12.5px] leading-relaxed text-ink-2">{result.explanation}</p>
                  <div className="mt-2 flex flex-wrap gap-2">
                    <Badge tone="quiet">{result.extraction || "no extraction"}</Badge>
                    {result.lowConfidence ? <Badge>low confidence</Badge> : null}
                    {result.domainIncomplete ? <Badge>website not checked</Badge> : null}
                    <Badge tone="quiet">{result.stored ? "stored" : "not stored"}</Badge>
                  </div>
                </div>
                {result.reasons.length > 0 ? (
                  <ul className="divide-y divide-line border-t border-line">
                    {result.reasons.map((reason) => (
                      <li key={`${reason.code}-${reason.detail}`} className="flex items-start gap-3 px-4 py-2.5">
                        <span className="mono-num w-8 shrink-0 text-[11px] text-ink-3">+{reason.weight}</span>
                        <div className="min-w-0">
                          <p className="font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">{reason.code}</p>
                          <p className="mt-0.5 text-[11.5px] leading-relaxed text-ink-2">{reason.detail}</p>
                        </div>
                      </li>
                    ))}
                  </ul>
                ) : (
                  <p className="border-t border-line px-4 py-3 text-[11.5px] text-ink-2">No weighted reasons were returned.</p>
                )}
              </Panel>

              <Panel>
                <PanelHead label="Ask AI about this offer" action={<Badge tone="quiet">layer 2 · optional</Badge>} />
                <AskAiAboutThis
                  message={result.text}
                  url={url.trim() || undefined}
                  company={company.trim() || undefined}
                  localVerdict={`${result.verdict} (${result.score}/100)`}
                />
              </Panel>

              <Panel>
                <PanelHead label="Extracted text" action={<span className="mono-num text-[10px] text-ink-3">{result.charactersRead} chars</span>} />
                <div className="max-h-72 overflow-y-auto p-4">
                  <pre className="whitespace-pre-wrap break-words font-mono text-[10.5px] leading-relaxed text-ink-2">{result.text || "Nothing was read. The file may be an image with no text layer."}</pre>
                </div>
              </Panel>

              {!result.stored ? (
                <Gutter>This analysis was not stored. Reopening this page cannot retrieve it; upload the file again to re-check.</Gutter>
              ) : null}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
