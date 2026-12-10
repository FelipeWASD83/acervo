// Acervo: the page. Draws the shelf from what the Rust side sends and asks it to do things (play, favorite, ...).
"use strict";

const T = window.__TAURI__;
const invoke = (cmd, args) => T.core.invoke(cmd, args);
const appWindow = T.window.getCurrentWindow();
const $ = (s, r = document) => r.querySelector(s);
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

const ICONS = {
  play: '<svg viewBox="0 0 24 24"><path d="M7 4.8v14.4a1 1 0 0 0 1.5.86l11.6-7.2a1 1 0 0 0 0-1.72L8.5 3.94A1 1 0 0 0 7 4.8Z"/></svg>',
  heart: '<svg viewBox="0 0 24 24"><path d="M12 20s-7.5-4.6-7.5-10.2A4.3 4.3 0 0 1 12 7.3a4.3 4.3 0 0 1 7.5 2.5C19.5 15.4 12 20 12 20Z"/></svg>',
  folder: '<svg viewBox="0 0 24 24"><path d="M3.5 7.5a2 2 0 0 1 2-2h4l2 2h7a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2Z"/></svg>',
  image: '<svg viewBox="0 0 24 24"><rect x="3.5" y="5" width="17" height="14" rx="2"/><circle cx="9" cy="10" r="1.6"/><path d="m4 17 5-4.5 4 3.5 3-2.5 4 3.5"/></svg>',
  info: '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="8.5"/><path d="M12 11v5M12 8h.01"/></svg>',
  back: '<svg viewBox="0 0 24 24"><path d="M15 5l-7 7 7 7"/></svg>',
  heartSolid: '<svg viewBox="0 0 24 24"><path d="M12 20s-7.5-4.6-7.5-10.2A4.3 4.3 0 0 1 12 7.3a4.3 4.3 0 0 1 7.5 2.5C19.5 15.4 12 20 12 20Z"/></svg>',
};

const state = {
  games: [],
  byId: new Map(),
  settings: {},
  version: "",
  hasCartucho: false,
  hasKey: false,
  dataDir: "",
  view: "home",
  featured: null,
  gameId: null,
  prevView: "home",
  filter: "all",
  sort: "recent",
  query: "",
  test: null,
};

// ---------------------------------------------------------------- formatting

function fmtPlayed(min) {
  if (!min) return t("never");
  if (min < 60) return t("minutes", { n: min });
  const h = min / 60;
  return t("hours", { n: h < 10 ? h.toLocaleString(LANG === "pt" ? "pt-BR" : "en-US", { maximumFractionDigits: 1 }) : Math.round(h).toLocaleString(LANG === "pt" ? "pt-BR" : "en-US") });
}

function fmtWhen(ts) {
  if (!ts) return t("never");
  const d0 = new Date(); d0.setHours(0, 0, 0, 0);
  const days = Math.floor((d0.getTime() / 1000 - ts) / 86400) + 1;
  if (ts * 1000 >= d0.getTime()) return t("today");
  if (days <= 1) return t("yesterday");
  if (days < 14) return t("days.ago", { n: days });
  if (days < 60) return t("weeks.ago", { n: Math.round(days / 7) });
  if (days < 365) return t("months.ago", { n: Math.round(days / 30) });
  return t("years.ago", { n: Math.round(days / 365) });
}

function fmtSize(b) {
  if (!b) return "";
  const loc = LANG === "pt" ? "pt-BR" : "en-US";
  const gb = b / 1024 ** 3;
  if (gb >= 1) return gb.toLocaleString(loc, { maximumFractionDigits: gb < 100 ? 1 : 0 }) + " GB";
  return Math.max(1, Math.round(b / 1024 ** 2)).toLocaleString(loc) + " MB";
}

function sourceLabel(g) {
  const s = t("src." + g.source);
  return g.platform ? s + " · " + g.platform : s;
}

function initials(name) {
  return name.replace(/[^\p{L}\p{N} ]/gu, "").split(/\s+/).filter(Boolean).slice(0, 2).map((w) => w[0]).join("").toUpperCase();
}

