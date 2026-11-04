import type { Metadata } from "next";
import { Geist, Geist_Mono } from "next/font/google";
import "./globals.css";
import { AppShell } from "@/components/shell/app-shell";
import { ThemeScript } from "@/components/shell/theme-script";
import { AppearanceScript } from "@/components/shell/appearance-script";
import { AppearanceRuntime } from "@/components/shell/appearance-runtime";

const geist = Geist({
  subsets: ["latin"],
  variable: "--font-geist",
  display: "swap",
});

const geistMono = Geist_Mono({
  subsets: ["latin"],
  variable: "--font-geist-mono",
  display: "swap",
});

export const metadata: Metadata = {
  title: "Career OS",
  description: "Monochrome workspace for finding roles, growing skills, and shipping applications.",
};

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en" data-theme="dark" suppressHydrationWarning>
      <head>
        <ThemeScript />
        <AppearanceScript />
      </head>
      <body className={`${geist.variable} ${geistMono.variable} grain min-h-[100dvh] antialiased`}>
        <AppearanceRuntime />
        <AppShell>{children}</AppShell>
      </body>
    </html>
  );
}
