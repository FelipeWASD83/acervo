//! The game page: the background on top (it scrolls with the page), back button, title and every button; below,
//! the description and the facts, and for games outside the stores the choice of program.

use crate::app::{source_label, spawn, App, Hit, Region, View, A, BARRA};
use crate::fmt;
use crate::gfx::{pal, Block, Grad, Icon, Ink, Layer, R, T};
use crate::home::{actions, flow, ink, logo_box, title_style, Stage};
use crate::i18n::t;
use crate::images::Key;
use crate::widgets;
use serde_json::Value;
use tauri::Manager;

#[derive(Default)]
pub struct GamePage {
    pub stage: Stage,
    layer: Option<Layer>,
    feature: Option<Block>,
    back: Option<Block>,
    body: Option<Block>,
    pub logo_key: Option<Key>,
    pub id: Option<String>,
    /// the description, once it arrived (None while it loads)
    pub about: Option<Option<String>>,
    about_token: u64,
    /// for games outside the stores: the programs in the folder (path, name, chosen)
    pub exes: Option<Vec<(String, String, bool)>>,
    pub height: f32,
}

impl GamePage {
    pub fn clear(&mut self) {
        let token = self.about_token;
        *self = GamePage::default();
        self.about_token = token + 1;
    }
}

/// The game page's shade (app.css .g-hero .shade).
fn game_shade(h: f32) -> Vec<Grad> {
    vec![
        Grad::Linear { a: (0.0, 1.0), b: (0.0, 0.0), stops: vec![(0.0, pal::FUNDO), (0.4, ink(0.4)), (0.65, ink(0.0))] },
        Grad::Linear { a: (0.0, 0.0), b: (1.0, 0.0), stops: vec![(0.0, ink(0.85)), (0.5, ink(0.25)), (0.75, ink(0.0))] },
        Grad::Linear { a: (0.0, 0.0), b: (0.0, 1.0), stops: vec![(0.0, ink(0.6)), (150.0 / h.max(150.0), ink(0.0))] },
    ]
}

impl App {
    fn hero_h(&self) -> f32 {
        (self.h * 0.62).clamp(420.0, 820.0)
    }

    /// The page's renderGame(): everything again, the description asked for anew.
    pub fn render_game(&mut self) {
        let Some(id) = self.game_id.clone() else { return self.show(View::Library, false) };
        if self.game(&id).is_none() {
            return self.show(View::Library, false);
        }
        if self.gp.id.as_deref() != Some(id.as_str()) {
            self.gp.about = None;
            self.gp.exes = None;
            self.scroll = Default::default();
        }
        self.gp.id = Some(id.clone());
        self.gp.about_token += 1;
        let token = self.gp.about_token;
        self.gp.about = None;
        let h = self.handle.clone();
        let id2 = id.clone();
        spawn(
            move || crate::commands::details(h.state(), id2).ok().and_then(|d| serde_json::to_value(d).ok()),
            move |a, d| {
                if a.gp.about_token != token || a.view != View::Game {
                    return;
                }
                let text = d.and_then(|v| v.get("description").and_then(Value::as_str).map(str::to_string));
                a.gp.about = Some(text);
                a.paint_game_body();
            },
        );
        self.load_exes(&id);
        self.render_game_keep();
    }

    fn load_exes(&mut self, id: &str) {
        if self.game(id).is_none_or(|g| g.source != "other") {
            self.gp.exes = None;
            return;
        }
        let h = self.handle.clone();
        let id2 = id.to_string();
        spawn(
            move || crate::commands::exe_options(h.state(), id2).ok().and_then(|v| serde_json::to_value(v).ok()),
            |a, v| {
                let list = v
                    .and_then(|v| v.as_array().cloned())
                    .unwrap_or_default()
                    .into_iter()
                    .map(|o| {
                        let s = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or("").to_string();
                        (s("path"), s("name"), o.get("chosen").and_then(Value::as_bool).unwrap_or(false))
                    })
                    .collect();
                a.gp.exes = Some(list);
                if a.view == View::Game {
                    a.paint_game_body();
                }
            },
        );
    }

