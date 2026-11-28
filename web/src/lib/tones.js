const TOKEN = { ok: "--ok", warn: "--warn", down: "--down", accent: "--accent", neutral: "--ink-3" };

const MEANING = {
  allow: "ok",
  running: "ok",
  healthy: "ok",
  deny: "down",
  failed: "down",
  error: "down",
  dead: "down",
  warning: "warn",
  reject: "warn",
  limit: "warn",
  limited: "warn",
  exposed: "warn",
  restarting: "warn",
  paused: "warn",
  gone: "warn",
  info: "neutral",
  local: "neutral",
  bound: "neutral",
  stopped: "neutral",
};

export const toneOf = m => (m && MEANING[m] ? `var(${TOKEN[MEANING[m]]})` : null);
export const MANY = 5;