// ---------------------------------------------------------------- accent colour

function luminance(hex) {
  const n = parseInt(hex.slice(1), 16);
  const c = [n >> 16, (n >> 8) & 255, n & 255].map((v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; });
  return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
}

function setAccent(color) {
  const c = /^#[0-9a-f]{6}$/i.test(color || "") ? color : "#ff8a4c";
  const root = document.documentElement.style;
  root.setProperty("--destaque", c);
  root.setProperty("--no-destaque", luminance(c) > 0.3 ? "#14100d" : "#ffffff");
}

// ---------------------------------------------------------------- data

function setGames(list) {
  state.games = list;
  state.byId = new Map(list.map((g) => [g.id, g]));
}

function recentGames() {
  return state.games.filter((g) => g.lastPlayed).sort((a, b) => b.lastPlayed - a.lastPlayed);
}

function pickFeatured() {
  if (state.featured && state.byId.has(state.featured)) return state.byId.get(state.featured);
  const want = state.settings.featured;
  if (want && state.byId.has(want)) return state.byId.get(want);
  return recentGames()[0] || state.games.slice().sort((a, b) => a.sortName.localeCompare(b.sortName))[0] || null;
}

function updateGame(v) {
  const i = state.games.findIndex((g) => g.id === v.id);
  if (i >= 0) state.games[i] = v; else state.games.push(v);
  state.byId.set(v.id, v);
}

// ---------------------------------------------------------------- top bar

function renderRecents() {
  const box = $("#recents");
  const list = recentGames().slice(0, 7);
  const f = pickFeatured();
  box.innerHTML = list.map((g) => {
    const img = g.art.icon || g.art.cover;
    const style = img ? `style="background-image:url('${img}')"` : "";
    const cls = ["recent", f && f.id === g.id && state.view === "home" ? "on" : "", g.running ? "playing" : ""].join(" ");
    return `<button class="${cls}" data-id="${esc(g.id)}" title="${esc(g.name)}" ${style}>${img ? "" : esc(initials(g.name))}</button>`;
  }).join("");
  box.hidden = list.length === 0;
}

$("#recents").addEventListener("click", (e) => {
  const b = e.target.closest(".recent");
  if (!b) return;
  feature(b.dataset.id);
  if (state.view !== "home") show("home");
});

function markNav() {
  document.querySelectorAll(".tab").forEach((b) => b.setAttribute("aria-current", b.dataset.view === state.view || (state.view === "game" && b.dataset.view === state.prevView) ? "page" : "false"));
  $("#open-settings").setAttribute("aria-current", state.view === "settings" ? "page" : "false");
  document.body.classList.toggle("solid-bar", state.view === "library" || state.view === "settings");
}

document.querySelectorAll(".tab").forEach((b) => b.addEventListener("click", () => show(b.dataset.view)));
$("#open-settings").addEventListener("click", () => show(state.view === "settings" ? state.prevView || "home" : "settings"));
$("#win-min").addEventListener("click", () => appWindow.minimize());
$("#win-max").addEventListener("click", () => appWindow.toggleMaximize());
$("#win-close").addEventListener("click", () => appWindow.close());

// ---------------------------------------------------------------- views

function show(view, opts = {}) {
  if (view !== "game" && view !== state.view && state.view !== "game") state.prevView = state.view;
  if (view === "game" && state.view !== "game") state.prevView = state.view;
  state.view = view;
  for (const id of ["home", "game", "library", "settings"]) {
    const el = document.getElementById(id);
    const on = id === view;
    if (on && el.hidden) { el.hidden = false; el.style.animation = "none"; void el.offsetWidth; el.style.animation = ""; }
    else if (!on) el.hidden = true;
  }
  if (view === "home") renderHome(opts.swap);
  if (view === "library") renderLibrary();
  if (view === "game") renderGame();
  if (view === "settings") renderSettings();
  if (view !== "game") {
    const f = pickFeatured();
    setAccent(f && f.color);
  }
  markNav();
  renderRecents();
}

// ---------------------------------------------------------------- home

