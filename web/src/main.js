import "../../design/kit/tokens.css";
import "../../design/kit/components.css";
import "../../design/kit/motion.css";
import "../../design/screens/server.css";
import "./app.css";
import "../../design/kit/motion.js";
import "../../design/kit/wheel.js";
import "../../design/shared/icons.js";
import "../../design/shared/i18n.js";
import { mount } from "svelte";
import App from "./App.svelte";
import { app, data, keys } from "./lib/store.svelte.js";
import { start, testHooks } from "#mode";
import "./lib/shell.js";
import { idb, seal, store } from "./lib/crypto.js";
import { GM } from "./lib/place.js";
import { loadGeo } from "./lib/geo.svelte.js";
import { views } from "./lib/view.svelte.js";
import { connect, forget } from "./lib/conn.js";

performance.mark("orbit:start");
mount(App, { target: document.getElementById("root") });
performance.mark("orbit:mounted");
start();
loadGeo();

if (window.__orbitE2E === true) window.__orbit = { app, data, keys, GM, seal, idb, store, views, connect, forget, ...testHooks };
