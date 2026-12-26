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
  stack: '<svg viewBox="0 0 24 24"><path d="M12 4 3.5 8.5 12 13l8.5-4.5Z"/><path d="m3.5 12.5 8.5 4.5 8.5-4.5"/><path d="m3.5 16.5 8.5 4.5 8.5-4.5"/></svg>',
  eyeOff: '<svg viewBox="0 0 24 24"><path d="M3 3l18 18"/><path d="M10.6 6.2A9.6 9.6 0 0 1 12 6c5.5 0 9 6 9 6a15.7 15.7 0 0 1-2.9 3.6M6.4 7.6C4.2 9.2 3 12 3 12s3.5 6 9 6a8.6 8.6 0 0 0 3.6-.8"/><path d="M9.9 9.9a3 3 0 0 0 4.2 4.2"/></svg>',
  eye: '<svg viewBox="0 0 24 24"><path d="M3 12s3.5-6 9-6 9 6 9 6-3.5 6-9 6-9-6-9-6Z"/><circle cx="12" cy="12" r="2.8"/></svg>',
  plus: '<svg viewBox="0 0 24 24"><path d="M12 5v14M5 12h14"/></svg>',
  check: '<svg viewBox="0 0 24 24"><path d="m5 12.5 4.5 4.5L19 7.5"/></svg>',
  caret: '<svg viewBox="0 0 24 24"><path d="m7 10 5 5 5-5"/></svg>',
  x: '<svg viewBox="0 0 24 24"><path d="M7 7l10 10M17 7 7 17"/></svg>',
  pencil: '<svg viewBox="0 0 24 24"><path d="M4.5 19.5h4l10-10a2.8 2.8 0 0 0-4-4l-10 10Z"/><path d="m13.5 6.5 4 4"/></svg>',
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
  collections: [],
  // library filters, one per row (see FILTER_ROWS)
  show: "all",
  store: "",
  genre: "",
  collection: 0,
  sort: "recent",
  libView: "grid",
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

// the art colour of the game on screen; without one, the app's own white
function setAccent(color) {
  const c = /^#[0-9a-f]{6}$/i.test(color || "") ? color : "#f2f3f5";
  const root = document.documentElement.style;
  root.setProperty("--arte", c);
  root.setProperty("--no-arte", luminance(c) > 0.3 ? "#0b0c0e" : "#ffffff");
}

// ---------------------------------------------------------------- data

function setGames(list) {
  state.games = list;
  state.byId = new Map(list.map((g) => [g.id, g]));
}

function recentGames() {
  return state.games.filter((g) => g.lastPlayed && !g.hidden).sort((a, b) => b.lastPlayed - a.lastPlayed);
}

function pickFeatured() {
  if (state.featured && state.byId.has(state.featured)) return state.byId.get(state.featured);
  const want = state.settings.featured;
  if (want && state.byId.has(want)) return state.byId.get(want);
  return recentGames()[0] || state.games.filter((g) => !g.hidden).sort((a, b) => a.sortName.localeCompare(b.sortName))[0] || null;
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
  sendBar(list, f);
}

// ---------------------------------------------------------------- the island (docs/canal-da-ilha.md)
// With the island's pill over the window, the island draws this row and the page hides its own.

let lastBar = "";
function sendBar(list, f) {
  const games = list.map((g) => ({ id: g.id, name: g.name, color: g.color || null, current: !!(f && f.id === g.id && state.view === "home"), playing: !!g.running }));
  const key = JSON.stringify(games);
  if (key === lastBar) return;
  lastBar = key;
  invoke("bar_games", { games }).catch(() => {});
}