let stageFront = 0;
function setStage(url) {
  const imgs = document.querySelectorAll("#home .stage-img");
  const stage = $("#home .stage");
  const cur = imgs[stageFront];
  if (!url) {
    imgs.forEach((i) => i.classList.remove("on"));
    stage.classList.add("no-art");
    return;
  }
  stage.classList.remove("no-art");
  if (cur.dataset.src === url && cur.classList.contains("on")) return;
  const next = imgs[1 - stageFront];
  next.onload = () => {
    next.classList.add("on");
    cur.classList.remove("on");
    stageFront = 1 - stageFront;
  };
  next.dataset.src = url;
  next.src = url;
}

function factsHtml(g) {
  const parts = [];
  parts.push(`<div class="fact"><b>${esc(fmtWhen(g.lastPlayed))}</b><span>${t("last.played")}</span></div>`);
  if (g.minutes) parts.push(`<div class="fact"><b>${esc(fmtPlayed(g.minutes))}</b><span>${t("time.played")}</span></div>`);
  if (g.sizeBytes) parts.push(`<div class="fact"><b>${esc(fmtSize(g.sizeBytes))}</b><span>${t("size")}</span></div>`);
  parts.push(`<div class="fact"><b>${esc(t("src." + g.source))}</b><span>${g.platform ? esc(g.platform) : t("source")}</span></div>`);
  return `<div class="facts">${parts.join("")}</div>`;
}

function actionsHtml(g, withDetails) {
  const play = g.running
    ? `<button class="pill primary running" data-act="play">${ICONS.play}${t("playing")}</button>`
    : `<button class="pill primary" data-act="play">${ICONS.play}${t("play")}</button>`;
  const fav = `<button class="pill ghost ${g.favorite ? "on" : ""}" data-act="fav" aria-pressed="${g.favorite}">${ICONS.heart}${g.favorite ? t("favorited") : t("favorite")}</button>`;
  const more = withDetails
    ? `<button class="pill ghost" data-act="details">${ICONS.info}${t("details")}</button>`
    : `<button class="pill ghost" data-act="folder" ${g.installDir ? "" : "disabled"}>${ICONS.folder}${t("open.folder")}</button><button class="pill ghost" data-act="bg">${ICONS.image}${t("change.bg")}</button>`;
  return `<div class="actions">${play}${fav}${more}</div>`;
}

function titleHtml(g) {
  return g.art.logo
    ? `<img class="feature-logo" src="${g.art.logo}" alt="${esc(g.name)}">`
    : `<h1>${esc(g.name)}</h1>`;
}

function renderHome(swap) {
  const g = pickFeatured();
  const box = $("#feature");
  $("#empty-home").hidden = !!g;
  if (!g) {
    box.innerHTML = "";
    $("#empty-home").textContent = t("home.none");
    setStage(null);
    return;
  }
  setAccent(g.color);
  setStage(g.art.hero || g.art.cover);
  box.dataset.id = g.id;
  box.innerHTML = titleHtml(g) + factsHtml(g) + actionsHtml(g, true);
  if (swap) { box.classList.remove("swap"); void box.offsetWidth; box.classList.add("swap"); }
}

function feature(id) {
  if (!state.byId.has(id)) return;
  const changed = state.featured !== id;
  state.featured = id;
  if (state.view === "home") renderHome(changed);
  renderRecents();
}

async function act(action, id, btn) {
  const g = state.byId.get(id);
  if (!g) return;
  if (action === "play") {
    try {
      await invoke("play", { id });
      toast(t("opening", { name: g.name }));
      state.settings.featured = id;
    } catch (e) { toast(t("open.failed", { e }), true); }
  } else if (action === "fav") {
    try { updateGame(await invoke("set_favorite", { id, on: !g.favorite })); refreshVisible(); } catch (e) { toast(t("error", { e }), true); }
  } else if (action === "details") {
    state.gameId = id;
    show("game");
  } else if (action === "folder") {
    try { await invoke("open_folder", { id }); } catch (e) { toast(t("error", { e }), true); }
  } else if (action === "bg") {
    openBackgrounds(id);
  }
}

