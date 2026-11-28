import { shq } from "./util.js";
import { installCommand } from "./launch.js";

const SIGNIN = {
  claude: { test: /authentication_failed|please run \/login|invalid api key|not logged in|oauth token (?:has )?expired|claude auth login/i, args: "auth login" },
  codex: { test: /not logged in|please log ?in|codex login|\b401\b|unauthori[sz]ed|refresh token (?:was|has been|is) (?:revoked|expired|invalid)/i, args: "login --device-auth" },
  agy: { test: /authentication required|run '?agy'? to log in|authentication failed|not signed in|unauthenticated/i, args: "" },
};

export const needsSignIn = (agentId, lines) => !!SIGNIN[agentId] && lines.some(l => SIGNIN[agentId].test.test(l || ""));

export function signInCommand(agent) {
  const s = SIGNIN[agent.id];
  if (!s || !agent.path) return "";
  return installCommand(s.args ? `${shq(agent.path)} ${s.args}` : shq(agent.path));
}
