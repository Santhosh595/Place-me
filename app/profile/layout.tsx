import type { ReactNode } from "react";
import { ProfileSubnav } from "@/components/profile/profile-subnav";

/**
 * Profile section shell: one front door for "add everything about you".
 *
 * Sub-pages reuse the existing APIs/forms from Targets, Resume Edit,
 * College, Hackathons, Growth, and Learning/Evidence — this layout only
 * adds the section navigation and the completion checklist header. The
 * original pages remain reachable from the main nav; nothing is migrated
 * or duplicated.
 */
export default function ProfileLayout({ children }: { children: ReactNode }) {
  return (
    <div className="flex flex-col gap-8">
      <ProfileSubnav />
      {children}
    </div>
  );
}
