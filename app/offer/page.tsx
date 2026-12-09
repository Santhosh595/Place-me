import { redirect } from "next/navigation";

/**
 * Merged into Scam Shield (see app/trust/page.tsx): Offer check was the
 * same engine with a file front door. Kept as a redirect so existing
 * links/bookmarks land on the upload tab instead of a 404.
 */
export default function OfferPage() {
  redirect("/trust?tab=upload");
}
