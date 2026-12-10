import { redirect } from "next/navigation";

/**
 * Merged into the Resume editor: the curated/download landing duplicated
 * the editor's confirm-before-save flow. Kept as a redirect so existing
 * links/bookmarks land in the editor, where downloads live.
 */
export default function ResumePage() {
  redirect("/resume/edit");
}
