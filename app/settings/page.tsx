"use client";

import { useState } from "react";
import { SignOut } from "@phosphor-icons/react";
import { api, describeError } from "@/lib/api";
import { PageHeader } from "@/components/page-header";
import { ProfileSubnav } from "@/components/profile/profile-subnav";
import { SystemSettingsPanel } from "@/components/settings/system-settings-panel";
import { Button } from "@/components/ui/kit";
import { FormError } from "@/components/ui/form";

/**
 * Account Settings: the profile section shell is the permanent top
 * navigation, followed by the imported system/provider/security panels.
 * App-lock enable/disable remains exactly one switch in SecurityPanel.
 */
export default function SettingsPage() {
  const [loggingOut, setLoggingOut] = useState(false);
  const [logoutError, setLogoutError] = useState<string | null>(null);

  async function logout() {
    if (loggingOut || !window.confirm("Lock this browser now? Your data stays and signing back in only needs the app password or PIN.")) return;
    setLoggingOut(true);
    setLogoutError(null);
    try {
      await api.logout();
      window.location.reload();
    } catch (cause) {
      setLogoutError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
      setLoggingOut(false);
    }
  }

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Account · settings"
        title={
          <>
            Your account,
            <br />
            in one place.
          </>
        }
        lede="Profile details sit at the top; providers, security, phone access, runtime and exports follow below. Nothing here needs a phone connection."
        aside={
          <div className="border-l border-line pl-6">
            <Button type="button" variant="quiet" onClick={() => void logout()} disabled={loggingOut}>
              <SignOut size={12} aria-hidden />
              {loggingOut ? "Locking…" : "Lock now / Log out"}
            </Button>
          </div>
        }
      />

      <ProfileSubnav />
      {logoutError ? <FormError>{logoutError}</FormError> : null}
      <SystemSettingsPanel />
    </div>
  );
}
