/**
 * Applies the stored theme before first paint.
 *
 * Without this the page renders dark, then flips to light after hydration — a
 * white flash on every reload for anyone who chose light. The script is tiny
 * and inline on purpose; nothing else can run early enough.
 */
export function ThemeScript() {
  const source = `(function(){try{var t=localStorage.getItem("career-theme");if(t==="light"||t==="dark"){document.documentElement.dataset.theme=t;}}catch(e){}})();`;
  return <script dangerouslySetInnerHTML={{ __html: source }} />;
}
