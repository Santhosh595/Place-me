import type { Metadata } from "next";
import { Caveat } from "next/font/google";

const hand = Caveat({ subsets: ["latin"], weight: ["500", "600", "700"], variable: "--font-hand", display: "swap" });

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
  return <div className={hand.variable}>{children}</div>;
}
