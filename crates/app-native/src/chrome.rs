//! What stays on every screen: the top bar (brand, recent games, window buttons), the rail of sections, the CPU/GPU
//! corner and the toasts. With the island over the bar, the recent row is the island's and the two side pills turn
//! black at the island's height (docs/canal-da-ilha.md).

use crate::app::{App, Hit, Region, View, A, BARRA};
use crate::gfx::{pal, Block, Gfx, Icon, Ink, T, R};
use crate::i18n::t;
use crate::images::Key;
use std::time::Instant;
use win::UI::Composition::ContainerVisual;
use windows_numerics::Vector3;

pub struct Ui {
    brand: Block,
    recents: Block,
    winb: Block,
    rail: Block,
    usage: Block,
    toasts: Vec<(Instant, Block)>,
    top: ContainerVisual,
    pub recent_keys: Vec<Key>,
}

const DOCK_BORDER: crate::gfx::C = crate::gfx::C(1.0, 1.0, 1.0, 0.08);

impl Ui {
    pub fn new(g: &Gfx, chrome: &ContainerVisual, top: &ContainerVisual) -> Ui {
        let mk = |c: &ContainerVisual| {
            let b = Block::new(g, c);
            b
        };
        let ui = Ui { brand: mk(chrome), recents: mk(chrome), winb: mk(chrome), rail: mk(chrome), usage: mk(chrome), toasts: Vec::new(), top: top.clone(), recent_keys: Vec::new() };
        for b in [&ui.brand, &ui.recents, &ui.winb, &ui.rail] {
            g.implicit_offset(&b.visual(), 240);
        }
        ui
    }
}

/// The black pill behind every menu-like strip (.dock).
fn dock(p: &crate::gfx::P, r: R, solid: bool) {
    p.rrect(r, r.h / 2.0, if solid { pal::BLACK } else { pal::PILULA_PRETA });
    if !solid {
        p.stroke(r, r.h / 2.0, DOCK_BORDER, 1.0);
    }
}

impl App {
    pub fn paint_chrome(&mut self) {
        self.paint_bar();
        self.paint_rail();
    }

    fn recent_list(&self) -> Vec<(String, String, Option<String>, bool, Option<String>)> {
        self.recent_games()
            .into_iter()
            .take(7)
            .map(|g| (g.id.clone(), g.name.clone(), g.art.icon.clone().or_else(|| g.art.cover.clone()), g.running, g.color.clone()))
            .collect()
    }

