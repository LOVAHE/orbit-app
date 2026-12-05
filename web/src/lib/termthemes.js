export const ANSI = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white", "brightBlack", "brightRed", "brightGreen", "brightYellow", "brightBlue", "brightMagenta", "brightCyan", "brightWhite"];

const scheme = (id, name, background, foreground, cursor, colors) => ({ id, name, theme: { background, foreground, cursor, cursorAccent: background, ...Object.fromEntries(ANSI.map((k, i) => [k, colors[i]])) } });

export const XTERM = Object.fromEntries(ANSI.map((k, i) => [k, ["#2e3436", "#cc0000", "#4e9a06", "#c4a000", "#3465a4", "#75507b", "#06989a", "#d3d7cf", "#555753", "#ef2929", "#8ae234", "#fce94f", "#729fcf", "#ad7fa8", "#34e2e2", "#eeeeec"][i]]));

const SOL = ["#073642", "#dc322f", "#859900", "#b58900", "#268bd2", "#d33682", "#2aa198", "#eee8d5", "#002b36", "#cb4b16", "#586e75", "#657b83", "#839496", "#6c71c4", "#93a1a1", "#fdf6e3"];

export const SCHEMES = [
  scheme("solarized-dark", "Solarized Dark", "#002b36", "#839496", "#93a1a1", SOL),
  scheme("solarized-light", "Solarized Light", "#fdf6e3", "#657b83", "#586e75", SOL),
  scheme("dracula", "Dracula", "#282a36", "#f8f8f2", "#f8f8f2", ["#21222c", "#ff5555", "#50fa7b", "#f1fa8c", "#bd93f9", "#ff79c6", "#8be9fd", "#f8f8f2", "#6272a4", "#ff6e6e", "#69ff94", "#ffffa5", "#d6acff", "#ff92df", "#a4ffff", "#ffffff"]),
  scheme("nord", "Nord", "#2e3440", "#d8dee9", "#d8dee9", ["#3b4252", "#bf616a", "#a3be8c", "#ebcb8b", "#81a1c1", "#b48ead", "#88c0d0", "#e5e9f0", "#4c566a", "#bf616a", "#a3be8c", "#ebcb8b", "#81a1c1", "#b48ead", "#8fbcbb", "#eceff4"]),
  scheme("one-dark", "One Dark", "#282c34", "#abb2bf", "#abb2bf", ["#282c34", "#e06c75", "#98c379", "#e5c07b", "#61afef", "#c678dd", "#56b6c2", "#abb2bf", "#3e4452", "#be5046", "#98c379", "#d19a66", "#61afef", "#c678dd", "#56b6c2", "#5c6370"]),
  scheme("tokyo-night", "Tokyo Night", "#1a1b26", "#c0caf5", "#c0caf5", ["#15161e", "#f7768e", "#9ece6a", "#e0af68", "#7aa2f7", "#bb9af7", "#7dcfff", "#a9b1d6", "#414868", "#ff899d", "#9fe044", "#faba4a", "#8db0ff", "#c7a9ff", "#a4daff", "#c0caf5"]),
  scheme("gruvbox-dark", "Gruvbox Dark", "#282828", "#ebdbb2", "#ebdbb2", ["#282828", "#cc241d", "#98971a", "#d79921", "#458588", "#b16286", "#689d6a", "#a89984", "#928374", "#fb4934", "#b8bb26", "#fabd2f", "#83a598", "#d3869b", "#8ec07c", "#ebdbb2"]),
  scheme("catppuccin-mocha", "Catppuccin Mocha", "#1e1e2e", "#cdd6f4", "#f5e0dc", ["#45475a", "#f38ba8", "#a6e3a1", "#f9e2af", "#89b4fa", "#f5c2e7", "#94e2d5", "#a6adc8", "#585b70", "#f37799", "#89d88b", "#ebd391", "#74a8fc", "#f2aede", "#6bd7ca", "#bac2de"]),
];

export const schemeOf = id => SCHEMES.find(s => s.id === id) || null;

export const TERM_DEFAULTS = { theme: "orbit", size: 0, spacing: 0, height: 1, cursor: "block", blink: true, suggest: true, wide: true };
export const SIZES = [10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20];
export const SPACINGS = [0, 0.5, 1, 1.5, 2, 2.5, 3];
export const HEIGHTS = [1, 1.05, 1.1, 1.15, 1.2, 1.25, 1.3, 1.35, 1.4];
export const CURSORS = ["block", "bar", "underline"];

export function termSettings(p) {
  const s = Object.assign({}, TERM_DEFAULTS, p && typeof p === "object" ? p : {});
  if (!SIZES.includes(s.size)) s.size = 0;
  if (!SPACINGS.includes(s.spacing)) s.spacing = 0;
  if (!HEIGHTS.includes(s.height)) s.height = 1;
  if (!CURSORS.includes(s.cursor)) s.cursor = "block";
  if (s.theme !== "orbit" && !schemeOf(s.theme)) s.theme = "orbit";
  s.blink = s.blink !== false;
  s.suggest = s.suggest !== false;
  s.wide = s.wide !== false;
  return s;
}
