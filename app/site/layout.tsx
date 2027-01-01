import type { Metadata } from "next";

export const metadata: Metadata = {
  title: "Place Me — Your job search. One private workspace.",
  description:
    "A local-first workspace for your job search: real opportunities from public feeds, deterministic scam checks, applications, deadlines, documents, a resume builder and a learning plan. No telemetry. No mock data.",
  openGraph: {
    title: "Place Me — Your job search. One private workspace.",
    description:
      "Real opportunities, explainable scam checks, applications, deadlines, documents, resume and learning plan — on your machine, in one SQLite database.",
    type: "website",
  },
};

export default function SiteLayout({ children }: { children: React.ReactNode }) {
  return <>{children}</>;
}
