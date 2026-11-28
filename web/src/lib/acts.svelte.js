import { api } from "./util.js";
import { installCommand } from "./launch.js";

const table = $state({ steps: null });
let asking = null;

export function loadSteps() {
  if (table.steps || asking) return asking;
  asking = api("/act/steps")
    .then(s => (table.steps = s))
    .catch(() => {})
    .finally(() => (asking = null));
  return asking;
}

export const twoTaps = kind => !table.steps || (table.steps[kind] ?? table.steps[kind.split(":")[0]]) !== 1;

export const interactive = command => command.replace(/\b(sudo|doas) -n /g, "$1 ");

let opener = null;
export const setTermOpener = f => (opener = f);
export const openTerm = (id, command, title) => opener && opener(id, installCommand(interactive(command)), title);