function applyBar(b) {
  const root = document.documentElement;
  root.classList.toggle("docked", !!b.docked);
  if (b.docked) {
    root.style.setProperty("--ilha-meio", b.center + "px");
    root.style.setProperty("--ilha-altura", b.height + "px");
  }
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

// Metacritic's own bands: 75 and up green, 50 to 74 yellow, under 50 red
function scoreHtml(score) {
  if (!score) return "";
  const band = score >= 75 ? "hi" : score >= 50 ? "mid" : "lo";
  return `<span class="score ${band}">${score}</span>`;
}

function beatText(g) {
  return g.beat && g.beat.main ? fmtPlayed(g.beat.main) : "";
}

function factsHtml(g) {
  const parts = [];
  parts.push(`<div class="fact"><b>${esc(fmtWhen(g.lastPlayed))}</b><span>${t("last.played")}</span></div>`);
  if (g.minutes) parts.push(`<div class="fact"><b>${esc(fmtPlayed(g.minutes))}</b><span>${t("time.played")}</span></div>`);
  if (g.sizeBytes) parts.push(`<div class="fact"><b>${esc(fmtSize(g.sizeBytes))}</b><span>${t("size")}</span></div>`);
  if (beatText(g)) parts.push(`<div class="fact"><b>${esc(beatText(g))}</b><span>${t("beat")}</span></div>`);
  if (g.score) parts.push(`<div class="fact"><b>${scoreHtml(g.score)}</b><span>Metacritic</span></div>`);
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
    : (isHandAdded(g) ? `<button class="pill ghost" data-act="edit">${ICONS.pencil}${t("edit")}</button>` : `<button class="pill ghost" data-act="art">${ICONS.pencil}${t("art.edit")}</button>`) +
      `<button class="pill ghost" data-act="folder" ${g.installDir ? "" : "disabled"}>${ICONS.folder}${t("open.folder")}</button><button class="pill ghost" data-act="bg">${ICONS.image}${t("change.bg")}</button><button class="pill ghost" data-act="organize">${ICONS.stack}${t("organize")}${g.collections.length ? `<span class="pill-n">${g.collections.length}</span>` : ""}</button>`;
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

// Play. With "close on play" on, the program waits for the tray watcher to see the game and then closes the window
// (events "closing" and "launch-timeout", in start()).
async function playGame(id) {
  const g = state.byId.get(id);
  try {
    const r = await invoke("play", { id });
    toast(t(r.closing ? "opening.close" : "opening", { name: g ? g.name : "" }), false, r.closing ? 6000 : 3200);
    state.settings.featured = id;
    return { ok: true, closing: r.closing };
  } catch (e) {
    toast(t("open.failed", { e }), true, 8000);
    return { ok: false, error: String(e) };
  }
}

function waitText(secs) {
  return secs >= 60 && secs % 60 === 0 ? `${secs / 60} min` : `${secs} s`;
}

async function act(action, id, btn) {
  const g = state.byId.get(id);
  if (!g) return;
  if (action === "play") {
    await playGame(id);
  } else if (action === "fav") {
    try { updateGame(await invoke("set_favorite", { id, on: !g.favorite })); refreshVisible(); } catch (e) { toast(t("error", { e }), true); }
  } else if (action === "details") {
    state.gameId = id;
    show("game");
  } else if (action === "folder") {
    try { await invoke("open_folder", { id }); } catch (e) { toast(t("error", { e }), true); }
  } else if (action === "bg") {
    openBackgrounds(id);
  } else if (action === "edit") {
    openManual(id);
  } else if (action === "art") {
    openArt(id);
  } else if (action === "organize") {
    const r = btn.getBoundingClientRect();
    openGameMenu(id, r.left, r.bottom + 8, false);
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
    g.beat ? [t("beat"), `<span class="beat">${["main", "plus", "all"].filter((k) => g.beat[k]).map((k) => `<span><b>${esc(fmtPlayed(g.beat[k]))}</b> ${t("beat." + k)}</span>`).join("")}</span>`] : null,
    g.score ? ["Metacritic", scoreHtml(g.score)] : null,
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
        ${g.beat || g.score ? `<p class="note">${t(g.beat && g.score ? "ratings.from" : g.beat ? "ratings.from.hltb" : "ratings.from.mc")}</p>` : ""}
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
  $("#sheet .sheet").classList.remove("small", "medium");
  manualForm = null;
}

// ---------------------------------------------------------------- own art and games added by hand

const ART_KINDS = ["cover", "hero", "logo", "icon"];
// the open sheet. mode "manual": add or edit a game added by hand (program, arguments, name, art); mode "art": only
// the pictures of any other game. art[kind] is a picked file's token, or "" to drop the picture there; base[kind] is
// what the game shows now when it has no picture of its own (the store's), drawn dim in the empty slot
let manualForm = null;

// what each slot shows under an empty tile: the game's current picture, only where it is not one of its own
function baseArt(g, own) {
  const base = {};
  for (const k of ART_KINDS) base[k] = g && !own[k] ? g.art[k] || null : null;
  return base;
}

function openSheet(f) {
  manualForm = f;
  $("#sheet").hidden = false;
  $("#sheet .sheet").classList.add("medium");
  drawManual();
}

async function openManual(id = null) {
  const f = { mode: "manual", id, exe: null, exePath: "", exeMissing: false, args: "", name: "", suggested: "", art: {}, preview: {}, base: {} };
  if (id) {
    try {
      const m = await invoke("manual_game", { id });
      Object.assign(f, { exePath: m.exe, exeMissing: !m.exeFound, name: m.name, args: m.args || "" });
      for (const k of ART_KINDS) f.preview[k] = m.art[k] || null;
      f.base = baseArt(state.byId.get(id), m.art);
    } catch (e) { toast(t("error", { e }), true); return; }
  }
  openSheet(f);
  if (!id) $("#manual-name").focus();
}

async function openArt(id) {
  const g = state.byId.get(id);
  if (!g) return;
  const f = { mode: "art", id, art: {}, preview: {}, base: {} };
  try {
    const own = await invoke("game_art", { id });
    for (const k of ART_KINDS) f.preview[k] = own[k] || null;
    f.base = baseArt(g, own);
  } catch (e) { toast(t("error", { e }), true); return; }
  openSheet(f);
}

function drawManual() {
  const f = manualForm;
  if (!f) return;
  const g = f.id && state.byId.get(f.id);
  const artOnly = f.mode === "art";
  const slot = (k) => {
    const src = f.preview[k];
    const base = !src && f.base[k];
    const inner = src
      ? `<img src="${esc(src)}" alt="">`
      : base
        ? `<img class="base" src="${esc(base)}" alt=""><span class="art-swap">${ICONS.plus}${t("art.swap")}</span>`
        : `${ICONS.plus}<span>${t("art.pick")}</span>`;
    return `<div class="art-slot ${k}">
      <button type="button" class="art-tile ${src ? "has" : base ? "has base" : ""}" data-pickart="${k}" title="${t("art.pick")}">${inner}</button>
      <div class="art-cap"><b>${t("art." + k)}</b><span>${base ? t(artOnly ? "art.from.store" : "art.from.auto") : t("art.hint." + k)}</span>${src ? `<button type="button" class="link" data-dropart="${k}">${t("art.remove")}</button>` : ""}</div>
    </div>`;
  };
  const title = artOnly ? t("art.title", { name: g ? g.name : "" }) : f.id ? t("manual.title.edit", { name: g ? g.name : f.name }) : t("manual.title.add");
  const art = `
      <div class="mfield">
        ${artOnly ? "" : `<span class="mlabel-row">${t("manual.art")}</span>`}
        <div class="art-slots">${ART_KINDS.map(slot).join("")}</div>
        <p class="note">${t(artOnly ? "art.sub" : "manual.art.sub")}</p>
      </div>`;
  const foot = (left, label) => `
      <div class="sheet-foot">
        ${left}
        <div class="actions">
          <button class="pill primary small" type="submit">${label}</button>
          <button class="pill ghost small" type="button" id="sheet-close">${t("cancel")}</button>
        </div>
      </div>`;
  const fields = artOnly ? art + foot("<span></span>", t("save")) : `
      <div class="mfield">
        <span class="mlabel-row">${t("manual.exe")}</span>
        <div class="exe-pick">
          <span class="exe-path ${f.exePath ? "" : "empty"}" title="${esc(f.exePath)}"><bdi>${esc(f.exePath || t("manual.exe.none"))}</bdi></span>
          <button type="button" class="pill ghost small" data-pickexe>${f.exePath ? t("manual.exe.change") : t("manual.exe.pick")}</button>
        </div>
        ${f.exeMissing && !f.exe ? `<p class="note bad">${t("manual.exe.missing")}</p>` : ""}
      </div>
      <div class="mrow">
        <div class="mfield">
          <label for="manual-name">${t("manual.name")}</label>
          <div class="field"><input id="manual-name" maxlength="120" spellcheck="false" placeholder="${t("manual.name.placeholder")}" value="${esc(f.name)}"></div>
        </div>
        <div class="mfield">
          <label for="manual-args">${t("manual.args")}</label>
          <div class="field"><input id="manual-args" maxlength="500" spellcheck="false" placeholder="${t("manual.args.placeholder")}" value="${esc(f.args)}"></div>
        </div>
      </div>
      ${art}
      ${foot(f.id ? `<button type="button" class="pill ghost small warn" data-removegame>${t("manual.remove")}</button>` : "<span></span>", f.id ? t("save") : t("manual.add"))}`;
  $("#sheet .sheet").innerHTML = `
    <div class="sheet-head"><h2>${esc(title)}</h2></div>
    <form class="manual" id="manual-form" autocomplete="off">${fields}</form>`;
  if (!artOnly) {
    $("#manual-name").oninput = (e) => { f.name = e.target.value; };
    $("#manual-args").oninput = (e) => { f.args = e.target.value; };
  }
  $("#sheet-close").onclick = closeSheet;
  $("#manual-form").onsubmit = (e) => { e.preventDefault(); saveManual(); };
  $("#manual-form").onclick = async (e) => {
    if (e.target.closest("[data-pickexe]")) return pickManual("exe");
    const a = e.target.closest("[data-pickart]");
    if (a) return pickManual(a.dataset.pickart);
    const d = e.target.closest("[data-dropart]");
    if (d) { f.art[d.dataset.dropart] = ""; f.preview[d.dataset.dropart] = null; drawManual(); return; }
    if (e.target.closest("[data-removegame]")) confirmRemoveManual(f.id);
  };
}

const MANUAL_ERRORS = { "exists": "manual.exists", "no program": "manual.noexe", "empty name": "manual.noname", "not a program": "manual.notexe", "not a picture": "manual.notimg" };
const manualError = (e) => MANUAL_ERRORS[String(e)] ? t(MANUAL_ERRORS[String(e)]) : t("error", { e });

async function pickManual(kind) {
  try {
    const r = await invoke("pick_file", { kind });
    if (r) manualPicked(kind, r);
  } catch (e) { toast(manualError(e), true); }
}

// a file came back from the dialog (or from the test run): the program fills the name while the field still holds
// the last suggestion
function manualPicked(kind, r) {
  const f = manualForm;
  if (!f) return;
  if (kind === "exe") {
    f.exe = r.token;
    f.exePath = r.path;
    if (!f.name.trim() || f.name === f.suggested) f.name = r.name || "";
    f.suggested = r.name || "";
  } else {
    f.art[kind] = r.token;
    f.preview[kind] = r.preview;
  }
  drawManual();
}

async function saveManual() {
  const f = manualForm;
  if (!f) return;
  if (f.mode === "art") {
    try {
      updateGame(await invoke("save_art", { id: f.id, art: f.art }));
      closeSheet();
      if (state.view === "game") renderGame(); else refreshVisible();
    } catch (e) { toast(manualError(e), true); }
    return;
  }
  if (!f.id && !f.exe) { toast(t("manual.noexe"), true); return; }
  if (!f.name.trim()) { toast(t("manual.noname"), true); $("#manual-name").focus(); return; }
  try {
    const v = await invoke("save_manual", { id: f.id, form: { name: f.name, exe: f.exe, args: f.args, art: f.art } });
    updateGame(v);
    closeSheet();
    if (!f.id) {
      toast(t("manual.added", { name: v.name }));
      state.gameId = v.id;
      state.featured = v.id;
      show("game");
    } else if (state.view === "game") renderGame();
    else refreshVisible();
  } catch (e) { toast(manualError(e), true); }
}

function confirmRemoveManual(id) {
  const g = state.byId.get(id);
  if (!g) return;
  const sheet = $("#sheet .sheet");
  sheet.classList.remove("medium");
  sheet.classList.add("small");
  sheet.innerHTML = `
    <div class="sheet-head"><h2>${esc(t("manual.remove.title", { name: g.name }))}</h2></div>
    <p class="status">${t("manual.remove.confirm")}</p>
    <div class="actions" style="margin-top:var(--e4)"><button class="pill primary small danger" id="manual-del">${t("manual.remove.do")}</button><button class="pill ghost small" id="sheet-close">${t("cancel")}</button></div>`;
  $("#sheet-close").onclick = closeSheet;
  $("#manual-del").onclick = async () => {
    try {
      setGames(await invoke("remove_manual", { id }));
      closeSheet();
      if (state.featured === id) state.featured = null;
      toast(t("manual.removed", { name: g.name }));
      if (state.view === "game") show("library"); else refreshVisible();
    } catch (e) { toast(t("error", { e }), true); }
  };
}

$("#add-game").addEventListener("click", () => openManual());
$("#sheet").addEventListener("click", (e) => { if (e.target.id === "sheet") closeSheet(); });

// ---------------------------------------------------------------- library

// Four rows of filters that add up: what to show, which store, which genre, which collection.
const SHOWS = ["all", "favorites", "playing", "recent30", "never", "over10", "hidden"];
const STORES = ["steam", "epic", "xbox", "cartucho", "claude", "other", "manual"];
const isHandAdded = (g) => g.source === "manual" || g.source === "claude";
const SORTS = ["recent", "played", "az", "size", "score"];
const DAY = 86400;

function passShow(g, show) {
  if (show === "hidden") return g.hidden;
  if (g.hidden) return false;
  if (show === "favorites") return g.favorite;
  if (show === "playing") return g.running;
  if (show === "recent30") return !!g.lastPlayed && g.lastPlayed >= Date.now() / 1000 - 30 * DAY;
  if (show === "never") return !g.minutes && !g.lastPlayed;
  if (show === "over10") return g.minutes >= 600;
  return true;
}

// the games that pass every row, with one row replaced by `over` (to count what a chip would give)
function passing(over = {}) {
  const f = { show: state.show, store: state.store, genre: state.genre, collection: state.collection, ...over };
  const q = state.query.trim().toLowerCase();
  return state.games.filter((g) =>
    passShow(g, f.show) &&
    (!f.store || g.source === f.store) &&
    (!f.genre || g.genres.includes(f.genre)) &&
    (!f.collection || g.collections.includes(f.collection)) &&
    (!q || g.name.toLowerCase().includes(q)));
}

function sorted(list) {
  const byName = (a, b) => a.sortName.localeCompare(b.sortName);
  const by = {
    az: byName,
    played: (a, b) => b.minutes - a.minutes || byName(a, b),
    size: (a, b) => (b.sizeBytes || 0) - (a.sizeBytes || 0) || byName(a, b),
    // games without a score go last
    score: (a, b) => (b.score || 0) - (a.score || 0) || byName(a, b),
    source: (a, b) => STORES.indexOf(a.source) - STORES.indexOf(b.source) || byName(a, b),
    recent: (a, b) => (b.lastPlayed || 0) - (a.lastPlayed || 0) || byName(a, b),
  }[state.sort] || byName;
  return list.sort(by);
}

function allGenres() {
  const n = new Map();
  for (const g of state.games) for (const x of g.genres) n.set(x, (n.get(x) || 0) + 1);
  return [...n.keys()].sort((a, b) => a.localeCompare(b, LANG === "pt" ? "pt-BR" : "en"));
}

function availableStores() {
  return STORES.filter((s) => {
    if (s === "cartucho") return state.hasCartucho || state.games.some((g) => g.source === s);
    if (s === "other") return state.settings.otherEnabled || state.games.some((g) => g.source === s);
    return state.games.some((g) => g.source === s);
  });
}

// a pill that opens a menu; when its row is on, it shows the choice in white and a little x to clear it
function dropHtml(key, label, value) {
  const on = !!value;
  return `<span class="drop ${on ? "on" : ""}"><button data-drop="${key}">${on ? esc(value) : label}${ICONS.caret}</button>${on ? `<button class="drop-x" data-clear="${key}" title="${t("clear")}">${ICONS.x}</button>` : ""}</span>`;
}

function renderFilters() {
  // a stored choice that no longer exists falls back to "everything"
  if (state.collection && !state.collections.some((c) => c.id === state.collection)) state.collection = 0;
  const genres = allGenres();
  if (state.genre && !genres.includes(state.genre)) state.genre = "";
  const stores = availableStores();
  if (state.store && !stores.includes(state.store)) state.store = "";
  // options with nothing in them stay out of the way (the one chosen always shows)
  const shows = SHOWS.filter((s) => s === "all" || s === state.show || passing({ show: s, store: "", genre: "", collection: 0 }).length);
  if (!shows.includes(state.show)) state.show = "all";
  $("#f-show").innerHTML = shows.map((s) => `<button role="tab" data-show="${s}" aria-pressed="${state.show === s}">${t("filter." + s)}</button>`).join("");
  const coll = state.collections.find((c) => c.id === state.collection);
  $("#f-drops").innerHTML =
    (stores.length > 1 ? dropHtml("store", t("row.store"), state.store && t("filter." + state.store)) : "") +
    (genres.length ? dropHtml("genre", t("row.genre"), state.genre) : "") +
    dropHtml("collection", t("row.collection"), coll && coll.name);
  const sortName = t("sort." + (SORTS.includes(state.sort) ? state.sort : "source"));
  $("#sort-drop").innerHTML = `<span class="drop plain"><button data-drop="sort">${t("sort.label")}: <b>${esc(sortName)}</b>${ICONS.caret}</button></span>`;
  document.querySelectorAll("#views [data-libview]").forEach((b) => b.setAttribute("aria-pressed", b.dataset.libview === state.libView));
  $("#size-wrap").hidden = state.libView !== "grid";
}

function openDrop(key, btn) {
  const r = btn.closest(".drop").getBoundingClientRect();
  const x = r.left, y = r.bottom + 8;
  const pick = (k, v) => () => { state[k] = v; saveFilters(); renderLibrary(); };
  let items = [];
  if (key === "store") {
    items = [{ label: t("all.stores"), check: !state.store, radio: true, run: pick("store", "") },
      ...availableStores().map((s) => ({ label: t("filter." + s), check: state.store === s, radio: true, count: passing({ store: s }).length, run: pick("store", s) }))];
  } else if (key === "genre") {
    items = [{ label: t("all.genres"), check: !state.genre, radio: true, run: pick("genre", "") },
      ...allGenres().map((g) => ({ label: g, check: state.genre === g, radio: true, count: passing({ genre: g }).length, run: pick("genre", g) }))];
  } else if (key === "collection") {
    items = [{ label: t("all.collections"), check: !state.collection, radio: true, run: pick("collection", 0) },
      ...state.collections.map((c) => ({ label: c.name, check: state.collection === c.id, radio: true, count: passing({ collection: c.id }).length, run: pick("collection", c.id) }))];
    if (!state.collections.length) items.push({ note: t("coll.none") });
    items.push({ sep: true }, { label: t("coll.new") + "…", icon: ICONS.plus, run: () => askCollectionName() });
    const c = state.collections.find((x) => x.id === state.collection);
    if (c) items.push({ label: t("coll.rename.this", { name: c.name }), run: () => askCollectionName(c) }, { label: t("coll.delete.this", { name: c.name }), bad: true, run: () => confirmDeleteCollection(c) });
  } else if (key === "sort") {
    items = SORTS.map((s) => ({ label: t("sort." + s), check: state.sort === s, radio: true, run: () => { state.sort = s; saveSettings({ sort: s }); renderLibrary(); } }));
  }
  openMenu(x, y, items);
}

function coverHtml(g) {
  const img = g.art.cover ? `<img src="${g.art.cover}" alt="" loading="lazy" decoding="async">` : "";
  const icon = g.art.icon ? `<span class="nc-icon" style="background-image:url('${g.art.icon}')"></span>` : "";
  const card = `<div class="namecard" style="--cor:${g.color || "#5b6270"}"><small>${esc(t("src." + g.source))}</small>${icon}${esc(g.name)}</div>`;
  const fav = g.favorite ? `<span class="fav">${ICONS.heartSolid}</span>` : "";
  const live = g.running ? `<span class="badge live" style="background:rgba(74,222,128,.18);color:var(--sucesso)">${t("playing")}</span>` : "";
  const score = state.sort === "score" && g.score ? `<span class="cover-score">${scoreHtml(g.score)}</span>` : "";
  return `<div class="cover">${card}${img}${fav}${live}${score}</div>`;
}

const LIST_COLS = [["az", "col.name"], ["source", "col.source"], ["played", "col.played"], ["recent", "col.last"], ["size", "col.size"], ["beat", "col.beat"], ["score", "col.score"]];

function renderLibrary() {
  renderFilters();
  const list = sorted(passing());
  const n = list.length;
  $("#lib-count").textContent = n === 1 ? t("game.count1") : t("games.count", { n });
  $("#search").placeholder = t("search");
  const grid = $("#grid"), rows = $("#list");
  grid.hidden = state.libView !== "grid";
  rows.hidden = state.libView !== "list";
  grid.style.setProperty("--capa", (state.settings.coverSize || 176) + "px");
  if (state.libView === "grid") {
    rows.innerHTML = "";
    grid.innerHTML = list.map((g) => `
    <button class="card" data-open="${esc(g.id)}" title="${esc(g.name)}">
      ${coverHtml(g)}
      <span class="card-name">${esc(g.name)}</span>
      <span class="card-sub">${esc(g.minutes ? fmtPlayed(g.minutes) : t("src." + g.source))}</span>
    </button>`).join("");
  } else {
    grid.innerHTML = "";
    const head = `<div class="lrow head">${["", ...LIST_COLS].map((c) => !c ? "<span></span>" : SORTS.includes(c[0]) || c[0] === "source" ? `<button data-sortcol="${c[0]}" aria-pressed="${state.sort === c[0]}">${t(c[1])}</button>` : `<span class="col">${t(c[1])}</span>`).join("")}</div>`;
    rows.innerHTML = n ? head + list.map((g) => {
      const thumb = g.art.cover
        ? `<span class="thumb"><img src="${g.art.cover}" alt="" loading="lazy" decoding="async"></span>`
        : `<span class="thumb" style="--cor:${g.color || "#5b6270"}">${esc(initials(g.name))}</span>`;
      const marks = (g.favorite ? `<span class="mark fav">${ICONS.heartSolid}</span>` : "") + (g.running ? `<span class="badge" style="background:rgba(74,222,128,.18);color:var(--sucesso)">${t("playing")}</span>` : "");
      return `<button class="lrow" data-open="${esc(g.id)}">${thumb}<span class="lname"><span>${esc(g.name)}</span>${marks}</span><span>${esc(sourceLabel(g))}</span><span class="num">${esc(g.minutes ? fmtPlayed(g.minutes) : "")}</span><span>${esc(g.lastPlayed ? fmtWhen(g.lastPlayed) : "")}</span><span class="num">${esc(fmtSize(g.sizeBytes))}</span><span class="num">${esc(beatText(g))}</span><span>${scoreHtml(g.score)}</span></button>`;
    }).join("") : "";
  }
  const empty = $("#lib-empty");
  empty.hidden = n > 0;
  empty.textContent = state.games.length ? t("lib.none.filter") : t("lib.none");
}

function saveFilters() {
  saveSettings({ show: state.show, store: state.store, genre: state.genre, collection: state.collection });
}

$("#f-show").addEventListener("click", (e) => {
  const b = e.target.closest("[data-show]");
  if (!b) return;
  state.show = b.dataset.show;
  saveFilters();
  renderLibrary();
});
for (const sel of ["#f-drops", "#sort-drop"]) {
  $(sel).addEventListener("click", (e) => {
    const x = e.target.closest("[data-clear]");
    if (x) {
      state[x.dataset.clear] = x.dataset.clear === "collection" ? 0 : "";
      saveFilters();
      renderLibrary();
      return;
    }
    const b = e.target.closest("[data-drop]");
    if (!b) return;
    // a second click on an open pill closes its menu
    if (!$("#menu").hidden && $("#menu").dataset.for === b.dataset.drop) { closeMenu(); return; }
    openDrop(b.dataset.drop, b);
    $("#menu").dataset.for = b.dataset.drop;
  });
}
$("#list").addEventListener("click", (e) => {
  const h = e.target.closest("[data-sortcol]");
  if (h) {
    state.sort = h.dataset.sortcol;
    saveSettings({ sort: state.sort });
    renderLibrary();
  }
});
$("#views").addEventListener("click", (e) => {
  const b = e.target.closest("[data-libview]");
  if (!b) return;
  state.libView = b.dataset.libview;
  saveSettings({ libraryView: state.libView });
  renderLibrary();
});
let sizeTimer;
$("#cover-size").addEventListener("input", (e) => {
  const v = Number(e.target.value);
  state.settings.coverSize = v;
  $("#grid").style.setProperty("--capa", v + "px");
  clearTimeout(sizeTimer);
  sizeTimer = setTimeout(() => { sizeTimer = null; saveSettings({ coverSize: v }); }, 300);
});
let searchTimer;
$("#search").addEventListener("input", (e) => {
  clearTimeout(searchTimer);
  searchTimer = setTimeout(() => { state.query = e.target.value; renderLibrary(); }, 60);
});
for (const sel of ["#grid", "#list"]) {
  $(sel).addEventListener("click", (e) => {
    const c = e.target.closest("[data-open]");
    if (!c) return;
    state.gameId = c.dataset.open;
    state.featured = c.dataset.open;
    show("game");
  });
  $(sel).addEventListener("contextmenu", (e) => {
    const c = e.target.closest("[data-open]");
    if (!c) return;
    e.preventDefault();
    openGameMenu(c.dataset.open, e.clientX, e.clientY, true);
  });
}

// ---------------------------------------------------------------- menu (right click, Collections button)

function openMenu(x, y, items) {
  const m = $("#menu");
  m.innerHTML = items.map((it, i) => {
    if (it.sep) return `<div class="msep"></div>`;
    if (it.title) return `<div class="mtitle">${esc(it.title)}</div>`;
    if (it.note) return `<div class="mnote">${esc(it.note)}</div>`;
    const lead = it.check !== undefined
      ? `<span class="mcheck ${it.radio ? "radio" : ""} ${it.check ? "on" : ""}">${it.check && !it.radio ? ICONS.check : ""}</span>`
      : it.icon ? `<span class="micon">${it.icon}</span>` : "";
    return `<button class="mitem ${it.bad ? "bad" : ""}" role="menuitem" data-i="${i}">${lead}<span class="mlabel">${esc(it.label)}</span>${it.count !== undefined ? `<span class="mcount">${it.count}</span>` : ""}</button>`;
  }).join("");
  m.hidden = false;
  m.dataset.for = "";
  m.onclick = (e) => {
    const b = e.target.closest("[data-i]");
    if (!b) return;
    const it = items[Number(b.dataset.i)];
    if (!it.keep) closeMenu();
    it.run();
  };
  // keep it inside the window
  const r = m.getBoundingClientRect();
  m.style.left = Math.max(8, Math.min(x, innerWidth - r.width - 8)) + "px";
  m.style.top = Math.max(8, Math.min(y, innerHeight - r.height - 8)) + "px";
}

function closeMenu() {
  $("#menu").hidden = true;
}
document.addEventListener("mousedown", (e) => { if (!$("#menu").hidden && !e.target.closest("#menu, [data-drop]")) closeMenu(); });
document.addEventListener("scroll", closeMenu, true);
addEventListener("blur", closeMenu);
// the page's own menu (Reload, Inspect) is not for this app
document.addEventListener("contextmenu", (e) => { if (!e.target.closest("input")) e.preventDefault(); });

function openGameMenu(id, x, y, full) {
  const g = state.byId.get(id);
  if (!g) return;
  const items = [];
  if (full) {
    items.push({ label: t("play"), icon: ICONS.play, run: () => act("play", id) });
    items.push({ label: g.favorite ? t("unfavorite") : t("favorite"), icon: ICONS.heart, run: () => act("fav", id) });
    items.push({ sep: true });
  }
  items.push({ title: t("row.collection") });
  for (const c of state.collections) {
    const on = g.collections.includes(c.id);
    items.push({ label: c.name, check: on, keep: true, run: async () => {
      await shelfCall("set_collection", { id: c.id, game: id, on: !on });
      openGameMenu(id, x, y, full);
    } });
  }
  items.push({ label: t("coll.new") + "…", icon: ICONS.plus, run: () => askCollectionName(null, id) });
  items.push({ sep: true });
  if (isHandAdded(g)) items.push({ label: t("edit") + "…", icon: ICONS.pencil, run: () => openManual(id) });
  else items.push({ label: t("art.edit") + "…", icon: ICONS.pencil, run: () => openArt(id) });
  items.push({ label: g.hidden ? t("menu.unhide") : t("menu.hide"), icon: g.hidden ? ICONS.eye : ICONS.eyeOff, run: () => setHidden(id, !g.hidden) });
  openMenu(x, y, items);
}

async function setHidden(id, on) {
  try {
    const v = await invoke("set_hidden", { id, on });
    updateGame(v);
    if (on && state.featured === id) state.featured = null;
    toast(t(on ? "hidden.toast" : "shown.toast", { name: v.name }));
    refreshVisible();
  } catch (e) { toast(t("error", { e }), true); }
}

// collection calls answer with every collection and game again
async function shelfCall(cmd, args) {
  try {
    const r = await invoke(cmd, args);
    state.collections = r.collections;
    setGames(r.games);
    refreshVisible();
    return r;
  } catch (e) {
    const s = String(e);
    toast(s === "exists" ? t("coll.exists") : s === "empty name" ? t("coll.empty") : t("error", { e }), true);
    return null;
  }
}

// a small sheet with one field: new collection (optionally with a game in it) or a new name for one
function askCollectionName(coll = null, gameId = null) {
  const wrap = $("#sheet"), sheet = $("#sheet .sheet");
  wrap.hidden = false;
  sheet.classList.add("small");
  sheet.innerHTML = `
    <div class="sheet-head"><h2>${coll ? t("coll.rename.title", { name: coll.name }) : t("coll.new")}</h2></div>
    <form class="field" id="coll-form">
      <input id="coll-name" maxlength="60" autocomplete="off" spellcheck="false" placeholder="${t("coll.placeholder")}" value="${coll ? esc(coll.name) : ""}">
      <button class="pill primary small" type="submit">${coll ? t("save") : t("coll.create")}</button>
      <button class="pill ghost small" type="button" id="sheet-close">${t("cancel")}</button>
    </form>`;
  const input = $("#coll-name");
  input.focus();
  input.select();
  $("#sheet-close").onclick = closeSheet;
  $("#coll-form").onsubmit = async (e) => {
    e.preventDefault();
    const name = input.value.trim();
    if (!name) { toast(t("coll.empty"), true); return; }
    const r = coll
      ? await shelfCall("rename_collection", { id: coll.id, name })
      : await shelfCall("create_collection", { name, game: gameId });
    if (r) {
      closeSheet();
      if (!coll && gameId) toast(t("coll.added", { name: state.byId.get(gameId)?.name || "", coll: name }));
    }
  };
}

function confirmDeleteCollection(c) {
  const wrap = $("#sheet"), sheet = $("#sheet .sheet");
  wrap.hidden = false;
  sheet.classList.add("small");
  sheet.innerHTML = `
    <div class="sheet-head"><h2>${t("coll.delete")}</h2></div>
    <p class="status">${esc(t("coll.delete.confirm", { name: c.name }))}</p>
    <div class="actions" style="margin-top:var(--e4)"><button class="pill primary small danger" id="coll-del">${t("delete")}</button><button class="pill ghost small" id="sheet-close">${t("cancel")}</button></div>`;
  $("#sheet-close").onclick = closeSheet;
  $("#coll-del").onclick = async () => { if (await shelfCall("delete_collection", { id: c.id })) closeSheet(); };
}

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
      <div class="row"><div class="lbl"><b>${t("set.closeOnPlay")}</b><span>${t("set.closeOnPlay.sub")}</span></div>${sw(s.closeOnPlay !== false, "closeOnPlay")}</div>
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

function toast(text, bad, ms = 3200) {
  const el = document.createElement("div");
  el.className = "toast" + (bad ? " bad" : "") + (text.length > 70 ? " long" : "");
  el.textContent = text;
  $("#toasts").appendChild(el);
  setTimeout(() => el.remove(), ms);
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
    if (!$("#menu").hidden) closeMenu();
    else if (!$("#sheet").hidden) closeSheet();
    else if (state.view === "game") show(state.prevView || "library");
    else if (state.view === "settings") show(state.prevView || "home");
    return;
  }
  const typing = e.target.tagName === "INPUT";
  if (!$("#sheet").hidden) return;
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
  state.collections = b.collections;
  state.settings = b.settings;
  state.version = b.version;
  state.hasCartucho = b.hasCartucho;
  state.hasKey = b.hasKey;
  state.dataDir = b.dataDir;
  state.test = b.test;
  state.testGame = b.testGame;
  // 1.1 kept one filter; it moves to its row once
  const old = b.settings.filter;
  if (old && old !== "all") {
    if (STORES.includes(old)) b.settings.store = old;
    if (old === "favorites") b.settings.show = "favorites";
    saveSettings({ filter: "all", store: b.settings.store, show: b.settings.show });
  }
  state.show = SHOWS.includes(b.settings.show) ? b.settings.show : "all";
  state.store = b.settings.store || "";
  state.genre = b.settings.genre || "";
  state.collection = b.settings.collection || 0;
  state.libView = b.settings.libraryView === "list" ? "list" : "grid";
  $("#cover-size").value = b.settings.coverSize || 176;
  state.sort = [...SORTS, "source"].includes(b.settings.sort) ? b.settings.sort : "recent";
  setLanguage(b.settings.language);
  applyStaticTexts();
  $("#usage").hidden = !b.settings.showUsage;

  await T.event.listen("games", (ev) => { setGames(ev.payload); refreshVisible(); });
  await T.event.listen("game", (ev) => { updateGame(ev.payload); refreshVisible(); });
  await T.event.listen("bar", (ev) => applyBar(ev.payload));
  await T.event.listen("bar-open", (ev) => {
    feature(ev.payload);
    if (state.view !== "home") show("home");
  });
  await T.event.listen("closing", async () => {
    // the game is up: what still waits to be saved goes now, then the program ends the process
    if (sizeTimer) {
      clearTimeout(sizeTimer);
      sizeTimer = null;
      await saveSettings({ coverSize: state.settings.coverSize });
    }
    invoke("close_app");
  });
  await T.event.listen("launch-timeout", (ev) => {
    const g = state.byId.get(ev.payload.id);
    toast(t("launch.timeout", { name: g ? g.name : "", time: waitText(ev.payload.secs) }), true, 20000);
  });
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
