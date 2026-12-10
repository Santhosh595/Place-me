import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { EligibilityPanel } from "@/components/copilot/eligibility-panel";

function jsonResponse(status: number, body: unknown): Response {
  return {
    ok: status >= 200 && status < 300,
    status,
    statusText: "",
    json: async () => body,
    headers: { get: () => null },
    text: async () => JSON.stringify(body),
  } as unknown as Response;
}

function stubFetch(settingsBody: unknown) {
  const fetchMock = vi.fn(async (input: string, init?: RequestInit) => {
    const url = String(input);
    if (url.includes("/profile") && init?.method !== "POST") {
      return jsonResponse(200, {
        id: "profile-1",
        name: "Test Reader",
        college: "Test College",
        targetRoles: [],
        targetLocations: [],
        remoteOk: true,
        timezone: "Asia/Kolkata",
        graduationYear: 2027,
      });
    }
    if (url.includes("/agent/settings")) return jsonResponse(200, settingsBody);
    if (url.includes("/eligibility/check")) {
      return jsonResponse(200, {
        verdict: "eligible",
        checks: [
          {
            code: "graduation_year",
            status: "eligible",
            requirement: "Graduating in 2027",
            fact: "Graduation year 2027",
            detail: "The posting states 2027 and the supplied fact is 2027.",
          },
        ],
        eligible: 1,
        notEligible: 0,
        unknown: 0,
        notes: 0,
      });
    }
    if (url.includes("/agent/copilot/run")) {
      return jsonResponse(200, { id: "run-eligibility-1", status: "running", output: null });
    }
    return jsonResponse(404, {});
  });
  vi.stubGlobal("fetch", fetchMock);
  return fetchMock;
}

describe("EligibilityPanel inside Copilot", () => {
  beforeEach(() => {
    vi.unstubAllGlobals();
  });

  it("stays on the current page and starts a Copilot eligibility run", async () => {
    const fetchMock = stubFetch({
      activeProviderId: "p1",
      externalConsent: false,
      sharePersonalDetails: false,
      timeoutSecs: 60,
    });

    render(<EligibilityPanel />);
    const textarea = await screen.findByPlaceholderText(/Open to final-year students/i);
    fireEvent.change(textarea, {
      target: {
        value:
          "Open to final-year students graduating in 2027. B.Tech / B.E. in CSE or IT. Sponsorship is not available.",
      },
    });

    fireEvent.click(screen.getByRole("button", { name: /Ask Copilot to check/i }));

    expect(await screen.findByRole("button", { name: /Asking Copilot/i })).toBeTruthy();
    expect(window.location.hash).toBe("");
    expect(window.location.pathname).toBe("/");

    const post = (fetchMock.mock.calls as unknown as [string, RequestInit][]).find(
      ([, init]) => init?.method === "POST" && String(init.body ?? "").includes("check_eligibility"),
    );
    expect(post).toBeTruthy();
    const sent = JSON.parse(String(post?.[1]?.body ?? "{}")) as { message?: string };
    expect(sent.message).toContain("check_eligibility");
    expect(sent.message).toContain("graduation year 2027");
    expect(sent.message).toContain("Open to final-year students graduating in 2027");
  });

  it("keeps the local check available without a provider", async () => {
    stubFetch({
      activeProviderId: null,
      externalConsent: false,
      sharePersonalDetails: false,
      timeoutSecs: 60,
    });

    render(<EligibilityPanel />);
    const textarea = await screen.findByPlaceholderText(/Open to final-year students/i);
    fireEvent.change(textarea, {
      target: { value: "Open to final-year students graduating in 2027." },
    });

    const copilotButton = screen.getByRole("button", { name: /Ask Copilot to check/i });
    expect(copilotButton).toHaveProperty("disabled", true);
    expect(screen.getByText(/No AI provider is selected/i)).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: /Check this posting/i }));
    expect(await screen.findByText(/Graduating in 2027/i)).toBeTruthy();
    expect(screen.getByText(/Looks eligible/i)).toBeTruthy();
  });
});
