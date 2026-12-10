// Hidden test runs (only when the app was started with --shots or --bench). The window is off every monitor; this
// script walks through the screens, asks the app for photos, measures frame rate and closes the app.
"use strict";

window.runTest = async function (mode) {
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const frames = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  // waits until every picture on screen finished loading and was decoded (covers fade in once loaded)
  async function imagesSettled(limit = 15000) {
    const end = performance.now() + limit;
    while (performance.now() < end) {
      const imgs = [...document.querySelectorAll("main img, .sheet img")].filter((i) => {
        const r = i.getBoundingClientRect();
        return r.width > 0 && r.bottom > 0 && r.top < innerHeight;
      });
      const pending = imgs.filter((i) => !i.complete || (i.closest(".cover") && !i.classList.contains("ok")));
      if (!pending.length) break;
      await sleep(100);
    }
    await sleep(350); // transitions end
    await frames();
  }
  const report = { mode, readyMs: window.__readyMs, games: state.games.length, gamesAtStart: (window.state && window.state.games.length) || null, shots: [], errors: [] };
  const shot = async (name) => {
    await imagesSettled();
    try { report.shots.push(await invoke("shot", { name })); } catch (e) { report.errors.push(name + ": " + e); }
  };

  try {
    if (mode === "shots") {
      const withArt = recentGames().find((g) => g.art.hero && g.art.logo) || state.games.find((g) => g.art.hero) || pickFeatured();
      if (withArt) feature(withArt.id);
      show("home");
      await shot("1-home");
      if (withArt) { state.gameId = withArt.id; show("game"); await sleep(1200); await shot("2-game"); }
      if (withArt) { openBackgrounds(withArt.id); await sleep(1500); await shot("3-game-backgrounds"); closeSheet(); }
      show("library");
      for (const f of FILTERS) {
        if (!document.querySelector(`[data-filter="${f}"]`)) { report.errors.push("filter not shown: " + f); continue; }
        state.filter = f;
        renderLibrary();
        document.getElementById("library").scrollTop = 0;
        await shot("4-library-" + f);
        if (f === "all") {
          const imgs = [...document.querySelectorAll(".cover img")];
          report.coverImgs = { total: imgs.length, ok: imgs.filter((i) => i.classList.contains("ok")).length, complete: imgs.filter((i) => i.complete).length, decoded: imgs.filter((i) => i.naturalWidth > 0).length, first: imgs[0] && imgs[0].src };
        }
      }
      show("settings");
      await shot("5-settings");
      // the "Outros" game page shows the executable chooser
      const other = state.games.find((g) => g.source === "other");
      if (other) { state.gameId = other.id; show("game"); await sleep(800); await shot("6-game-other"); }
      const noArt = state.games.find((g) => !g.art.cover);
      report.noCover = state.games.filter((g) => !g.art.cover).map((g) => g.source);
      if (noArt) report.example = noArt.source;
    } else if (mode === "bench") {
      const total = Number(new URLSearchParams(location.search).get("s")) || 12;
      const measure = async (label, seconds, step) => {
        const deltas = [];
        let last = performance.now();
        const end = last + seconds * 1000;
        await new Promise((done) => {
          const tick = (now) => {
            deltas.push(now - last);
            last = now;
            step && step(now);
            if (now < end) requestAnimationFrame(tick); else done();
          };
          requestAnimationFrame(tick);
        });
        deltas.shift();
        const sorted = deltas.slice().sort((a, b) => a - b);
        const med = sorted[Math.floor(sorted.length / 2)];
        const p99 = sorted[Math.floor(sorted.length * 0.99)];
        report[label] = { frames: deltas.length, medianFps: +(1000 / med).toFixed(1), low1Fps: +(1000 / p99).toFixed(1), worstMs: +sorted[sorted.length - 1].toFixed(1) };
      };
      const ids = recentGames().filter((g) => g.art.hero).slice(0, 8).map((g) => g.id);
      show("home");
      await sleep(500);
      let k = 0, next = 0;
      await measure("home", total / 2, (now) => { if (now > next && ids.length) { feature(ids[k++ % ids.length]); next = now + 900; } });
      show("library");
      state.filter = "all";
      renderLibrary();
      const lib = document.getElementById("library");
      await sleep(800);
      let dir = 1;
      await measure("library", total / 2, () => {
        lib.scrollTop += 24 * dir;
        if (lib.scrollTop + lib.clientHeight >= lib.scrollHeight - 2) dir = -1;
        if (lib.scrollTop <= 0) dir = 1;
      });
    }
  } catch (e) {
    report.errors.push(String(e && e.stack || e));
  }
  report.size = [innerWidth, innerHeight, devicePixelRatio];
  await invoke("test_done", { report });
};