document.addEventListener("click", (e) => {
  const b = e.target.closest("[data-act]");
  if (!b) return;
  const holder = b.closest("[data-id]");
  if (holder) act(b.dataset.act, holder.dataset.id, b);
});

// ---------------------------------------------------------------- game page

let aboutToken = 0;
function renderGame() {
  const g = state.byId.get(state.gameId);
  const el = $("#game");
  if (!g) { show("library"); return; }
  setAccent(g.color);
  const bg = g.art.hero || g.art.cover;
  const rows = [
    [t("time.played"), esc(fmtPlayed(g.minutes))],
    [t("last.played"), esc(fmtWhen(g.lastPlayed))],
    g.sizeBytes ? [t("size"), esc(fmtSize(g.sizeBytes))] : null,
    [t("source"), esc(sourceLabel(g))],
    g.installDir ? [t("folder"), `<button class="path" data-act="folder">${esc(g.installDir)}</button>`] : null,
  ].filter(Boolean);
  el.innerHTML = `
    <div class="g-hero" data-id="${esc(g.id)}">
      ${bg ? `<img class="bg" src="${bg}" alt="">` : ""}
      <div class="shade"></div>
      <button class="back" id="back">${ICONS.back}${t("back")}</button>
      <div class="feature">${titleHtml(g)}${actionsHtml(g, false)}</div>
    </div>
    <div class="g-body" data-id="${esc(g.id)}">
      <div>
        <h2>${t("about")}</h2>
        <p class="about muted" id="about">${t("loading.about")}</p>
      </div>
      <div>
        <dl class="stats">${rows.map(([k, v]) => `<dt>${k}</dt><dd>${v}</dd>`).join("")}</dl>
        <div id="exe-box"></div>
      </div>
    </div>`;
  el.scrollTop = 0;
  $("#back").addEventListener("click", () => show(state.prevView || "library"));
  const token = ++aboutToken;
  invoke("details", { id: g.id }).then((d) => {
    if (token !== aboutToken) return;
    const p = $("#about");
    if (!p) return;
    p.textContent = d.description || t("no.about");
    p.classList.toggle("muted", !d.description);
  }).catch(() => { const p = $("#about"); if (p) p.textContent = t("no.about"); });
  if (g.source === "other") renderExe(g);
}

async function renderExe(g) {
  const box = $("#exe-box");
  if (!box) return;
  let opts = [];
  try { opts = await invoke("exe_options", { id: g.id }); } catch (_) {}
  box.innerHTML = `
    <h2 style="margin-top:var(--e6)">${t("exe")}</h2>
    <div class="exe-list">${opts.map((o) => `<button class="exe-opt ${o.chosen ? "on" : ""}" data-path="${esc(o.path)}">${esc(o.name)}</button>`).join("")}
      <button class="exe-opt" data-pick="1">${t("exe.other")}</button></div>
    ${g.exeGuessed && !g.exe ? `<p class="note">${t("exe.guessed")}</p>` : ""}`;
  box.onclick = async (e) => {
    const b = e.target.closest(".exe-opt");
    if (!b) return;
    try {
      const v = b.dataset.pick ? await invoke("pick_exe", { id: g.id }) : await invoke("set_exe", { id: g.id, path: b.dataset.path });
      if (v) { updateGame(v); renderExe(v); }
    } catch (err) { toast(t("error", { e: err }), true); }
  };
}

// ---------------------------------------------------------------- background picker