    /// New data for the page on view, keeping the description.
    pub fn render_game_keep(&mut self) {
        let Some(id) = self.gp.id.clone() else { return };
        let Some(game) = self.game(&id).cloned() else { return self.show(View::Library, false) };
        self.set_accent(game.color.as_deref());
        if self.gp.layer.is_none() {
            self.gp.layer = Some(Layer::new(&self.g, &self.l_page.0));
        }
        let parent = self.gp.layer.as_ref().unwrap().0.clone();
        let hh = self.hero_h();
        let src = game.art.hero.clone().or_else(|| game.art.cover.clone());
        self.gp.stage.set(&self.g, &mut self.images, &parent, src.as_deref(), self.w, hh, false);
        self.gp.stage.shade(&self.g, "game".into(), game_shade(hh));
        self.paint_game();
        self.ready_now();
    }

    pub fn paint_game(&mut self) {
        self.paint_game_hero();
        self.paint_game_body();
    }

    fn paint_game_hero(&mut self) {
        let Some(id) = self.gp.id.clone() else { return };
        let Some(game) = self.game(&id).cloned() else { return };
        let Some(parent) = self.gp.layer.as_ref().map(|l| l.0.clone()) else { return };
        let (w, hh) = (self.w, self.hero_h());
        let esq = self.esq();
        let maxw = (w * 0.72).min(1200.0);
        let sc = self.g.scale();
        let (lw, lh) = logo_box(w);
        let logo_key = game.art.logo.as_ref().map(|s| Key::new(s, (lw * sc) as u32, (lh * sc) as u32, false, 1.0));
        let logo_px = logo_key.as_ref().and_then(|k| self.images.get(k));
        let logo_failed = logo_key.as_ref().is_some_and(|k| self.images.failed(k));
        self.gp.logo_key = logo_key.clone();
        let ts = title_style(w);
        let (title_h, use_logo) = match (&logo_px, logo_key.is_some() && !logo_failed) {
            (Some(px), _) => (px.h as f32 / sc, true),
            (None, true) => (0.0, true),
            _ => (self.g.measure(&game.name, &ts, maxw).1, false),
        };
        let acts = actions(&game, false);
        let (alay, ah) = flow(&self.g, &acts, maxw);
        let total = if title_h > 0.0 { title_h + 24.0 } else { 0.0 } + ah;
        const PAD: f32 = 48.0;
        let top = hh - 48.0 - total;
        let r = R::new(esq - PAD, top - PAD, maxw + 2.0 * PAD, total + 2.0 * PAD);
        let ay = PAD + if title_h > 0.0 { title_h + 24.0 } else { 0.0 };
        let mut hits = Vec::new();
        for (ar, a) in alay.iter().zip(&acts) {
            if !a.disabled {
                hits.push(Hit { r: ar.moved(r.x + PAD, r.y + ay), a: a.a.clone() });
            }
        }
        let hov = self.hover.clone();
        let (arte, no_arte) = (self.arte, self.no_arte);
        let name = game.name.clone();
        let g = &self.g;
        let blk = self.gp.feature.get_or_insert_with(|| Block::new(g, &parent));
        blk.paint(g, r, |p| {
            if use_logo {
                if let Some(px) = &logo_px {
                    let lr = R::new(PAD, PAD, px.w as f32 / sc, px.h as f32 / sc);
                    p.image_shadow(px, lr, 24.0, 4.0, 0.5);
                    p.image(px, lr, 0.0, 1.0);
                }
            } else {
                p.text(&name, &ts, R::new(PAD, PAD, maxw, title_h + 4.0));
            }
            for (ar, a) in alay.iter().zip(&acts) {
                widgets::pill(p, ar.moved(PAD, ay), &a.pill(), hov.as_ref() == Some(&a.a), arte, no_arte);
            }
        });
        // back button
        let bt = T::new(13.0, 400.0, pal::TEXTO_2);
        let label = t("back");
        let bw = (12.0 + 16.0 + 4.0 + g.text_w(&label, &bt) + 16.0 + 2.0).ceil();
        let br = R::new(esq - 12.0, BARRA + 16.0, bw, 34.0);
        let on = hov.as_ref() == Some(&A::Back);
        let back = self.gp.back.get_or_insert_with(|| Block::new(g, &parent));
        back.paint(g, br, |p| {
            let rr = R::new(0.0, 0.0, br.w, br.h);
            p.rrect(rr, 17.0, ink(if on { 0.7 } else { 0.4 }));
            p.stroke(rr, 17.0, pal::BORDA, 1.0);
            let c = if on { pal::TEXTO } else { pal::TEXTO_2 };
            p.icon(Icon::Back, R::new(12.0, 9.0, 16.0, 16.0), Ink::Stroke(c, 1.8));
            p.text(&label, &bt.clone().color(c), R::new(32.0, 0.0, br.w - 32.0, 34.0));
        });
        hits.push(Hit { r: br, a: A::Back });
        self.set_hits("game-hero", Region::Page, true, None, hits);
    }

