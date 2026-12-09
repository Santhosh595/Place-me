import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { AskAiAboutThis } from "@/components/trust/ask-ai";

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

function stubFetch(settingsBody: unknown, providersBody: unknown, runBody?: unknown) {
  const fetchMock = vi.fn(async (input: string) => {
    const url = String(input);
    if (url.includes("/agent/settings")) return jsonResponse(200, settingsBody);
    if (url.includes("/agent/providers")) return jsonResponse(200, providersBody);
    if (url.includes("/agent/copilot/run")) return jsonResponse(200, runBody);
    if (url.includes("/agent/runs/")) return jsonResponse(200, runBody);
    return jsonResponse(404, {});
  });
  vi.stubGlobal("fetch", fetchMock);
  return fetchMock;
}

function mockUnconfigured() {
  return stubFetch(
    { activeProviderId: null, externalConsent: false, sharePersonalDetails: false, timeoutSecs: 60 },
    [],
  );
}

function mockConfigured(runBody?: unknown) {
  return stubFetch(
    { activeProviderId: "p1", externalConsent: false, sharePersonalDetails: false, timeoutSecs: 60 },
    [
      {
        id: "p1",
        preset: "custom",
        label: "Stub",
        baseUrl: "https://example.invalid/v1",
        model: "stub-1",
        isLocal: true,
        enabled: true,
        hasKey: false,
        keyHint: null,
        fallbackModels: [],
        createdAt: "2026-01-01T00:00:00Z",
        updatedAt: "2026-01-01T00:00:00Z",
      }    ],
    runBody,
  );
}

describe("AskAiAboutThis (layer 2)", () => {
  it("states plainly that no provider is configured and offers no fake answer", async () => {
    mockUnconfigured();
    render(<AskAiAboutThis message="pay a fee" localVerdict="scam (90/100)" />);
    expect(await screen.findByText(/No AI provider is configured/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Ask AI about this/i })).toBeNull();
  });

  it("runs an investigation and shows the answer with sources", async () => {
    const fetchMock = mockConfigured({
      id: "run-1",
      status: "done",
      output: { content: "SCAM — fee demand, unknown company site.", sources: ["https://example.com/careers"] },
    });
    render(
      <AskAiAboutThis
        message="Dear candidate, pay a registration fee of Rs 999."
        company="Acme"
        localVerdict="scam (85/100)"
      />,
    );
    const button = await screen.findByRole("button", { name: /Ask AI about this/i });
    fireEvent.click(button);
    expect(await screen.findByText(/SCAM — fee demand/)).toBeTruthy();
    expect(screen.getByText(/Sources:/)).toBeTruthy();
    const post = (fetchMock.mock.calls as unknown as [string, RequestInit][])
      .find(([, init]) => init?.method === "POST");
    expect(post).toBeTruthy();
    const sent = JSON.parse(String(post?.[1]?.body ?? "{}")) as { message?: string };
    expect(sent.message).toContain("local checker already returned: scam (85/100)");
  });

  it("polls a running investigation until done", async () => {
    let runPolls = 0;
    const fetchMock = vi.fn(async (input: string) => {
      const url = String(input);
      if (url.includes("/agent/settings"))
        return jsonResponse(200, { activeProviderId: "p1", externalConsent: false, sharePersonalDetails: false, timeoutSecs: 60 });
      if (url.includes("/agent/providers")) return jsonResponse(200, [{ id: "p1" }]);
      if (url.includes("/agent/copilot/run"))
        return jsonResponse(200, { id: "run-2", status: "running", output: null });
      if (url.includes("/agent/runs/")) {
        runPolls += 1;
        return jsonResponse(
          200,
          runPolls === 1
            ? { id: "run-2", status: "running", output: null }
            : { id: "run-2", status: "done", output: { content: "SUSPICIOUS — domain too young.", sources: [] } },
        );
      }
      return jsonResponse(404, {});
    });
    vi.stubGlobal("fetch", fetchMock);
    render(<AskAiAboutThis message="offer text" />);
    const button = await screen.findByRole("button", { name: /Ask AI about this/i });
    fireEvent.click(button);
    await waitFor(() => expect(screen.getByText(/SUSPICIOUS — domain too young/)).toBeTruthy(), { timeout: 15000 });
  }, 20000);

});