async function openBackgrounds(id) {
  const g = state.byId.get(id);
  const wrap = $("#sheet");
  const sheet = $("#sheet .sheet");
  wrap.hidden = false;
  sheet.innerHTML = `<div class="sheet-head"><h2>${esc(t("bg.title", { name: g.name }))}</h2><button class="pill ghost small" id="sheet-close">${t("close")}</button></div><p class="status">${t("bg.loading")}</p>`;
  $("#sheet-close").onclick = closeSheet;
  let res;
  try { res = await invoke("backgrounds", { id }); } catch (e) { sheet.querySelector(".status").textContent = t("error", { e }); return; }
  if (wrap.hidden) return;
  sheet.innerHTML = `
    <div class="sheet-head"><h2>${esc(t("bg.title", { name: g.name }))}</h2>
      <div class="actions">${res.custom ? `<button class="pill ghost small" data-bg="default">${t("bg.default")}</button>` : ""}<button class="pill ghost small" id="sheet-close">${t("close")}</button></div></div>
    <div class="bgs">
      ${res.options.map((o) => `<button class="bg-opt ${o.current ? "on" : ""}" data-bg="${o.index}"><img src="${o.thumb}" alt="" loading="lazy"><span class="badge">${t("bg.kind." + o.kind)}</span></button>`).join("")}
      <button class="bg-opt bg-add" data-bg="own">${t("bg.own")}</button>
    </div>
    ${res.hasKey ? "" : `<p class="note" style="margin-top:var(--e4)">${t("bg.nokey")}</p>`}`;
  $("#sheet-close").onclick = closeSheet;
  sheet.onclick = async (e) => {
    const b = e.target.closest("[data-bg]");
    if (!b) return;
    const k = b.dataset.bg;
    try {
      let v;
      if (k === "own") v = await invoke("pick_background", { id });
      else if (k === "default") v = await invoke("set_background", { id, index: null });
      else v = await invoke("set_background", { id, index: Number(k) });
      if (v) { updateGame(v); closeSheet(); refreshVisible(); }
    } catch (err) { toast(t("error", { e: err }), true); }
  };
}

function closeSheet() {
  $("#sheet").hidden = true;
}
$("#sheet").addEventListener("click", (e) => { if (e.target.id === "sheet") closeSheet(); });

// ---------------------------------------------------------------- library

const FILTERS = ["all", "favorites", "steam", "epic", "xbox", "cartucho", "other"];
const SORTS = ["recent", "played", "az"];

function filtered() {
  const q = state.query.trim().toLowerCase();
  let list = state.games.filter((g) => {
    if (state.filter === "favorites" && !g.favorite) return false;
    if (["steam", "epic", "xbox", "cartucho", "other"].includes(state.filter) && g.source !== state.filter) return false;
    if (q && !g.name.toLowerCase().includes(q)) return false;
    return true;
  });
  const byName = (a, b) => a.sortName.localeCompare(b.sortName);
  if (state.sort === "az") list.sort(byName);
  else if (state.sort === "played") list.sort((a, b) => b.minutes - a.minutes || byName(a, b));
  else list.sort((a, b) => (b.lastPlayed || 0) - (a.lastPlayed || 0) || byName(a, b));
  return list;
}

function filterCount(f) {
  if (f === "all") return state.games.length;
  if (f === "favorites") return state.games.filter((g) => g.favorite).length;
  return state.games.filter((g) => g.source === f).length;
}

function renderFilters() {
  const visible = FILTERS.filter((f) => {
    if (f === "cartucho") return state.hasCartucho || filterCount(f) > 0;
    if (f === "other") return state.settings.otherEnabled || filterCount(f) > 0;
    return true;
  });
  if (!visible.includes(state.filter)) state.filter = "all";
  $("#filters").innerHTML = visible.map((f) => `<button class="chip" role="tab" data-filter="${f}" aria-selected="${state.filter === f}">${t("filter." + f)}<span class="n">${filterCount(f)}</span></button>`).join("");
  $("#sorts").innerHTML = SORTS.map((s) => `<button data-sort="${s}" aria-pressed="${state.sort === s}">${t("sort." + s)}</button>`).join("");
}

function coverHtml(g) {
  const img = g.art.cover ? `<img src="${g.art.cover}" alt="" loading="lazy" decoding="async">` : "";
  const icon = g.art.icon ? `<span class="nc-icon" style="background-image:url('${g.art.icon}')"></span>` : "";
  const card = `<div class="namecard" style="--cor:${g.color || "#5b6270"}"><small>${esc(t("src." + g.source))}</small>${icon}${esc(g.name)}</div>`;
  const fav = g.favorite ? `<span class="fav">${ICONS.heartSolid}</span>` : "";
  const live = g.running ? `<span class="badge live" style="background:rgba(74,222,128,.18);color:var(--sucesso)">${t("playing")}</span>` : "";
  return `<div class="cover">${card}${img}${fav}${live}</div>`;
}