    fn paint_bar(&mut self) {
        let g = &self.g;
        let w = self.w;
        let docked = self.docked;
        let pad = 16.0;
        let shift = docked.map(|(c, _)| c - BARRA / 2.0).unwrap_or(0.0);
        let ph = docked.map(|(_, h)| h).unwrap_or(48.0);
        let py = (BARRA - ph) / 2.0;

        // brand
        let narrow = w <= 1100.0;
        let ts = T::new(15.0, 600.0, pal::TEXTO).spacing(-0.01);
        let bw = if narrow { 16.0 + 18.0 + 16.0 } else { 16.0 + 18.0 + 8.0 + g.text_w("Acervo", &ts) + 24.0 };
        let br = R::new(pad, py + shift, bw.ceil(), ph);
        self.ui.brand.paint(g, R::new(br.x - 2.0, br.y - 2.0, br.w + 4.0, br.h + 4.0), |p| {
            let r = R::new(2.0, 2.0, br.w, br.h);
            dock(p, r, docked.is_some());
            p.icon(Icon::Logo, R::new(r.x + 16.0, r.y + (r.h - 18.0) / 2.0, 18.0, 18.0), Ink::Fill(pal::TEXTO));
            if !narrow {
                p.text("Acervo", &ts, R::new(r.x + 42.0, r.y, r.w - 42.0, r.h));
            }
        });

        // window buttons
        let (bw1, bh1, padw) = if docked.is_some() { (40.0, (ph - 8.0).max(20.0), 3.0) } else { (44.0, 36.0, 5.0) };
        let ww = padw * 2.0 + bw1 * 3.0 + 4.0;
        let wr = R::new(w - pad - ww, py + shift, ww, ph);
        let hov = self.hover.clone();
        let mut hits = Vec::new();
        let max_icon = Icon::WinMax;
        self.ui.winb.paint(g, R::new(wr.x - 2.0, wr.y - 2.0, wr.w + 4.0, wr.h + 4.0), |p| {
            let r = R::new(2.0, 2.0, wr.w, wr.h);
            dock(p, r, docked.is_some());
            for (i, (a, icon)) in [(A::WinMin, Icon::WinMin), (A::WinMax, max_icon), (A::WinClose, Icon::WinClose)].into_iter().enumerate() {
                let b = R::new(r.x + padw + i as f32 * (bw1 + 2.0), r.y + (r.h - bh1) / 2.0, bw1, bh1);
                let on = hov.as_ref() == Some(&a);
                let close = a == A::WinClose;
                if on {
                    p.rrect(b, b.h / 2.0, if close { crate::gfx::C::hex(0xc42b1c) } else { pal::WHITE.a(0.1) });
                }
                let c = if on { if close { pal::WHITE } else { pal::TEXTO } } else { pal::TEXTO_3 };
                p.icon(icon, R::new(b.x + (b.w - 11.0) / 2.0, b.y + (b.h - 11.0) / 2.0, 11.0, 11.0), Ink::Stroke(c, 1.2));
                hits.push(Hit { r: b.moved(wr.x - 2.0, wr.y - 2.0), a });
            }
        });

        // recent games (hidden while the island draws them)
        let list = self.recent_list();
        let fid = self.pick_featured().map(|g| g.id.clone());
        let home = self.view == View::Home;
        let n = list.len();
        let rw = 7.0 * 2.0 + n as f32 * 34.0 + (n.max(1) - 1) as f32 * 8.0;
        let rr = R::new(((w - rw) / 2.0).round(), 12.0, rw, 48.0);
        let show_recents = n > 0 && docked.is_none();
        self.ui.recents.show(show_recents);
        let sc = self.g.scale();
        let side = (34.0 * sc).round() as u32;
        let mut pics = Vec::new();
        let mut keys = Vec::new();
        for (_, _, img, _, _) in &list {
            let k = img.as_ref().map(|s| Key::new(s, side, side, true, 0.5));
            let px = k.as_ref().and_then(|k| self.images.get(k));
            if let Some(k) = k {
                keys.push(k);
            }
            pics.push(px);
        }
        self.ui.recent_keys = keys;
        let arte = self.arte;
        if show_recents {
            let g = &self.g;
            self.ui.recents.paint(g, R::new(rr.x - 6.0, rr.y - 6.0, rr.w + 12.0, rr.h + 12.0), |p| {
                let r = R::new(6.0, 6.0, rr.w, rr.h);
                dock(p, r, false);
                for (i, (id, name, _, running, color)) in list.iter().enumerate() {
                    let a = A::Recent(id.clone());
                    let lift = if hov.as_ref() == Some(&a) { -1.0 } else { 0.0 };
                    let cx = r.x + 7.0 + i as f32 * 42.0 + 17.0;
                    let cy = r.y + 24.0 + lift;
                    let on = home && fid.as_deref() == Some(id.as_str());
                    if on {
                        p.circle(cx, cy, 21.0, arte);
                        p.circle(cx, cy, 19.0, pal::BLACK);
                    } else {
                        p.circle(cx, cy, 18.0, if lift < 0.0 { pal::WHITE.a(0.4) } else { pal::BORDA_FORTE });
                    }
                    p.circle(cx, cy, 17.0, pal::SUPERFICIE_2);
                    match &pics[i] {
                        Some(px) => p.image(px, R::new(cx - 17.0, cy - 17.0, 34.0, 34.0), 17.0, 1.0),
                        None => {
                            let _ = color;
                            p.text(&crate::fmt::initials(name), &T::new(11.0, 600.0, pal::TEXTO_2).center(), R::new(cx - 17.0, cy - 17.0, 34.0, 34.0));
                        }
                    }
                    if *running {
                        p.circle(cx + 13.0, cy + 13.0, 7.0, pal::BLACK);
                        p.circle(cx + 13.0, cy + 13.0, 5.0, pal::SUCESSO);
                    }
                    hits.push(Hit { r: R::new(rr.x + 7.0 + i as f32 * 42.0, rr.y + 7.0, 34.0, 34.0), a });
                }
            });
        }
        self.set_hits("bar", Region::Chrome, false, None, hits);
        let _ = self.ui.brand.vis.SetOffset(Vector3::new(self.g.snap(br.x - 2.0), self.g.snap(br.y - 2.0), 0.0));
        // the island's row: the same list the page sent
        let items: Vec<crate::island::BarItem> = self
            .recent_list()
            .into_iter()
            .map(|(id, name, _, running, color)| crate::island::BarItem { current: home && fid.as_deref() == Some(id.as_str()), id, name, color, playing: running })
            .collect();
        let island = self.island.clone();
        let h = self.handle.clone();
        if self.ui_last_bar(&items) {
            std::thread::spawn(move || island.set_items(&h, items));
        }
    }

