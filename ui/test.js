// Hidden test runs (only when the app was started with --shots, --bench or --play-test). The window is off every monitor; this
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
      // the island over the bar (what the app sends at 125%: pill 36 css px tall, centered 26 px from the top)
      applyBar({ docked: true, center: 26, height: 36 });
      await sleep(400);
      await shot("1-home-ilha");
      applyBar({ docked: false });
      await sleep(400);
      if (withArt) { state.gameId = withArt.id; show("game"); await sleep(1200); await shot("2-game"); }
      if (withArt) { openBackgrounds(withArt.id); await sleep(1500); await shot("3-game-backgrounds"); closeSheet(); }
      show("library");
      const lib = document.getElementById("library");
      const libShot = async (name, set) => {
        Object.assign(state, { show: "all", store: "", genre: "", collection: 0, libView: "grid" }, set);
        renderLibrary();
        lib.scrollTop = 0;
        await shot("4-library-" + name);
      };
      await libShot("all", {});
      {
        const imgs = [...document.querySelectorAll(".cover img")];
        report.coverImgs = { total: imgs.length, ok: imgs.filter((i) => i.classList.contains("ok")).length, complete: imgs.filter((i) => i.complete).length, decoded: imgs.filter((i) => i.naturalWidth > 0).length, first: imgs[0] && imgs[0].src };
      }
      for (const st of availableStores()) await libShot(st, { store: st });
      for (const sh of ["favorites", "never", "over10"]) await libShot(sh, { show: sh });
      report.genres = allGenres();
      if (report.genres.length) await libShot("genre", { genre: report.genres[0] });
      if (report.genres.length) {
        await libShot("genre-store", { genre: report.genres[0], store: "steam", show: "over10" });
        openDrop("genre", document.querySelector('[data-drop="genre"]'));
        await shot("4-library-genre-menu");
        closeMenu();
      }
      // a narrower window (about 2000 px wide), where the bar has to wrap
      document.documentElement.style.zoom = "1.72";
      await libShot("narrow", {});
      document.documentElement.style.zoom = "";
      await libShot("list", { libView: "list" });
      // hours to beat and critics' score (invented in the test data folder; the worker never runs in tests)
      {
        const prevSort = state.sort;
        await libShot("score", { sort: "score" });
        report.scoreBadges = document.querySelectorAll(".cover .cover-score").length;
        await libShot("score-list", { sort: "score", libView: "list" });
        const order = sorted(passing()).map((g) => g.score || 0);
        report.scoreOrder = { scored: order.filter(Boolean).length, descending: order.every((v, i) => !i || v <= order[i - 1]), first: order.slice(0, 5) };
        report.listCells = document.querySelectorAll("#list .lrow:not(.head) .score").length;
        state.sort = prevSort;
        const rated = state.games.find((x) => x.beat && x.beat.main && x.score && x.art.hero) || withArt;
        if (rated) {
          const g = state.byId.get(rated.id);
          report.gameRatings = { score: g.score || null, beat: g.beat || null };
          state.gameId = rated.id; show("game"); await sleep(1200); await shot("2-game-ratings");
          report.gameRatingRows = document.querySelectorAll(".stats .score, .stats .beat").length;
          feature(rated.id); show("home"); await sleep(800); await shot("1-home-ratings");
          report.homeFacts = [...document.querySelectorAll(".feature .fact span:last-child")].map((x) => x.textContent);
          report.homeScoreColor = getComputedStyle(document.querySelector(".feature .fact .score") || document.body).color;
          show("library");
        }
      }
      state.settings.coverSize = 264;
      await libShot("big-covers", {});
      state.settings.coverSize = 176;
      // a throwaway collection with three games, shown and then deleted (test data folder only)
      const three = state.games.filter((g) => g.art.cover).slice(0, 3).map((g) => g.id);
      const made = await invoke("create_collection", { name: "Teste " + Date.now(), game: three[0] });
      for (const id of three.slice(1)) await invoke("set_collection", { id: made.created, game: id, on: true });
      const r = await invoke("set_collection", { id: made.created, game: three[0], on: true });
      state.collections = r.collections; setGames(r.games);
      await libShot("collection", { collection: made.created });
      const first = document.querySelector("#grid .card");
      if (first) {
        const rc = first.getBoundingClientRect();
        openGameMenu(first.dataset.open, rc.left + rc.width / 2, rc.top + 80, true);
        await shot("7-menu");
        closeMenu();
      }
      askCollectionName();
      await shot("8-new-collection");
      closeSheet();
      const back = await invoke("delete_collection", { id: made.created });
      state.collections = back.collections; setGames(back.games);
      report.collectionsLeft = back.collections.length;
      show("settings");
      await shot("5-settings");
      // the "Outros" game page shows the executable chooser
      const other = state.games.find((g) => g.source === "other");
      if (other) { state.gameId = other.id; show("game"); await sleep(800); await shot("6-game-other"); }
      // a game added by hand, with an invented program and invented pictures in the test data folder (never run)
      openManual();
      await sleep(300);
      await shot("9-add-empty");
      for (const k of ["exe", "cover", "hero", "logo", "icon"]) manualPicked(k, await invoke("test_pick", { kind: k }));
      await shot("9-add-filled");
      await saveManual();
      await sleep(1200);
      const mine = state.games.find((g) => g.source === "manual");
      report.manual = mine ? { name: mine.name, art: Object.fromEntries(Object.entries(mine.art).map(([k, v]) => [k, !!v])), color: mine.color } : null;
      if (mine) {
        await shot("9-manual-game");
        feature(mine.id);
        show("home");
        await shot("9-manual-home");
        show("library");
        await libShot("manual", { store: "manual" });
        await openManual(mine.id);
        await shot("9-manual-edit");
        // drop the logo and the icon (the icon then comes from the program), and give it arguments
        for (const k of ["logo", "icon"]) { manualForm.art[k] = ""; manualForm.preview[k] = null; }
        manualForm.name = "Caverna Renomeada";
        manualForm.args = '-windowed -path "X:\\Meus Saves"';
        await saveManual();
        for (let i = 0; i < 40 && !state.byId.get(mine.id).art.icon; i++) await sleep(100);
        const after = state.byId.get(mine.id);
        const info = await invoke("manual_game", { id: mine.id });
        report.manualEdited = { name: after.name, logo: !!after.art.logo, cover: !!after.art.cover, icon: !!after.art.icon, ownIcon: !!info.art.icon, args: info.args };
        await openManual(mine.id);
        await shot("9-manual-edit2");
        confirmRemoveManual(mine.id);
        await shot("9-manual-remove");
        document.getElementById("manual-del").click();
        await sleep(1200);
        report.manualLeft = state.games.filter((g) => g.source === "manual").length;
      }
      // own pictures on a store game, then taken off again (the store's come back)
      const store = state.games.find((g) => g.source === "steam" && g.art.cover);
      if (store) {
        await openArt(store.id);
        await shot("9-art-empty");
        for (const k of ["cover", "hero"]) manualPicked(k, await invoke("test_pick", { kind: k }));
        await shot("9-art-filled");
        await saveManual();
        await sleep(600);
        const own = await invoke("game_art", { id: store.id });
        report.storeArt = { name: store.name, cover: !!own.cover, hero: !!own.hero, logo: !!own.logo };
        state.gameId = store.id;
        show("game");
        await sleep(800);
        await shot("9-art-game");
        await openArt(store.id);
        for (const k of ["cover", "hero"]) { manualForm.art[k] = ""; manualForm.preview[k] = null; }
        await saveManual();
        await sleep(300);
        const left = await invoke("game_art", { id: store.id });
        report.storeArtLeft = Object.values(left).filter(Boolean).length;
        report.storeCoverBack = !!state.byId.get(store.id).art.cover;
      }
      const noArt = state.games.find((g) => !g.art.cover);
      report.noCover = state.games.filter((g) => !g.art.cover).map((g) => g.source);
      if (noArt) report.example = noArt.source;
    } else if (mode === "play") {
      // the Play test (--play-test <id>): presses Play like the button. When the window closes by itself the app writes
      // closed.json and this never goes on; here is what happens when it stays: a launch that fails, one that never
      // shows up, or the setting turned off.
      const id = state.testGame;
      report.game = id;
      report.closeOnPlay = state.settings.closeOnPlay;
      // a setting changed just before (the cover size waits 300 ms to be saved): it must be on disk after closing
      const slider = document.getElementById("cover-size");
      slider.value = 200;
      slider.dispatchEvent(new Event("input"));
      if (state.byId.has(id)) { state.gameId = id; show("game"); await sleep(600); }
      let timedOut = null;
      await T.event.listen("launch-timeout", (ev) => { timedOut = ev.payload; });
      const r = await playGame(id);
      report.play = r;
      if (!r.ok) {
        await sleep(3000);
        report.toasts = [...document.querySelectorAll(".toast")].map((e) => e.textContent);
        await shot("play-failed");
        report.result = "failed";
      } else if (r.closing) {
        while (!timedOut) await sleep(200);
        await sleep(2500);
        report.toasts = [...document.querySelectorAll(".toast")].map((e) => e.textContent);
        await shot("play-timeout");
        report.result = "timeout";
      } else {
        const until = performance.now() + 30000;
        while (performance.now() < until && !(state.byId.get(id) || {}).running) await sleep(200);
        report.sawRunning = !!(state.byId.get(id) || {}).running;
        await sleep(4000);
        await shot("play-stayed");
        report.result = "stayed";
      }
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
      Object.assign(state, { show: "all", store: "", genre: "", collection: 0, libView: "grid" });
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