function renderLibrary() {
  renderFilters();
  const list = filtered();
  const n = list.length;
  $("#lib-count").textContent = n === 1 ? t("game.count1") : t("games.count", { n });
  $("#search").placeholder = t("search");
  $("#grid").innerHTML = list.map((g) => `
    <button class="card" data-open="${esc(g.id)}" title="${esc(g.name)}">
      ${coverHtml(g)}
      <span class="card-name">${esc(g.name)}</span>
      <span class="card-sub">${esc(g.minutes ? fmtPlayed(g.minutes) : t("src." + g.source))}</span>
    </button>`).join("");
  const empty = $("#lib-empty");
  empty.hidden = n > 0;
  empty.textContent = state.games.length ? t("lib.none.filter") : t("lib.none");
}

$("#filters").addEventListener("click", (e) => {
  const b = e.target.closest("[data-filter]");
  if (!b) return;
  state.filter = b.dataset.filter;
  saveSettings({ filter: state.filter });
  renderLibrary();
});
$("#sorts").addEventListener("click", (e) => {
  const b = e.target.closest("[data-sort]");
  if (!b) return;
  state.sort = b.dataset.sort;
  saveSettings({ sort: state.sort });
  renderLibrary();
});
let searchTimer;
$("#search").addEventListener("input", (e) => {
  clearTimeout(searchTimer);
  searchTimer = setTimeout(() => { state.query = e.target.value; renderLibrary(); }, 60);
});
$("#grid").addEventListener("click", (e) => {
  const c = e.target.closest("[data-open]");
  if (!c) return;
  state.gameId = c.dataset.open;
  state.featured = c.dataset.open;
  show("game");
});

// ---------------------------------------------------------------- settings

function saveSettings(patch) {
  Object.assign(state.settings, patch);
  return invoke("save_settings", { patch }).then((s) => { state.settings = s; return s; }).catch((e) => toast(t("error", { e }), true));
}

function sw(on, key) {
  return `<button class="switch" role="switch" aria-checked="${!!on}" data-switch="${key}"></button>`;
}

function renderSettings() {
  const s = state.settings;
  const folders = (s.otherFolders || []).map((f) => `<div class="folder"><span>${esc(f)}</span><button class="link" data-rmfolder="${esc(f)}">${t("set.other.remove")}</button></div>`).join("");
  $("#settings").innerHTML = `
  <div class="set">
    <h1>${t("set.title")}</h1>
    <div class="group">
      <h2>${t("set.general")}</h2>
      <div class="row"><div class="lbl"><b>${t("set.language")}</b><span>${t("set.language.sub")}</span></div>
        <div class="seg" id="lang">${["auto", "pt", "en"].map((l) => `<button data-lang="${l}" aria-pressed="${(s.language || "auto") === l}">${l === "auto" ? t("lang.auto") : l === "pt" ? "Português" : "English"}</button>`).join("")}</div></div>
      <div class="row"><div class="lbl"><b>${t("set.startup")}</b><span>${t("set.startup.sub")}</span></div>${sw(s.startWithWindows, "startWithWindows")}</div>
      <div class="row"><div class="lbl"><b>${t("set.usage")}</b><span>${t("set.usage.sub")}</span></div>${sw(s.showUsage, "showUsage")}</div>
    </div>
    <div class="group">
      <h2>${t("set.art")}</h2>
      <div class="lbl"><b>${t("set.key")}</b><span class="status">${t("set.key.sub")}</span></div>
      <div class="field"><input id="sgdb" type="password" autocomplete="off" spellcheck="false" placeholder="${state.hasKey ? "••••••••••••••••" : t("set.key.placeholder")}">
        <button class="pill ghost small" id="sgdb-save">${t("save")}</button>
        ${state.hasKey ? `<button class="pill ghost small" id="sgdb-remove">${t("set.key.remove")}</button>` : ""}</div>
      <span class="status ${state.hasKey ? "ok" : ""}" id="sgdb-status">${state.hasKey ? t("set.key.saved") : t("set.key.none")}</span>
    </div>
    <div class="group">
      <div class="row"><div class="lbl"><b>${t("set.other")}</b><span>${t("set.other.sub")}</span></div>${sw(s.otherEnabled, "otherEnabled")}</div>
      <div class="folders">${folders || `<span class="status">${t("set.other.empty")}</span>`}</div>
      <div><button class="pill ghost small" id="add-folder">${t("set.other.add")}</button></div>
    </div>
    <div class="group">
      <h2>${t("set.update")}</h2>
      <div class="row"><div class="lbl"><b>${t("set.version", { v: esc(state.version) })}</b><span class="status" id="upd-status"></span></div>
        <div class="actions"><button class="pill ghost small" id="upd-check">${t("set.check")}</button><button class="pill primary small" id="upd-apply" hidden>${t("set.install")}</button></div></div>
    </div>
    <div class="group">
      <h2>${t("set.data")}</h2>
      <div class="row"><div class="lbl"><span>${esc(t("set.data.sub", { p: state.dataDir }))}</span></div><button class="pill ghost small" id="open-data">${t("set.data.open")}</button></div>
    </div>
  </div>`;
}

