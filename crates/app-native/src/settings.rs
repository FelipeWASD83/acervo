//! Settings: language, start with Windows, close on play, the CPU/GPU corner, the SteamGridDB key, the "Outros"
//! folders, the assisted updater and the data folder. The main button here stays in the app's black and white.

use crate::app::{spawn, App, Fid, Hit, Region, A, BARRA};
use crate::game::char_wrap;
use crate::gfx::{pal, Block, Layer, C, R, T};
use crate::i18n::{t, tv};
use crate::widgets::{self, Kind, Pill};
use serde_json::Value;
use tauri::Manager;

#[derive(Default)]
pub struct SetPage {
    layer: Option<Layer>,
    blk: Option<Block>,
    /// the updater's line: text and its colour (none, ok, bad)
    pub upd: (String, u8),
    pub upd_newer: bool,
    pub upd_busy: bool,
    pub key_err: Option<String>,
    /// whether Windows lets the watcher measure frame rates (None until checked)
    pub fps: Option<acervo_core::fps::Access>,
    pub fps_busy: bool,
    pub fps_err: Option<String>,
    pub height: f32,
}

impl SetPage {
    pub fn clear(&mut self) {
        // the updater's state lives on while the app is open (the page kept its last text only while shown)
        *self = SetPage::default();
    }
}

impl App {
    pub fn render_settings(&mut self) {
        if self.setp.layer.is_none() {
            self.setp.layer = Some(Layer::new(&self.g, &self.l_page.0));
        }
        if !self.fields.contains_key(&Fid::Key) {
            let mut f = crate::app::Field::new("", 128);
            f.password = true;
            self.fields.insert(Fid::Key, f);
        }
        if self.setp.fps.is_none() && !self.setp.fps_busy {
            self.setp.fps_busy = true;
            spawn(acervo_core::fps::access, |a, acc| {
                a.setp.fps_busy = false;
                a.setp.fps = Some(acc);
                if a.view == crate::app::View::Settings {
                    a.paint_settings();
                }
            });
        }
        self.paint_settings();
    }

