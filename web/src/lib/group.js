import { installCommand } from "./launch.js";

export const groupOf = limited => (/^needs_group:[a-z_][a-z0-9_-]*$/.test(limited || "") ? limited.slice(12) : "");

export const joinGroupCommand = g => installCommand(`sudo usermod -aG ${g} "$(id -un)"`);