$("#settings").addEventListener("click", async (e) => {
  const swb = e.target.closest("[data-switch]");
  if (swb) {
    const key = swb.dataset.switch;
    const on = swb.getAttribute("aria-checked") !== "true";
    swb.setAttribute("aria-checked", on);
    await saveSettings({ [key]: on });
    if (key === "showUsage") $("#usage").hidden = !on;
    return;
  }
  const lang = e.target.closest("[data-lang]");
  if (lang) {
    await saveSettings({ language: lang.dataset.lang });
    setLanguage(lang.dataset.lang);
    applyStaticTexts();
    renderSettings();
    renderRecents();
    return;
  }
  const rm = e.target.closest("[data-rmfolder]");
  if (rm) {
    try { state.settings = await invoke("remove_other_folder", { path: rm.dataset.rmfolder }); } catch (err) { toast(t("error", { e: err }), true); }
    renderSettings();
    return;
  }
  const id = e.target.closest("button") && e.target.closest("button").id;
  if (id === "add-folder") {
    try { const s = await invoke("add_other_folder"); if (s) state.settings = s; } catch (err) { toast(t("error", { e: err }), true); }
    renderSettings();
  } else if (id === "sgdb-save" || id === "sgdb-remove") {
    const key = id === "sgdb-remove" ? "" : $("#sgdb").value.trim();
    if (id === "sgdb-save" && !key) return;
    try {
      state.hasKey = await invoke("set_sgdb_key", { key });
      renderSettings();
    } catch (err) {
      const st = $("#sgdb-status");
      st.textContent = t("error", { e: err });
      st.className = "status bad";
    }
  } else if (id === "upd-check") {
    const st = $("#upd-status");
    st.className = "status";
    st.textContent = t("set.checking");
    try {
      const a = await invoke("check_update");
      st.textContent = a.newer ? t("set.available", { v: a.latest }) : t("set.uptodate");
      st.className = "status " + (a.newer ? "" : "ok");
      $("#upd-apply").hidden = !a.newer;
    } catch (err) { st.textContent = t("error", { e: err }); st.className = "status bad"; }
  } else if (id === "upd-apply") {
    const st = $("#upd-status");
    st.textContent = t("set.installing");
    $("#upd-apply").disabled = true;
    try {
      const file = await invoke("apply_update");
      st.textContent = t("set.downloaded", { f: file });
      st.className = "status ok";
      $("#upd-apply").hidden = true;
    } catch (err) { st.textContent = t("error", { e: err }); st.className = "status bad"; $("#upd-apply").disabled = false; }
  } else if (id === "open-data") {
    invoke("open_data_folder");
  }
});

// ---------------------------------------------------------------- small things

