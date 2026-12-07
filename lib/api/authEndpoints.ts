/**
 * Endpoint group extracted verbatim from the former single-file client.
 * `lib/api.ts` composes these groups into the public `api` object.
 */

import type { AuthStatus } from "./types";
import { request } from "./transport";

export const authEndpoints = {
  authStatus: () => request<AuthStatus>("/auth/status"),

  login: (password: string) =>
    request<AuthStatus>("/auth/login", {
      method: "POST",
      body: JSON.stringify({ password }),
    }),

  logout: () => request<void>("/auth/logout", { method: "POST" }),

  logoutAll: (password: string) =>
    request<AuthStatus>("/auth/logout-all", {
      method: "POST",
      body: JSON.stringify({ password }),
    }),

  setPassword: (input: { currentPassword?: string; newPassword: string }) =>
    request<AuthStatus>("/auth/password", {
      method: "PUT",
      body: JSON.stringify(input),
    }),

  disableLock: (password: string) =>
    request<AuthStatus>("/auth/disable", {
      method: "POST",
      body: JSON.stringify({ password }),
    }),
};
