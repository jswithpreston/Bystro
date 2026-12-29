// Tiny inline formatter for model output. The text is untrusted (it can echo remote file
// names), so it is HTML-escaped FIRST and only then given our own fixed tags.

export const escapeHtml = (t: string): string =>
  t
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");

export function formatInline(line: string): string {
  return escapeHtml(line)
    .replace(/\*\*(.*?)\*\*/g, '<strong class="text-emerald-400 font-semibold">$1</strong>')
    .replace(
      /`(.*?)`/g,
      '<code class="bg-zinc-900 border border-zinc-800 px-1 py-0.5 rounded font-mono text-[11px] text-zinc-300">$1</code>'
    );
}
