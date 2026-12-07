"use client";

import { useEffect, useState } from "react";
import Link from "next/link";
import { api, describeError, type ResumeProfileDoc } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { Badge, Button, ErrorNote, Gutter, Panel, PanelHead, Skeleton } from "@/components/ui/kit";
import { Checkbox, Field, FormError, FormNotice, Input, Textarea } from "@/components/ui/form";

/**
 * Profile → Contact & links: the resume contact block and public URLs.
 *
 * Writes the same `ResumeProfileDoc` the Resume editor edits
 * (`PUT /resume/profile`) — there is no second copy of your email/links.
 * Phone stays out of exports unless the include toggle is on.
 */
export default function ProfileContactPage() {
  const resource = useResource(() => api.resumeProfile());
  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  const [phone, setPhone] = useState("");
  const [phoneInclude, setPhoneInclude] = useState(false);
  const [links, setLinks] = useState("");
  const [about, setAbout] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);

  useEffect(() => {
    const doc: ResumeProfileDoc | null | undefined = resource.data;
    if (!doc) return;
    setName(doc.contact.name ?? "");
    setEmail(doc.contact.email ?? "");
    setPhone(doc.contact.phone ?? "");
    setPhoneInclude(doc.contact.phoneInclude ?? false);
    setLinks((doc.contact.links ?? []).join("\n"));
    setAbout(doc.about ?? "");
  }, [resource.data]);

  async function submit(event: React.FormEvent) {
    event.preventDefault();
    const doc = resource.data;
    if (!doc || busy) return;
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      await api.saveResumeProfile({
        ...doc,
        about,
        contact: {
          ...doc.contact,
          name: name.trim(),
          email: email.trim(),
          phone: phone.trim(),
          phoneInclude,
          links: links.split("\n").map((l) => l.trim()).filter(Boolean),
        },
      });
      setNote("Saved. Resume exports read exactly this contact block.");
      resource.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  const hasContact = Boolean(resource.data?.contact.email?.trim() || (resource.data?.contact.links?.length ?? 0) > 0);

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Profile · contact & links"
        title={
          <>
            How people
            <br />
            reach you.
          </>
        }
        lede="Email, phone, and the links recruiters actually open — GitHub, LinkedIn, portfolio, anything with a URL. One per line. This is the contact block every resume export carries."
      />

      {resource.loading ? (
        <Skeleton className="h-64 w-full" />
      ) : resource.error ? (
        <ErrorNote
          title="Contact did not load"
          detail={describeError(resource.error)}
          action={<Button onClick={resource.reload}>Try again</Button>}
        />
      ) : (
        <Panel>
          <PanelHead
            label="Contact"
            action={<Badge tone={hasContact ? "solid" : "quiet"}>{hasContact ? "on file" : "empty"}</Badge>}
          />
          <form onSubmit={submit} className="flex flex-col gap-4 p-4 md:p-5">
            <div className="grid gap-3 sm:grid-cols-2">
              <Field label="Full name">
                <Input value={name} onChange={(event) => setName(event.target.value)} placeholder="Your name as on the resume" />
              </Field>
              <Field label="Email">
                <Input type="email" value={email} onChange={(event) => setEmail(event.target.value)} placeholder="you@example.com" />
              </Field>
            </div>
            <Field label="Phone" hint="Excluded from exports unless the checkbox below is on.">
              <Input value={phone} onChange={(event) => setPhone(event.target.value)} placeholder="+91 …" />
            </Field>
            <Checkbox
              checked={phoneInclude}
              onChange={(event) => setPhoneInclude(event.target.checked)}
              label="Include my phone number in resume exports."
            />
            <Field label="Links" hint="One URL per line — GitHub, LinkedIn, portfolio, LeetCode, anything real. Dead links are worse than none.">
              <Textarea
                value={links}
                onChange={(event) => setLinks(event.target.value)}
                placeholder={"https://github.com/you\nhttps://linkedin.com/in/you"}
                className="min-h-28 font-mono text-[12px]"
              />
            </Field>
            <Field label="About" hint="Two or three sentences. Shown on the resume; keep claims provable in Achievements.">
              <Textarea value={about} onChange={(event) => setAbout(event.target.value)} className="min-h-24" />
            </Field>
            {error ? <FormError>{error}</FormError> : null}
            {note ? <FormNotice>{note}</FormNotice> : null}
            <div className="flex flex-wrap items-center gap-2">
              <Button type="submit" variant="primary" disabled={busy}>
                {busy ? "Saving…" : "Save contact"}
              </Button>
              <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
                same document as Resume → Edit
              </span>
            </div>
          </form>
        </Panel>
      )}

      <Gutter>
        Next: <Link href="/profile/education" className="text-accent hover:underline">Education</Link> — upload a
        transcript or add your degree by hand. Attachments and section entries live in{" "}
        <Link href="/resume/edit" className="text-accent hover:underline">Resume → Edit</Link>.
      </Gutter>
    </div>
  );
}