// image events do not bubble, so they are caught on the way down (inline handlers are blocked by the page's CSP)
document.addEventListener("load", (e) => {
  const el = e.target;
  if (el.matches && el.matches(".cover img")) el.classList.add("ok");
}, true);
document.addEventListener("error", (e) => {
  const el = e.target;
  if (!el.matches) return;
  if (el.matches(".cover img")) el.remove();
  else if (el.matches(".feature-logo")) {
    const h = document.createElement("h1");
    h.textContent = el.alt;
    el.replaceWith(h);
  }
}, true);

function toast(text, bad) {
  const el = document.createElement("div");
  el.className = "toast" + (bad ? " bad" : "");
  el.textContent = text;
  $("#toasts").appendChild(el);
  setTimeout(() => el.remove(), 3200);
}

function refreshVisible() {
  if (state.view === "home") renderHome(false);
  else if (state.view === "library") renderLibrary();
  else if (state.view === "game") {
    // keep the page (and its loaded description); only update what changes
    const g = state.byId.get(state.gameId);
    if (g) {
      const hero = document.querySelector("#game .g-hero");
      const bg = g.art.hero || g.art.cover;
      const img = hero && hero.querySelector("img.bg");
      if (img && bg && img.getAttribute("src") !== bg) img.src = bg;
      const f = hero && hero.querySelector(".feature");
      if (f) f.innerHTML = titleHtml(g) + actionsHtml(g, false);
      setAccent(g.color);
    }
  }
  renderRecents();
}

function applyStaticTexts() {
  document.querySelectorAll("[data-t]").forEach((el) => { el.textContent = t(el.dataset.t); });
  document.querySelectorAll("[data-t-title]").forEach((el) => { el.title = t(el.dataset.tTitle); });
}

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    if (!$("#sheet").hidden) closeSheet();
    else if (state.view === "game") show(state.prevView || "library");
    else if (state.view === "settings") show(state.prevView || "home");
    return;
  }
  const typing = e.target.tagName === "INPUT";
  if ((e.key === "/" && !typing) || (e.key.toLowerCase() === "f" && e.ctrlKey)) {
    e.preventDefault();
    if (state.view !== "library") show("library");
    $("#search").focus();
  }
});

document.addEventListener("visibilitychange", () => invoke("usage_visible", { on: !document.hidden }));

// ---------------------------------------------------------------- start

async function start() {
  const b = await invoke("boot");
  setGames(b.games);
  state.settings = b.settings;
  state.version = b.version;
  state.hasCartucho = b.hasCartucho;
  state.hasKey = b.hasKey;
  state.dataDir = b.dataDir;
  state.test = b.test;
  state.filter = b.settings.filter || "all";
  state.sort = SORTS.includes(b.settings.sort) ? b.settings.sort : "recent";
  setLanguage(b.settings.language);
  applyStaticTexts();
  $("#usage").hidden = !b.settings.showUsage;

  await T.event.listen("games", (ev) => { setGames(ev.payload); refreshVisible(); });
  await T.event.listen("game", (ev) => { updateGame(ev.payload); refreshVisible(); });
  await T.event.listen("usage", (ev) => {
    const u = ev.payload;
    const el = $("#usage");
    el.innerHTML = (u.cpu != null ? `<span>CPU <b>${u.cpu}%</b></span>` : "") + (u.gpu != null ? `<span>GPU <b>${u.gpu}%</b></span>` : "");
  });

  show("home");
  // the window is shown once the first picture is in place (or quickly, when there is none)
  const first = document.querySelector("#home .stage-img.on, #home .stage-img[src]");
  await new Promise((res) => {
    if (!first || first.complete) return res();
    first.addEventListener("load", res, { once: true });
    first.addEventListener("error", res, { once: true });
    setTimeout(res, 600);
  });
  requestAnimationFrame(() => requestAnimationFrame(async () => {
    const ms = await invoke("ready");
    window.__readyMs = ms;
    if (state.test && window.runTest) window.runTest(state.test);
  }));
}

start().catch((e) => {
  document.body.insertAdjacentHTML("beforeend", `<p style="position:fixed;left:32px;bottom:32px;color:#ff6b6b">${esc(String(e))}</p>`);
  invoke("ready");
});
