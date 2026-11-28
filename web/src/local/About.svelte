<script>
  import { app } from "../lib/store.svelte.js";
  import { t } from "../lib/i18n.svelte.js";

  let { head } = $props();
  const NAMES = { ios: "iOS", android: "Android", macos: "macOS", windows: "Windows", linux: "Linux" };
  const shown = $derived([app.me.version, NAMES[app.me.platform] || app.me.platform].filter(Boolean).join(" · "));
</script>

{@render head("04", t("app.about"), "")}
<div class="prow" id="p-about"><span>{t("app.version")}</span><span class="m">{shown}</span></div>