    pub fn paint_settings(&mut self) {
        let Some(parent) = self.setp.layer.as_ref().map(|l| l.0.clone()) else { return };
        let (esq, lado) = (self.esq(), self.lado());
        let w = (self.w - esq - lado).min(760.0);
        let g = &self.g;
        let s = self.settings.clone();
        let hov = self.hover.clone();
        let mut ops: Vec<Box<dyn Fn(&crate::gfx::P)>> = Vec::new();
        let mut hits = Vec::new();
        let x0 = esq;
        let y0 = BARRA + 24.0;
        let h1 = T::new(32.0, 650.0, pal::TEXTO).spacing(-0.025);
        let title = t("set.title");
        ops.push(Box::new(move |p| p.text(&title, &h1, R::new(0.0, 0.0, w, 40.0))));
        let mut y = 40.0 + 32.0 - 4.0;
        let h2 = T::new(12.0, 550.0, pal::TEXTO_3).spacing(0.02);
        let lbl_b = T::new(15.0, 500.0, pal::TEXTO);
        let lbl_s = T::new(13.0, 400.0, pal::TEXTO_3).wrap(19.5);
        let status_t = T::new(13.0, 400.0, pal::TEXTO_3).wrap(19.5);
        // a label (bold line + grey line) at y, `right` wide on the right; returns its height
        let label = |ops: &mut Vec<Box<dyn Fn(&crate::gfx::P)>>, y: f32, b: String, sub: String, right: f32| -> f32 {
            let lw = (w - right - if right > 0.0 { 24.0 } else { 0.0 }).max(100.0);
            let bh = if b.is_empty() { 0.0 } else { 22.5 };
            let sh = if sub.is_empty() { 0.0 } else { g.measure(&sub, &lbl_s, lw).1 };
            let h = bh + if bh > 0.0 && sh > 0.0 { 2.0 } else { 0.0 } + sh;
            let (lb, ls) = (lbl_b.clone(), lbl_s.clone());
            ops.push(Box::new(move |p| {
                if !b.is_empty() {
                    p.text(&b, &lb, R::new(0.0, y, lw, 22.5));
                }
                if !sub.is_empty() {
                    p.text(&sub, &ls, R::new(0.0, y + bh + if bh > 0.0 { 2.0 } else { 0.0 }, lw, sh + 4.0));
                }
            }));
            h
        };
        let group_top = |ops: &mut Vec<Box<dyn Fn(&crate::gfx::P)>>, y: f32| {
            ops.push(Box::new(move |p| p.fill(R::new(0.0, y, w, 1.0), pal::BORDA)));
        };
        let heading = |ops: &mut Vec<Box<dyn Fn(&crate::gfx::P)>>, y: f32, text: String| {
            let h2 = h2.clone();
            ops.push(Box::new(move |p| p.text(&text, &h2, R::new(0.0, y, w, 18.0))));
        };
        // ---- general
        group_top(&mut ops, y);
        y += 1.0 + 24.0;
        heading(&mut ops, y, t("set.general"));
        y += 18.0 + 16.0;
        // language (seg)
        let langs = ["auto", "pt", "en"];
        let labels: Vec<String> = langs.iter().map(|l| match *l {
            "auto" => t("lang.auto"),
            "pt" => "Português".into(),
            _ => "English".into(),
        }).collect();
        let (outer, btns) = widgets::seg_layout(g, 0.0, 0.0, &labels, 28.0, None);
        let lh = label(&mut ops, y, t("set.language"), t("set.language.sub"), outer.w);
        let rowh = lh.max(outer.h);
        let sy = y + (rowh - outer.h) / 2.0;
        let cur = if s.language.is_empty() { "auto".to_string() } else { s.language.clone() };
        let so = outer.moved(w - outer.w, sy);
        let items: Vec<(R, String, bool, A)> = btns.iter().zip(&labels).zip(langs).map(|((r, l), k)| (r.moved(w - outer.w, sy), l.clone(), cur == k, A::Lang(k))).collect();
        for (r, _, _, a) in &items {
            hits.push(Hit { r: r.moved(x0, y0), a: a.clone() });
        }
        {
            let items: Vec<(R, String, bool, bool)> = items.iter().map(|(r, l, on, a)| (*r, l.clone(), *on, hov.as_ref() == Some(a))).collect();
            ops.push(Box::new(move |p| {
                widgets::seg_bg(p, so);
                for (r, l, on, h) in &items {
                    widgets::seg_button(p, *r, l, *on, *h);
                }
            }));
        }
        y += rowh + 16.0;
        for (key, on, b, sub) in [
            ("startWithWindows", s.start_with_windows, "set.startup", "set.startup.sub"),
            ("closeOnPlay", s.close_on_play, "set.closeOnPlay", "set.closeOnPlay.sub"),
            ("showUsage", s.show_usage, "set.usage", "set.usage.sub"),
        ] {
            let lh = label(&mut ops, y, t(b), t(sub), 40.0);
            let rowh = lh.max(24.0);
            let r = R::new(w - 40.0, y + (rowh - 24.0) / 2.0, 40.0, 24.0);
            ops.push(Box::new(move |p| {
                widgets::switch(p, r.x, r.y, on);
            }));
            hits.push(Hit { r: r.moved(x0, y0), a: A::Switch(key) });
            y += rowh + 16.0;
        }
        y += 24.0 - 16.0;
        // ---- frame rate of the games
        group_top(&mut ops, y);
        y += 1.0 + 24.0;
        heading(&mut ops, y, t("set.fps"));
        y += 18.0 + 16.0;
        {
            use acervo_core::fps::Access;
            let access = self.setp.fps;
            let grant_l = t("set.fps.grant");
            let show_btn = access == Some(Access::Needed);
            let gw = if show_btn { Pill::new(&grant_l, None, Kind::Ghost).small().w(g) } else { 0.0 };
            let lh = label(&mut ops, y, t("set.fps.label"), t("set.fps.sub"), gw);
            let rowh = lh.max(if show_btn { 34.0 } else { 0.0 });
            if show_btn {
                let gr = R::new(w - gw, y + (rowh - 34.0) / 2.0, gw, 34.0);
                let gon = hov.as_ref() == Some(&A::FpsGrant);
                let busy = self.setp.fps_busy;
                ops.push(Box::new(move |p| {
                    let mut pl = Pill::new(&grant_l, None, Kind::Ghost).small();
                    pl.disabled = busy;
                    widgets::pill(p, gr, &pl, gon, pal::DESTAQUE, pal::NO_DESTAQUE)
                }));
                if !busy {
                    hits.push(Hit { r: gr.moved(x0, y0), a: A::FpsGrant });
                }
            }
            y += rowh + 12.0;
            let (ftext, fcol) = match (&self.setp.fps_err, access) {
                (Some(e), _) => (tv("error", &[("e", e)]), pal::ERRO),
                (None, Some(Access::Ready)) => (t("set.fps.ready"), pal::SUCESSO),
                (None, Some(Access::SignOut)) => (t("set.fps.signout"), pal::TEXTO_2),
                (None, Some(Access::Needed)) => (t("set.fps.needed"), pal::TEXTO_3),
                (None, None) => (t("set.fps.checking"), pal::TEXTO_3),
            };
            let fh = g.measure(&ftext, &status_t, w).1;
            let st = status_t.clone().color(fcol);
            ops.push(Box::new(move |p| p.text(&ftext, &st, R::new(0.0, y, w, fh + 4.0))));
            y += fh + 24.0;
        }
        // ---- art (SteamGridDB key)
        group_top(&mut ops, y);
        y += 1.0 + 24.0;
        heading(&mut ops, y, t("set.art"));
        y += 18.0 + 16.0;
        let lh = label(&mut ops, y, t("set.key"), t("set.key.sub"), 0.0);
        y += lh + 16.0;
        let save_l = t("save");
        let rm_l = t("set.key.remove");
        let save_w = Pill::new(&save_l, None, Kind::Ghost).small().w(g);
        let rm_w = if self.has_key { Pill::new(&rm_l, None, Kind::Ghost).small().w(g) + 8.0 } else { 0.0 };
        let fw = w - 8.0 - save_w - rm_w;
        let fr = R::new(0.0, y, fw, 40.0);
        let focused = self.focus == Some(Fid::Key);
        let field = self.fields.get(&Fid::Key).cloned().unwrap_or_default();
        let ph = if self.has_key { "••••••••••••••••".to_string() } else { t("set.key.placeholder") };
        let caret = self.caret_on;
        ops.push(Box::new(move |p| {
            p.rrect(fr, 20.0, pal::SUPERFICIE);
            p.stroke(fr, 20.0, if focused { pal::WHITE.a(0.32) } else { pal::BORDA_FORTE }, 1.0);
            widgets::field_text(p, &field, R::new(fr.x + 17.0, fr.y, fr.w - 34.0, 40.0), &T::new(13.0, 400.0, pal::TEXTO), &ph, focused, caret);
        }));
        hits.push(Hit { r: fr.moved(x0, y0), a: A::Field(Fid::Key) });
        self.field_geo.insert(Fid::Key, (17.0, fr.w - 34.0, T::new(13.0, 400.0, pal::TEXTO)));
        let sr = R::new(fw + 8.0, y + 3.0, save_w, 34.0);
        let son = hov.as_ref() == Some(&A::KeySave);
        {
            let l = save_l.clone();
            ops.push(Box::new(move |p| widgets::pill(p, sr, &Pill::new(&l, None, Kind::Ghost).small(), son, pal::DESTAQUE, pal::NO_DESTAQUE)));
        }
        hits.push(Hit { r: sr.moved(x0, y0), a: A::KeySave });
        if self.has_key {
            let rr = R::new(sr.right() + 8.0, y + 3.0, rm_w - 8.0, 34.0);
            let ron = hov.as_ref() == Some(&A::KeyRemove);
            let l = rm_l.clone();
            ops.push(Box::new(move |p| widgets::pill(p, rr, &Pill::new(&l, None, Kind::Ghost).small(), ron, pal::DESTAQUE, pal::NO_DESTAQUE)));
            hits.push(Hit { r: rr.moved(x0, y0), a: A::KeyRemove });
        }
        y += 40.0 + 16.0;
        let (ktext, kcol) = match &self.setp.key_err {
            Some(e) => (tv("error", &[("e", e)]), pal::ERRO),
            None if self.has_key => (t("set.key.saved"), pal::SUCESSO),
            None => (t("set.key.none"), pal::TEXTO_3),
        };
        let kh = g.measure(&ktext, &status_t, w).1;
        {
            let st = status_t.clone().color(kcol);
            ops.push(Box::new(move |p| p.text(&ktext, &st, R::new(0.0, y, w, kh + 4.0))));
        }
        y += kh + 24.0;
        // always SteamGridDB, per kind (several can be on)
        {
            let kinds = crate::sheets::KINDS;
            let labels: Vec<String> = kinds.iter().map(|k| t(&format!("art.{k}"))).collect();
            let (outer, btns) = widgets::seg_layout(g, 0.0, 0.0, &labels, 28.0, None);
            let lh = label(&mut ops, y, t("set.prefer"), t("set.prefer.sub"), outer.w);
            let rowh = lh.max(outer.h);
            let sy = y + (rowh - outer.h) / 2.0;
            let so = outer.moved(w - outer.w, sy);
            let items: Vec<(R, String, bool, bool)> = btns
                .iter()
                .zip(&labels)
                .zip(kinds)
                .map(|((r, l), k)| {
                    let r = r.moved(w - outer.w, sy);
                    hits.push(Hit { r: r.moved(x0, y0), a: A::Prefer(k) });
                    (r, l.clone(), s.sgdb_prefer.iter().any(|x| x == k), hov.as_ref() == Some(&A::Prefer(k)))
                })
                .collect();
            ops.push(Box::new(move |p| {
                widgets::seg_bg(p, so);
                for (r, l, on, h) in &items {
                    widgets::seg_button(p, *r, l, *on, *h);
                }
            }));
            y += rowh + 24.0;
        }
        // ---- other folders
        group_top(&mut ops, y);
        y += 1.0 + 24.0;
        let lh = label(&mut ops, y, t("set.other"), t("set.other.sub"), 40.0);
        let rowh = lh.max(24.0);
        let r = R::new(w - 40.0, y + (rowh - 24.0) / 2.0, 40.0, 24.0);
        let on = s.other_enabled;
        ops.push(Box::new(move |p| {
            widgets::switch(p, r.x, r.y, on);
        }));
        hits.push(Hit { r: r.moved(x0, y0), a: A::Switch("otherEnabled") });
        y += rowh + 16.0;
        if s.other_folders.is_empty() {
            let e = t("set.other.empty");
            let st = status_t.clone();
            ops.push(Box::new(move |p| p.text(&e, &st, R::new(0.0, y, w, 19.5))));
            y += 19.5;
        } else {
            let ft = T::new(13.0, 400.0, pal::TEXTO_2).wrap(19.5);
            let lt = T::new(13.0, 400.0, pal::TEXTO_3);
            let rm = t("set.other.remove");
            let rmw = g.text_w(&rm, &lt).ceil();
            for (i, f) in s.other_folders.iter().enumerate() {
                if i > 0 {
                    y += 4.0;
                }
                let txt = char_wrap(f);
                let th = g.measure(&txt, &ft, w - 24.0 - 12.0 - rmw).1.max(19.5);
                let fr = R::new(0.0, y, w, th + 16.0);
                let a = A::FolderRemove(f.clone());
                let lr = R::new(w - 12.0 - rmw, y + (fr.h - 19.5) / 2.0, rmw, 19.5);
                let lon = hov.as_ref() == Some(&a);
                let (ft, lt, rm) = (ft.clone(), lt.clone(), rm.clone());
                ops.push(Box::new(move |p| {
                    p.rrect(fr, 8.0, pal::SUPERFICIE);
                    p.text(&txt, &ft, R::new(12.0, fr.y + 8.0, fr.w - 36.0 - rmw, th + 4.0));
                    let c = if lon { pal::TEXTO } else { pal::TEXTO_3 };
                    p.text(&rm, &lt.clone().color(c), lr);
                    p.fill(R::new(lr.x, lr.y + 17.0, rmw, 1.0), c);
                }));
                hits.push(Hit { r: lr.moved(x0, y0), a });
                y += fr.h;
            }
        }
        y += 16.0;
        let add_l = t("set.other.add");
        let aw = Pill::new(&add_l, None, Kind::Ghost).small().w(g);
        let ar = R::new(0.0, y, aw, 34.0);
        let aon = hov.as_ref() == Some(&A::FolderAdd);
        ops.push(Box::new(move |p| widgets::pill(p, ar, &Pill::new(&add_l, None, Kind::Ghost).small(), aon, pal::DESTAQUE, pal::NO_DESTAQUE)));
        hits.push(Hit { r: ar.moved(x0, y0), a: A::FolderAdd });
        y += 34.0 + 24.0;
        // ---- update
        group_top(&mut ops, y);
        y += 1.0 + 24.0;
        heading(&mut ops, y, t("set.update"));
        y += 18.0 + 16.0;
        let check_l = t("set.check");
        let inst_l = t("set.install");
        let cw = Pill::new(&check_l, None, Kind::Ghost).small().w(g);
        let iw = if self.setp.upd_newer { Pill::new(&inst_l, None, Kind::Primary).small().w(g) + 12.0 } else { 0.0 };
        let right = cw + iw;
        let (ut, uc) = self.setp.upd.clone();
        let ucol = match uc {
            1 => pal::SUCESSO,
            2 => pal::ERRO,
            _ => pal::TEXTO_3,
        };
        let lw = w - right - 24.0;
        let vb = tv("set.version", &[("v", self.version)]);
        let uh = if ut.is_empty() { 0.0 } else { g.measure(&ut, &status_t, lw).1 };
        let lh = 22.5 + if uh > 0.0 { 2.0 + uh } else { 0.0 };
        {
            let (lb, st) = (lbl_b.clone(), status_t.clone().color(ucol));
            let ut = ut.clone();
            ops.push(Box::new(move |p| {
                p.text(&vb, &lb, R::new(0.0, y, lw, 22.5));
                if !ut.is_empty() {
                    p.text(&ut, &st, R::new(0.0, y + 24.5, lw, uh + 4.0));
                }
            }));
        }
        let rowh = lh.max(34.0);
        let by = y + (rowh - 34.0) / 2.0;
        let cr = R::new(w - right, by, cw, 34.0);
        let con = hov.as_ref() == Some(&A::UpdateCheck);
        {
            let l = check_l.clone();
            ops.push(Box::new(move |p| widgets::pill(p, cr, &Pill::new(&l, None, Kind::Ghost).small(), con, pal::DESTAQUE, pal::NO_DESTAQUE)));
        }
        hits.push(Hit { r: cr.moved(x0, y0), a: A::UpdateCheck });
        if self.setp.upd_newer {
            let ir = R::new(cr.right() + 12.0, by, iw - 12.0, 34.0);
            let ion = hov.as_ref() == Some(&A::UpdateInstall);
            let busy = self.setp.upd_busy;
            let l = inst_l.clone();
            ops.push(Box::new(move |p| {
                let mut pl = Pill::new(&l, None, Kind::Primary).small();
                pl.disabled = busy;
                widgets::pill(p, ir, &pl, ion, pal::DESTAQUE, pal::NO_DESTAQUE)
            }));
            if !busy {
                hits.push(Hit { r: ir.moved(x0, y0), a: A::UpdateInstall });
            }
        }
        y += rowh + 24.0;
        // ---- data
        group_top(&mut ops, y);
        y += 1.0 + 24.0;
        heading(&mut ops, y, t("set.data"));
        y += 18.0 + 16.0;
        let open_l = t("set.data.open");
        let ow = Pill::new(&open_l, None, Kind::Ghost).small().w(g);
        let lh = label(&mut ops, y, String::new(), tv("set.data.sub", &[("p", &self.data_dir)]), ow);
        let rowh = lh.max(34.0);
        let or = R::new(w - ow, y + (rowh - 34.0) / 2.0, ow, 34.0);
        let oon = hov.as_ref() == Some(&A::OpenData);
        ops.push(Box::new(move |p| widgets::pill(p, or, &Pill::new(&open_l, None, Kind::Ghost).small(), oon, pal::DESTAQUE, pal::NO_DESTAQUE)));
        hits.push(Hit { r: or.moved(x0, y0), a: A::OpenData });
        y += rowh + 24.0;
        let total = y;
        let blk = self.setp.blk.get_or_insert_with(|| Block::new(g, &parent));
        blk.paint(g, R::new(x0, y0, w, total), |p| {
            for op in &ops {
                op(p);
            }
        });
        self.set_hits("settings", Region::Page, true, None, hits);
        self.setp.height = y0 + total + 64.0;
        self.scroll.max = (self.setp.height - self.h).max(0.0);
        self.scroll.clamp();
        self.settings_scrolled();
        let _ = C(0.0, 0.0, 0.0, 0.0);
    }

