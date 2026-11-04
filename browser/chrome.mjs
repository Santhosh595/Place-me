import fs from "node:fs";

export function chromePath() {
  const configured = process.env.CAREER_OS_CHROME;
  if (configured) return configured;

  const candidates = [];
  if (process.platform === "win32") {
    const programFiles = process.env.ProgramFiles;
    const programFilesX86 = process.env["ProgramFiles(x86)"];
    const localAppData = process.env.LOCALAPPDATA;
    for (const base of [programFiles, programFilesX86, localAppData]) {
      if (!base) continue;
      candidates.push(`${base}\\Google\\Chrome\\Application\\chrome.exe`);
      candidates.push(`${base}\\Microsoft\\Edge\\Application\\msedge.exe`);
    }
  } else if (process.platform === "darwin") {
    candidates.push(
      "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
      "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
    );
  } else {
    candidates.push(
      "/usr/bin/google-chrome",
      "/usr/bin/google-chrome-stable",
      "/usr/bin/chromium",
      "/usr/bin/chromium-browser",
    );
  }

  for (const candidate of candidates) {
    if (fs.existsSync(candidate)) return candidate;
  }
  return undefined;
}