    fn ui_last_bar(&mut self, items: &[crate::island::BarItem]) -> bool {
        let key = format!("{items:?}");
        if self.lib.last_bar == key {
            return false;
        }
        self.lib.last_bar = key;
        true
    }

    fn paint_rail(&mut self) {
        let g = &self.g;
        let rh = 6.0 * 2.0 + 44.0 * 3.0 + 4.0 * 3.0 + 9.0 + 2.0;
        let rw = 44.0 + 12.0 + 2.0;
        let rr = R::new(16.0, ((self.h - rh) / 2.0).round(), rw, rh);
        let cur_home = self.view == View::Home || (self.view == View::Game && self.prev_view == View::Home);
        let cur_lib = self.view == View::Library || (self.view == View::Game && self.prev_view == View::Library);
        let cur_set = self.view == View::Settings;
        let hov = self.hover.clone();
        let mut hits = Vec::new();
        self.ui.rail.paint(g, R::new(rr.x - 2.0, rr.y - 2.0, rr.w + 4.0, rr.h + 4.0), |p| {
            let r = R::new(2.0, 2.0, rr.w, rr.h);
            dock(p, r, false);
            let mut y = r.y + 7.0;
            for (a, icon, cur) in [(A::Nav(View::Home), Icon::Home, cur_home), (A::Nav(View::Library), Icon::Library, cur_lib), (A::NavSettings, Icon::Settings, cur_set)] {
                if a == A::NavSettings {
                    p.fill(R::new(r.x + (r.w - 20.0) / 2.0, y + 4.0, 20.0, 1.0), pal::BORDA_FORTE);
                    y += 9.0 + 4.0;
                }
                let b = R::new(r.x + 7.0, y, 44.0, 44.0);
                let on = hov.as_ref() == Some(&a);
                let col = if cur {
                    p.circle(b.x + 22.0, b.y + 22.0, 22.0, pal::DESTAQUE);
                    pal::NO_DESTAQUE
                } else if on {
                    p.circle(b.x + 22.0, b.y + 22.0, 22.0, pal::WHITE.a(0.1));
                    pal::TEXTO
                } else {
                    pal::TEXTO_3
                };
                p.icon(icon, R::new(b.x + 12.0, b.y + 12.0, 20.0, 20.0), Ink::Stroke(col, 1.6));
                hits.push(Hit { r: b.moved(rr.x - 2.0, rr.y - 2.0), a });
                y += 44.0 + 4.0;
            }
        });
        self.set_hits("rail", Region::Chrome, false, None, hits);
    }

    pub fn chrome_picture(&mut self, key: &Key) {
        if self.ui.recent_keys.contains(key) {
            self.dirty.chrome = true;
        }
    }