    pub fn settings_scrolled(&mut self) {
        if let Some(l) = &self.setp.layer {
            l.set_offset(&self.g, 0.0, -self.scroll.y);
        }
    }

    pub fn settings_click(&mut self, a: A) {
        let h = self.handle.clone();
        match a {
            A::Lang(l) => {
                self.save_settings(serde_json::json!({ "language": l }));
                crate::i18n::set_language(l);
                self.dirty.chrome = true;
                self.render_settings();
                self.lib.last_bar.clear();
            }
            A::Switch(key) => {
                let cur = serde_json::to_value(&self.settings).ok().and_then(|v| v.get(key).and_then(Value::as_bool)).unwrap_or(false);
                let on = !cur;
                if key == "startWithWindows" && std::env::var_os("ACERVO_HOME").is_some() {
                    // a run on a copy of the data never touches the real start with Windows (the Run key)
                    self.settings.start_with_windows = on;
                    let st = self.st.clone();
                    std::thread::spawn(move || {
                        let mut s = st.settings.lock().unwrap();
                        s.start_with_windows = on;
                        let _ = s.save();
                    });
                } else {
                    self.save_settings(serde_json::json!({ key: on }));
                }
                if key == "showUsage" {
                    self.dirty.usage = true;
                }
                self.render_settings();
            }
            A::Prefer(k) => {
                let mut list = self.settings.sgdb_prefer.clone();
                if let Some(i) = list.iter().position(|x| x == k) {
                    list.remove(i);
                } else {
                    list.push(k.to_string());
                }
                // in the KINDS order, so the file reads the same whatever the order of the clicks
                list.sort_by_key(|x| crate::sheets::KINDS.iter().position(|k| k == x));
                self.save_settings(serde_json::json!({ "sgdbPrefer": list }));
                self.render_settings();
            }
            A::KeySave | A::KeyRemove => {
                let key = if a == A::KeyRemove { String::new() } else { self.fields.get(&Fid::Key).map(|f| f.text.trim().to_string()).unwrap_or_default() };
                if a == A::KeySave && key.is_empty() {
                    return;
                }
                spawn(
                    move || crate::commands::set_sgdb_key(h.state(), key),
                    |a, r| {
                        match r {
                            Ok(has) => {
                                a.has_key = has;
                                a.setp.key_err = None;
                                if let Some(f) = a.fields.get_mut(&Fid::Key) {
                                    *f = crate::app::Field { password: true, max: 128, ..Default::default() };
                                }
                            }
                            Err(e) => a.setp.key_err = Some(e),
                        }
                        if a.view == crate::app::View::Settings {
                            a.render_settings();
                        }
                    },
                );
            }
            A::FolderRemove(path) => spawn(
                move || crate::commands::remove_other_folder(h.clone(), h.state(), path),
                |a, r| {
                    match r {
                        Ok(s) => a.settings = s,
                        Err(e) => a.toast(&tv("error", &[("e", &e)]), true, 3200),
                    }
                    a.render_settings();
                },
            ),
            A::FolderAdd => spawn(
                move || crate::commands::add_other_folder(h.clone(), h.state()),
                |a, r| {
                    match r {
                        Ok(Some(s)) => a.settings = s,
                        Ok(None) => {}
                        Err(e) => a.toast(&tv("error", &[("e", &e)]), true, 3200),
                    }
                    if a.view == crate::app::View::Settings {
                        a.render_settings();
                    }
                },
            ),
            A::UpdateCheck => {
                self.setp.upd = (t("set.checking"), 0);
                self.paint_settings();
                spawn(crate::commands::check_update, |a, r| {
                    match r.map(|v| serde_json::to_value(v).unwrap_or(Value::Null)) {
                        Ok(v) => {
                            let newer = v.get("newer").and_then(Value::as_bool).unwrap_or(false);
                            let latest = v.get("latest").and_then(Value::as_str).unwrap_or("").to_string();
                            a.setp.upd = if newer { (tv("set.available", &[("v", &latest)]), 0) } else { (t("set.uptodate"), 1) };
                            a.setp.upd_newer = newer;
                        }
                        Err(e) => a.setp.upd = (tv("error", &[("e", &e)]), 2),
                    }
                    if a.view == crate::app::View::Settings {
                        a.paint_settings();
                    }
                });
            }
            A::UpdateInstall => {
                self.setp.upd = (t("set.installing"), 0);
                self.setp.upd_busy = true;
                self.paint_settings();
                spawn(crate::commands::apply_update, |a, r| {
                    a.setp.upd_busy = false;
                    match r {
                        Ok(f) => {
                            a.setp.upd = (tv("set.downloaded", &[("f", &f)]), 1);
                            a.setp.upd_newer = false;
                        }
                        Err(e) => a.setp.upd = (tv("error", &[("e", &e)]), 2),
                    }
                    if a.view == crate::app::View::Settings {
                        a.paint_settings();
                    }
                });
            }
            A::OpenData => {
                std::thread::spawn(|| {
                    let _ = crate::commands::open_data_folder();
                });
            }
            A::FpsGrant => {
                // a test run never asks Windows for anything
                if std::env::var_os("ACERVO_HOME").is_some() {
                    return;
                }
                self.setp.fps_busy = true;
                self.setp.fps_err = None;
                self.paint_settings();
                spawn(acervo_core::fps::grant, |a, r| {
                    a.setp.fps_busy = false;
                    match r {
                        Ok(acc) => a.setp.fps = Some(acc),
                        Err(e) => a.setp.fps_err = Some(e),
                    }
                    if a.view == crate::app::View::Settings {
                        a.paint_settings();
                    }
                });
            }
            _ => {}
        }
    }
}