    pub fn paint_game_body(&mut self) {
        let Some(id) = self.gp.id.clone() else { return };
        let Some(game) = self.game(&id).cloned() else { return };
        let Some(parent) = self.gp.layer.as_ref().map(|l| l.0.clone()) else { return };
        let (w, hh) = (self.w, self.hero_h());
        let esq = self.esq();
        let lado = self.lado();
        let inner = (w - esq - lado).min(2000.0 - esq - lado);
        let one = w <= 1280.0;
        let (c1w, c2w, gap) = if one {
            (inner, inner, 32.0)
        } else {
            let free = inner - 64.0;
            let c2 = (free / 2.5).max(320.0);
            (free - c2, c2, 64.0)
        };
        let g = &self.g;
        let h2 = T::new(12.0, 550.0, pal::TEXTO_3).spacing(0.02);
        // column 1: about
        let about_t = T::new(16.0, 400.0, pal::TEXTO_2).wrap(16.0 * 1.65);
        let ch = g.text_w("0", &T::new(16.0, 400.0, pal::TEXTO));
        let aw = c1w.min(68.0 * ch);
        let (about, muted) = match &self.gp.about {
            None => (t("loading.about"), true),
            Some(Some(d)) => (d.clone(), false),
            Some(None) => (t("no.about"), true),
        };
        let about_t = if muted { about_t.color(pal::TEXTO_4) } else { about_t };
        let (_, about_h) = g.measure(&about, &about_t, aw);
        let col1_h = 18.0 + 12.0 + about_h;
        // column 2: the facts
        let base = T::new(15.0, 400.0, pal::TEXTO).tnum();
        let dt = T::new(15.0, 400.0, pal::TEXTO_3);
        enum Dd {
            Text(String),
            Beat(Vec<(String, String)>),
            Score(u8),
            Path(String),
        }
        let mut rows: Vec<(String, Dd)> = vec![(t("time.played"), Dd::Text(fmt::played(game.minutes))), (t("last.played"), Dd::Text(fmt::when(game.last_played)))];
        if let Some(f) = &game.fps {
            let mut parts = vec![(format!("{:.0} fps", f.avg), t("fps.avg")), (format!("{:.0} fps", f.low1), t("fps.low"))];
            if f.sessions > 1 {
                parts.push((format!("{:.0} fps", f.last), t("fps.last")));
            }
            rows.push((t("fps"), Dd::Beat(parts)));
        }
        if let Some(b) = game.size_bytes.filter(|b| *b > 0) {
            rows.push((t("size"), Dd::Text(fmt::size(Some(b)))));
        }
        if let Some(b) = &game.beat {
            let parts: Vec<(String, String)> = [("main", b.main), ("plus", b.plus), ("all", b.all)].into_iter().filter(|(_, v)| *v > 0).map(|(k, v)| (fmt::played(v as i64), t(&format!("beat.{k}")))).collect();
            rows.push((t("beat"), Dd::Beat(parts)));
        }
        if let Some(s) = game.score.filter(|s| *s > 0) {
            rows.push(("Metacritic".into(), Dd::Score(s)));
        }
        rows.push((t("source"), Dd::Text(source_label(&game))));
        if let Some(d) = &game.install_dir {
            rows.push((t("folder"), Dd::Path(d.clone())));
        }
        let dtw = rows.iter().map(|(k, _)| g.text_w(k, &dt)).fold(0.0f32, f32::max).ceil();
        let ddw = (c2w - dtw - 24.0).max(60.0);
        let path_t = T::new(13.0, 400.0, pal::TEXTO_2).wrap(19.5);
        let mut lay = Vec::new();
        let mut y = 0.0;
        for (_, dd) in &rows {
            let h = match dd {
                Dd::Text(_) => 22.5,
                Dd::Beat(p) => p.len() as f32 * 22.5 + (p.len().max(1) - 1) as f32 * 2.0,
                Dd::Score(_) => 26.0,
                Dd::Path(s) => g.measure(&char_wrap(s), &path_t, ddw).1.max(19.5),
            };
            lay.push((y, h));
            y += h + 12.0;
        }
        let mut col2_h = y - 12.0;
        let note = if game.beat.is_some() || game.score.is_some() {
            Some(t(if game.beat.is_some() && game.score.is_some() { "ratings.from" } else if game.beat.is_some() { "ratings.from.hltb" } else { "ratings.from.mc" }))
        } else {
            None
        };
        let note_t = T::new(12.0, 400.0, pal::TEXTO_4).wrap(18.0);
        let note_h = note.as_ref().map(|n| g.measure(n, &note_t, c2w).1).unwrap_or(0.0);
        if note.is_some() {
            col2_h += 8.0 + note_h;
        }
        let exe_t = T::new(13.0, 400.0, pal::TEXTO_2).wrap(19.5);
        let exe_y = col2_h + 24.0;
        let mut exe_rows = Vec::new();
        let mut guessed = None;
        if let Some(exes) = &self.gp.exes {
            let mut yy = exe_y + 18.0 + 12.0;
            for (path, name, chosen) in exes.iter().map(|(p, n, c)| (Some(p.clone()), char_wrap(n), *c)).chain(std::iter::once((None, t("exe.other"), false))) {
                let th = g.measure(&name, &exe_t, c2w - 24.0).1.max(19.5);
                exe_rows.push((R::new(0.0, yy, c2w, th + 16.0), path, name, chosen));
                yy += th + 16.0 + 4.0;
            }
            col2_h = yy - 4.0;
            if game.exe_guessed && game.exe.is_none() {
                let gt = t("exe.guessed");
                let gh = g.measure(&gt, &note_t, c2w).1;
                guessed = Some((col2_h + 8.0, gt));
                col2_h += 8.0 + gh;
            }
        }
        let body_h = 32.0 + if one { col1_h + gap + col2_h } else { col1_h.max(col2_h) } + 64.0;
        let (c2x, c2y) = if one { (0.0, col1_h + gap) } else { (c1w + gap, 0.0) };
        let r = R::new(esq, hh, inner.max(1.0), body_h);
        let hov = self.hover.clone();
        let mut hits = Vec::new();
        let ox = 0.0;
        let oy = 32.0;
        for (i, (_, dd)) in rows.iter().enumerate() {
            if let Dd::Path(_) = dd {
                let (yy, h) = lay[i];
                hits.push(Hit { r: R::new(r.x + c2x + dtw + 24.0, r.y + oy + c2y + yy, ddw, h), a: A::OpenInstall(id.clone()) });
            }
        }
        for (er, path, _, _) in &exe_rows {
            let a = match path {
                Some(p) => A::Exe(Some(p.clone())),
                None => A::ExeOther,
            };
            hits.push(Hit { r: er.moved(r.x + c2x, r.y + oy + c2y), a });
        }
        let blk = self.gp.body.get_or_insert_with(|| Block::new(g, &parent));
        let rows_ref = &rows;
        blk.paint(g, r, |p| {
            p.text(&t("about"), &h2, R::new(ox, oy, c1w, 18.0));
            p.text(&about, &about_t, R::new(ox, oy + 30.0, aw, about_h + 4.0));
            let bx = ox + c2x;
            let by = oy + c2y;
            for (i, (k, dd)) in rows_ref.iter().enumerate() {
                let (yy, h) = lay[i];
                p.text(k, &dt, R::new(bx, by + yy, dtw + 2.0, 22.5));
                let dx = bx + dtw + 24.0;
                match dd {
                    Dd::Text(s) => p.text(s, &base, R::new(dx, by + yy, ddw, 22.5)),
                    Dd::Score(s) => {
                        widgets::score(p, dx, by + yy, *s, false);
                    }
                    Dd::Beat(parts) => {
                        let mut y2 = by + yy;
                        for (v, l) in parts {
                            let bt = T::new(15.0, 550.0, pal::TEXTO).tnum();
                            let vw = p.g.text_w(v, &bt);
                            p.text(v, &bt, R::new(dx, y2, vw + 2.0, 22.5));
                            p.text(&format!(" {l}"), &T::new(15.0, 400.0, pal::TEXTO_3), R::new(dx + vw, y2, ddw - vw, 22.5));
                            y2 += 24.5;
                        }
                    }
                    Dd::Path(s) => {
                        let on = hov.as_ref() == Some(&A::OpenInstall(id.clone()));
                        let pt = path_t.clone().color(if on { pal::TEXTO } else { pal::TEXTO_2 });
                        let txt = char_wrap(s);
                        p.text(&txt, &pt, R::new(dx, by + yy + 1.5, ddw, h + 4.0));
                        if on {
                            // underline under each line (text-underline-offset 3px)
                            let lines = (h / 19.5).round().max(1.0) as usize;
                            for li in 0..lines {
                                let lw = if li + 1 == lines { p.g.measure(&txt, &pt, ddw).0.min(ddw) } else { ddw };
                                p.fill(R::new(dx, by + yy + 1.5 + li as f32 * 19.5 + 17.0, lw, 1.0), pal::TEXTO);
                            }
                        }
                    }
                }
            }
            let mut ny = by + lay.last().map(|(y, h)| y + h).unwrap_or(0.0);
            if let Some(n) = &note {
                ny += 8.0;
                p.text(n, &note_t, R::new(bx, ny, c2w, note_h + 4.0));
            }
            if !exe_rows.is_empty() {
                p.text(&t("exe"), &h2, R::new(bx, by + exe_y, c2w, 18.0));
                for (er, path, name, chosen) in &exe_rows {
                    let a = match path {
                        Some(p) => A::Exe(Some(p.clone())),
                        None => A::ExeOther,
                    };
                    let rr = er.moved(bx, by);
                    if *chosen {
                        p.rrect(rr, 8.0, pal::WHITE.a(0.05));
                        p.stroke(rr, 8.0, pal::BORDA_FORTE, 1.0);
                    } else if hov.as_ref() == Some(&a) {
                        p.rrect(rr, 8.0, pal::WHITE.a(0.06));
                    }
                    let c = if *chosen { pal::TEXTO } else { pal::TEXTO_2 };
                    p.text(name, &exe_t.clone().color(c), R::new(rr.x + 12.0, rr.y + 8.0, rr.w - 24.0, rr.h - 16.0 + 2.0));
                }
                if let Some((gy, gt)) = &guessed {
                    p.text(gt, &note_t, R::new(bx, by + gy, c2w, 40.0));
                }
            }
        });
        self.set_hits("game-body", Region::Page, true, None, hits);
        self.gp.height = hh + body_h;
        self.scroll.max = (self.gp.height - self.h).max(0.0);
        self.scroll.clamp();
        self.game_scrolled();
    }

