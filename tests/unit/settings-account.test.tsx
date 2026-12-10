import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import SettingsPage from "@/app/settings/page";

vi.mock("next/navigation", () => ({
  usePathname: () => "/settings",
}));

function jsonResponse(status: number, body: unknown, headers: Record<string, string> = {}): Response {
  return {
    ok: status >= 200 && status < 300,
    status,
    statusText: "",
    json: async () => body,
    headers: { get: (name: string) => headers[name.toLowerCase()] ?? null },
    text: async () => JSON.stringify(body),
  } as unknown as Response;
}

function stubFetch() {
  const calls: Array<{ url: string; init?: RequestInit }> = [];
  const fetchMock = vi.fn(async (input: string, init?: RequestInit) => {
    const url = String(input);
    calls.push({ url, init });
    if (url.includes("/auth/logout")) return jsonResponse(204, {});
    if (url.includes("/auth/status")) return jsonResponse(200, { enabled: false, authenticated: true });
    if (url.includes("/agent/providers/presets")) return jsonResponse(200, []);
    if (url.includes("/agent/providers")) return jsonResponse(200, []);
    if (url.includes("/agent/settings")) {
      return jsonResponse(200, {
        activeProviderId: null,
        externalConsent: false,
        sharePersonalDetails: false,
        timeoutSecs: 60,
      });
    }
    if (url.includes("/agent/usage")) return jsonResponse(200, { callsToday: 0, tokensToday: 0, estimatedCostToday: 0 });
    if (url.includes("/preferences")) {
      return jsonResponse(200, {
        schemaVersion: 1,
        template: "default",
        themeId: "ember",
        motion: "full",
        colorMode: "dark",
        timezone: "Asia/Kolkata",
        today: "2026-12-10",
      });
    }
    if (url.includes("/verify")) return jsonResponse(200, { ok: true, problems: [], counts: {} });
    if (url.includes("/profile")) {
      return jsonResponse(200, {
        id: "profile-1",
        name: "Test Reader",
        college: "Test College",
        targetRoles: ["Backend Intern"],
        targetLocations: ["India"],
        remoteOk: true,
        timezone: "Asia/Kolkata",
        graduationYear: 2027,
      });
    }
    if (url.includes("/resume/profile")) return jsonResponse(200, { profile: { contact: { name: "Test Reader", links: [] }, sections: {} } });
    if (url.includes("/hackathons")) return jsonResponse(200, []);
    if (url.includes("/skills")) return jsonResponse(200, []);
    if (url.includes("/college/records")) return jsonResponse(200, []);
    if (url.includes("/agent/memories")) return jsonResponse(200, []);
    return jsonResponse(404, {});
  });
  vi.stubGlobal("fetch", fetchMock);
  return { calls, fetchMock };
}

describe("Account settings shell", () => {
  beforeEach(() => {
    vi.unstubAllGlobals();
    vi.spyOn(window, "confirm").mockReturnValue(true);
    window.history.replaceState({}, "", "/settings");
  });

  it("shows the profile shell first, imported system settings below, and one obvious lock control", async () => {
    stubFetch();
    const { container } = render(<SettingsPage />);

    expect(await screen.findByRole("heading", { name: /Your account/i })).toBeTruthy();
    expect(screen.getByRole("navigation", { name: /Profile sections/i })).toBeTruthy();
    expect(screen.getByRole("button", { name: /Lock now \/ Log out/i })).toBeTruthy();
    expect(await screen.findByText(/How this install is wired/i)).toBeTruthy();
    expect(container.querySelector("#settings-provider")).toBeTruthy();
    expect(container.querySelector("#settings-security")).toBeTruthy();
    expect(screen.getByRole("switch", { name: /App lock/i })).toBeTruthy();
  });

  it("logs out from the account header without a phone connection", async () => {
    const { calls } = stubFetch();
    render(<SettingsPage />);

    const button = await screen.findByRole("button", { name: /Lock now \/ Log out/i });
    fireEvent.click(button);

    await waitFor(() => {
      expect(calls.some((call) => call.url.includes("/auth/logout") && call.init?.method === "POST")).toBe(true);
    });
  });
});
