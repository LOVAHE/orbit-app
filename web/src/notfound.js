import "../../design/kit/tokens.css";
import "../../design/kit/components.css";
import "./notfound.css";
import "../../design/kit/accent.js";
import "../../design/shared/i18n.js";

let saved = null;
let theme = null;
try {
  saved = localStorage.getItem("orbit.lang");
  theme = localStorage.getItem("orbit.theme");
} catch (e) {}
if (!theme || theme === "auto") document.documentElement.dataset.theme = matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
const I = window.i18n(saved || (navigator.language || "en").slice(0, 2));
document.documentElement.lang = I.lang;
document.getElementById("nft").textContent = I.t("nf.title");
document.getElementById("nfgo").textContent = I.t("nf.go");
