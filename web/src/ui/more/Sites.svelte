<script>
  import Grid from "../Grid.svelte";
  import Facts from "../Facts.svelte";
  import { errText, fmt, t } from "../../lib/i18n.svelte.js";
  import { loadView, viewOf, watchView } from "../../lib/view.svelte.js";
  import Act from "../Act.svelte";

  let { server, query } = $props();
  const I = $derived(fmt());
  const v = $derived(viewOf(server.id, "sites"));
  const d = $derived(v && v.data);
  const rows = $derived(d ? d.sites : []);
  let sort = $state(null);
  const phone = matchMedia("(max-width: 700px)").matches;
  const NAMES = { nginx: "nginx", caddy: "Caddy", apache: "Apache" };
  const days = $derived(new Intl.NumberFormat(I.lang, { style: "unit", unit: "day", unitDisplay: "long" }));
  const left = c => (c.days < 0 ? t("st.expired") : days.format(c.days));
  const name = s => s.names[0] || t("st.any");
  const target = s => (s.upstreams.length ? s.upstreams[0] + (s.upstreams.length > 1 ? ` +${s.upstreams.length - 1}` : "") : s.redirect ? `→ ${s.redirect}` : s.root);
  const dot = s => (s.cert ? s.level : "idle");
  const tag = s => ({ k: s.server, label: NAMES[s.server] || s.server });
  const cols = $derived([
    { k: "name", label: t("st.site"), m: 1, dot, text: name, sub: s => (s.names.length > 1 ? `+${s.names.length - 1}` : "") },
    { k: "listen", label: t("st.listen"), w: 230, mw: 76, m: 2, dim: true, val: s => s.ports[0] || 0, text: s => (phone ? s.ports.join(", ") : s.listen.join(", ") + (s.tls ? ` · ${t("st.tls")}` : "")) },
    { k: "target", label: t("st.target"), w: 300, dim: true, text: target },
    { k: "left", label: t("st.left"), w: 130, mw: 96, m: 3, r: true, val: s => (s.cert && s.cert.days != null ? s.cert.days : 1e9), text: s => (s.cert && s.cert.days != null ? left(s.cert) : s.tls ? "—" : ""), warn: s => s.level === "warn" || s.level === "down" },
  ]);
  const partial = $derived(d ? Object.entries(d.errors || {}).filter(([, e]) => e === "needs_root").map(([k]) => `${NAMES[k] || k} · ${t("st.needroot")}`).join("  ") : "");

  const host = $derived((viewOf(server.id, "acthost") || {}).data);
  const has = b => !!host && host.bins.includes(b);
  const reloadable = k => (k === "nginx" ? has("nginx") : k === "apache" ? has("apachectl") || has("apache2ctl") : k === "caddy" ? has("caddy") && host.files.includes("/etc/caddy/Caddyfile") : false);
  const reload = () => loadView(server.id, "sites", true);
  const barActs = $derived(
    !d || !host
      ? []
      : [
          ...(d.servers || []).filter(reloadable).map(k => ({ kind: "site.reload", key: k, label: t("st.reload", { s: NAMES[k] || k }), a: k })),
          ...(has("certbot") && host.certbot.length ? [{ kind: "site.renew", key: "certbot", label: t("st.renewall"), c: "certbot" }] : host.acme_sh && host.acme.length ? [{ kind: "site.renew", key: "acme", label: t("st.renewall"), c: "acme.sh" }] : []),
        ].map(x => ({ ...x, id: x.key })),
  );
  const certOf = s => {
    if (!host) return null;
    for (const n of s.names) {
      const lineage = host.certbot.find(c => c === n || c.replace(/-\d{4}$/, "") === n);
      if (lineage && has("certbot")) return { a: lineage, c: "certbot" };
      if (host.acme_sh && host.acme.some(c => c.name === n)) return { a: n, c: "acme.sh" };
    }
    return null;
  };

  $effect(() => watchView(server.id, "sites"));
  $effect(() => {
    loadView(server.id, "acthost");
  });
</script>

<div class="mhead"><span id="stcount">{rows.length ? I.num(rows.length) : ""}</span><span class="err">{v && v.error && !d ? errText(v.error, server) : partial}</span></div>
{#if d && d.error && !rows.length}
  <p class="none" id="stnone">{d.error === "absent" ? t("st.absent") : d.error === "needs_root" ? t("st.needroot") : errText(d.error, server)}</p>
{:else}
  {#if barActs.length}<div class="stbar" id="stbar"><Act {server} actions={barActs} ondone={reload} /></div>{/if}
  <Grid id="stgrid" {cols} {rows} loading={!d && !(v && v.error)} rowKey={s => `${s.server}:${s.file}:${s.names.join(",")}:${s.listen.join(",")}`} bind:sort {query} text={s => `${s.names.join(" ")} ${s.listen.join(" ")} ${s.upstreams.join(" ")} ${s.root} ${s.file} ${s.server}`} {tag}>
    {#snippet detail(s)}
      <Facts pairs={[
        [t("st.names"), s.names.join(", ") || t("st.any")],
        [t("st.server"), NAMES[s.server] || s.server],
        [t("st.config"), s.file],
        [t("st.listen"), s.listen.join(", ")],
        [t("st.upstream"), s.upstreams.join(", ")],
        [t("st.docroot"), s.root],
        [t("st.redirect"), s.redirect],
        s.cert && [t("st.until"), s.cert.not_after],
        s.cert && s.cert.days != null && [t("st.left"), left(s.cert)],
        s.cert && [t("st.subject"), s.cert.subject],
        s.cert && [t("st.issuer"), s.cert.issuer],
      ]} />
      {@const own = certOf(s)}
      {#if own}<Act {server} actions={[{ kind: "site.renew", label: t("st.renew"), a: own.a, c: own.c }]} ondone={reload} />{/if}
    {/snippet}
  </Grid>
{/if}

<style>
  .stbar { margin: 0 8px 14px; max-width: 720px; }
  .stbar :global(.acts) { margin-top: 0; }
</style>
