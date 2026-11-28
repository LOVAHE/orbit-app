export const FLAG_FONT = "Twemoji Country Flags";

export const flagFont = () => (document.documentElement.dataset.flags === "font" ? `"${FLAG_FONT}", ` : "");

export function loadFlags(then) {
  if (!flagFont() || !document.fonts) return;
  document.fonts.load(`11px "${FLAG_FONT}"`, "\u{1F1FA}\u{1F1F8}").then(then, () => {});
}