    pub fn game_scrolled(&mut self) {
        if let Some(l) = &self.gp.layer {
            l.set_offset(&self.g, 0.0, -self.scroll.y);
        }
    }

    pub fn game_picture(&mut self, key: &Key) {
        let px = self.images.get(key);
        self.gp.stage.arrived(&self.g, key, px.as_deref());
        if self.gp.logo_key.as_ref() == Some(key) {
            self.paint_game_hero();
        }
    }

    pub fn set_exe(&mut self, path: Option<String>) {
        let Some(id) = self.gp.id.clone() else { return };
        let h = self.handle.clone();
        let id2 = id.clone();
        spawn(
            move || crate::commands::set_exe(h.clone(), h.state(), id2, path),
            move |a, r| match r {
                Ok(v) => {
                    a.update_game(v);
                    a.load_exes(&id);
                }
                Err(e) => a.toast(&crate::i18n::tv("error", &[("e", &e)]), true, 3200),
            },
        );
    }

    /// The file dialog runs on its own thread (the window keeps drawing).
    pub fn pick_exe(&mut self) {
        let Some(id) = self.gp.id.clone() else { return };
        let h = self.handle.clone();
        let id2 = id.clone();
        spawn(
            move || crate::commands::pick_exe(h.clone(), h.state(), id2),
            move |a, r| match r {
                Ok(Some(v)) => {
                    a.update_game(v);
                    a.load_exes(&id);
                }
                Ok(None) => {}
                Err(e) => a.toast(&crate::i18n::tv("error", &[("e", &e)]), true, 3200),
            },
        );
    }
}

/// word-break: break-all for paths: a zero-width space after each separator lets the line break anywhere sensible.
pub fn char_wrap(s: &str) -> String {
    let mut o = String::with_capacity(s.len() * 2);
    for c in s.chars() {
        o.push(c);
        if matches!(c, '\\' | '/' | '.' | '_' | '-' | ' ') {
            o.push('\u{200B}');
        }
    }
    o
}
