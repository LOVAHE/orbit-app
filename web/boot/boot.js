(function () {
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
