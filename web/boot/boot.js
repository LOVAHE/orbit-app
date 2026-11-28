(function () {
  var root = document.documentElement;
  var hook = function (k) { try { return window.__orbitE2E === true ? sessionStorage.getItem("orbit.e2e." + k) : null; } catch (e) { return null; } };
  var nav = navigator;
  var plat = (nav.userAgentData && nav.userAgentData.platform) || nav.platform || "";
  root.setAttribute("data-pick", hook("pick") || (/^(mac|iphone|ipad|ipod)/i.test(plat) ? "native" : "drawn"));
  var flags = hook("flags");
  if (!flags) {
    var seen = null;
    try { seen = JSON.parse(localStorage.getItem("orbit.flags") || "null"); } catch (e) {}
    if (seen && seen.ua === nav.userAgent) flags = seen.f;
    else {
      try {
        var cv = document.createElement("canvas");
        cv.width = cv.height = 1;
        var cx = cv.getContext("2d", { willReadFrequently: true });
        cx.textBaseline = "top";
        cx.font = '100px "Apple Color Emoji","Segoe UI Emoji","Noto Color Emoji","Twemoji Mozilla","EmojiOne Color","Android Emoji",sans-serif';
        cx.scale(0.01, 0.01);
        var ink = function (c) { cx.clearRect(0, 0, 100, 100); cx.fillStyle = c; cx.fillText("\ud83c\udde8\ud83c\udded", 0, 0); return cx.getImageData(0, 0, 1, 1).data.join(","); };
        var w = ink("#fff");
        flags = w === ink("#000") && w.indexOf("0,0,0,") !== 0 ? "system" : "font";
        localStorage.setItem("orbit.flags", JSON.stringify({ ua: nav.userAgent, f: flags }));
      } catch (e) { flags = "system"; }
    }
  }
  if (flags === "font") root.setAttribute("data-flags", "font");

  var me = null;
  try {
    me = fetch("/api/me", { credentials: "same-origin" })
      .then(function (r) { return r.ok ? r.json() : null; })
      .catch(function () { return null; });
  } catch (e) {}
  window.__boot = { me: me };

  var told = false;
  var fault = function (name, message) {
    if (/fetch|load failed|networkerror|abort/i.test(name + " " + message)) return;
    if (!/^(TypeError|ReferenceError|RangeError|SyntaxError)$/.test(name) && !/svelte|effect_/i.test(name + message)) return;
    show(name + ": " + message);
  };
  var show = function (said) {
    if (told || !document.body) return;
    told = true;
    var bar = document.createElement("div");
    bar.id = "fault";
    var text = document.createElement("span");
    var at = document.documentElement.getAttribute("data-at");
    text.textContent = said.slice(0, 240) + (at ? " \u00b7 " + at : "");
    var again = document.createElement("button");
    again.type = "button";
    again.className = "btn btn-line btn-sm";
    again.textContent = "\u21bb";
    again.onclick = function () { location.reload(); };
    bar.appendChild(text);
    bar.appendChild(again);
    document.body.appendChild(bar);
  };
  window.__boot.fault = function (said) { show(String(said)); };
  addEventListener("error", function (e) { if (e.error) fault(String(e.error.name), String(e.error.message)); });
  addEventListener("unhandledrejection", function (e) { if (e.reason && e.reason.stack) fault(String(e.reason.name), String(e.reason.message)); });

  var rec = null;
  try { rec = JSON.parse(localStorage.getItem("orbit.sk") || "null"); } catch (e) {}
  var shape = rec && rec[matchMedia("(max-width: 700px)").matches ? "m" : "d"];
  var esc = function (s) { return String(s).replace(/[&<>"]/g, function (c) { return "&#" + c.charCodeAt(0) + ";"; }); };
  var boxes = function (list, side) {
    return (list || []).map(function (b) {
      return '<i class="sk-' + (b[0] === "l" ? "l" : b[0] === "b" ? "b" : "c") + '" style="' + side + ":" + +b[1] + "px;top:" + +b[2] + "px;width:" + +b[3] + "px;height:" + +b[4] + 'px"></i>';
    }).join("");
  };
  var tabs = shape && shape.tabs ? shape.tabs : [];
  var nav = tabs.map(function (t, i) { return '<button type="button" class="' + (i === shape.on ? "on" : "") + '">' + esc(t) + "</button>"; }).join("");
  var sk = document.createElement("div");
  sk.id = "sk";
  sk.setAttribute("aria-hidden", "true");
  sk.innerHTML =
    '<div class="ovwrap"><header class="ovtop"><span class="wordmark"><span class="mark"></span>Orbit</span>' +
    (nav ? '<nav class="nav only-d">' + nav + "</nav>" : "") +
    '<span class="sp"></span>' + (shape ? boxes(shape.top, "right") : "") + "</header>" +
    '<div class="ov"><div class="ovl" style="min-height:' + (shape ? +shape.h : 0) + 'px">' + (shape ? boxes(shape.col, "left") : "") + '</div><div class="gwrap"><i class="gph"></i></div></div></div>' +
    (nav ? '<nav class="tab-text only-m" style="--i:' + +shape.on + ";--n:" + tabs.length + '">' + nav + "</nav>" : "");
  document.body.insertBefore(sk, document.body.firstChild);
})();