    pub fn paint_usage(&mut self) {
        let on = self.settings.show_usage && self.usage.is_some();
        self.ui.usage.show(on);
        if !on {
            return;
        }
        let (cpu, gpu) = self.usage.unwrap_or((None, None));
        let lab = T::new(12.0, 400.0, pal::TEXTO_4).tnum();
        let val = T::new(12.0, 500.0, pal::TEXTO_3).tnum();
        let parts: Vec<(&str, String)> = [("CPU ", cpu), ("GPU ", gpu)].into_iter().filter_map(|(l, v)| v.map(|v| (l, format!("{v}%")))).collect();
        let g = &self.g;
        let mut wsum = 0.0;
        for (i, (l, v)) in parts.iter().enumerate() {
            wsum += g.text_w(l, &lab) + g.text_w(v, &val) + if i > 0 { 12.0 } else { 0.0 };
        }
        let r = R::new(self.w - 24.0 - wsum.ceil(), self.h - 16.0 - 18.0, wsum.ceil() + 2.0, 18.0);
        self.ui.usage.paint(g, r, |p| {
            let mut x = 0.0;
            for (l, v) in &parts {
                let lw = g.text_w(l, &lab);
                p.text(l, &lab, R::new(x, 0.0, lw + 1.0, 18.0));
                x += lw;
                let vw = g.text_w(v, &val);
                p.text(v, &val, R::new(x, 0.0, vw + 1.0, 18.0));
                x += vw + 12.0;
            }
        });
    }

    pub fn paint_toasts(&mut self) {
        // drop the blocks of toasts that are gone
        let alive: Vec<Instant> = self.toasts.iter().map(|t| t.born).collect();
        self.ui.toasts.retain(|(b, _)| alive.contains(b));
        let g = &self.g;
        let mut y = self.h - 32.0;
        let maxw = (self.w * 0.8).min(640.0);
        let mut layout = Vec::new();
        for t in self.toasts.iter().rev() {
            let long = t.text.chars().count() > 70;
            let st = if long { T::new(13.0, 400.0, pal::TEXTO).wrap(19.5).center() } else { T::new(13.0, 400.0, pal::TEXTO) };
            let (tw, th) = if long { g.measure(&t.text, &st, maxw - 32.0) } else { (g.text_w(&t.text, &st), 19.5) };
            let bw = (tw + 32.0 + 2.0).ceil().min(maxw);
            let bh = (th + 16.0 + 2.0).ceil();
            y -= bh;
            layout.push((t.born, t.text.clone(), t.bad, long, st, R::new(((self.w - bw) / 2.0).round(), y, bw, bh)));
            y -= 8.0;
        }
        for (born, text, bad, long, st, r) in layout {
            let pos = self.ui.toasts.iter().position(|(b, _)| *b == born);
            let new = pos.is_none();
            let idx = match pos {
                Some(i) => i,
                None => {
                    let b = Block::new(g, &self.ui.top);
                    g.shadow(&b.vis, 30.0, 12.0, 0.5);
                    self.ui.toasts.push((born, b));
                    self.ui.toasts.len() - 1
                }
            };
            let blk = &mut self.ui.toasts[idx].1;
            blk.paint(g, r, |p| {
                let rr = R::new(0.0, 0.0, r.w, r.h);
                let rad = if long { 14.0 } else { r.h / 2.0 };
                p.rrect(rr, rad, pal::SUPERFICIE_2);
                p.stroke(rr, rad, if bad { crate::gfx::C(1.0, 107.0 / 255.0, 107.0 / 255.0, 0.5) } else { pal::BORDA_FORTE }, 1.0);
                if long {
                    p.text(&text, &st, R::new(16.0, 9.0, r.w - 32.0, r.h - 16.0));
                } else {
                    p.text(&text, &st, R::new(16.0, 0.0, r.w - 32.0, r.h));
                }
            });
            if new {
                let v = blk.visual();
                g.anim_scalar(&v, "Opacity", 0.0, 1.0, 240, 0);
                g.anim_vec3(&v, "Offset", Vector3::new(g.snap(r.x), g.snap(r.y) + 10.0, 0.0), Vector3::new(g.snap(r.x), g.snap(r.y), 0.0), 240);
            }
        }
        let _ = t("toast");
    }
}

impl App {
    /// The window moved, changed size or state: the island learns where the bar is, the size is remembered.
    pub fn window_changed(&mut self) {
        let w = tauri::Window(self.hwnd.0 as isize);
        self.island.window_changed(&self.handle, &w);
        self.st.remember_window(&w);
    }

    /// The window is closing: size and settings go to disk.
    pub fn closing_window(&mut self) {
        let w = tauri::Window(self.hwnd.0 as isize);
        if let Some(at) = self.size_save_at.take() {
            let _ = at;
            self.st.settings.lock().unwrap().cover_size = self.cover_size;
        }
        self.st.save_on_exit(&w);
    }
}
