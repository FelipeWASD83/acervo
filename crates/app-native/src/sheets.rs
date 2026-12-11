//! The sheets over the page: change background, own art, add or edit a game by hand, the collection name and the
//! two confirmations. One at a time, over a dark scrim; the content scrolls inside the panel when it is too tall.

use crate::app::{spawn, App, Fid, Field, Hit, Region, View, A};
use crate::gfx::{pal, Block, Icon, Ink, Layer, C, P, R, T};
use crate::i18n::{t, tv};
use crate::images::Key;
use crate::widgets::{self, Kind, Pill};
use serde_json::Value;
use tauri::Manager;
use std::collections::HashMap;
use windows_numerics::Vector3;

pub const KINDS: [&str; 4] = ["cover", "hero", "logo", "icon"];

pub struct BgData {
    /// index, thumb address, kind, current
    pub options: Vec<(usize, String, String, bool)>,
    pub has_key: bool,
    pub custom: bool,
}

pub struct Form {
    pub art_only: bool,
    pub id: Option<String>,
    /// token of a program picked now
    pub exe: Option<String>,
    pub exe_path: String,
    pub exe_missing: bool,
    pub suggested: String,
    /// per kind: a picked picture's token, or "" to drop the one there
    pub art: HashMap<String, String>,
    pub preview: HashMap<String, Option<String>>,
    /// what the slot shows dimmed when there's no picture of its own (the store's)
    pub base: HashMap<String, Option<String>>,
}

pub enum Body {
    Bg { id: String, data: Option<Result<BgData, String>> },
    Form(Form),
    Coll { coll: Option<(i64, String)>, game: Option<String> },
    DelColl(i64, String),
    DelManual(String),
}

pub struct Sheet {
    pub body: Body,
    scrim: Block,
    panel: Block,
    clip: Layer,
    content: Layer,
    blk: Option<Block>,
    keys: Vec<Key>,
    pub panel_r: R,
    born: bool,
}

const PAD: f32 = 24.0;

impl Body {
    fn width(&self, vw: f32, lado: f32) -> f32 {
        let max: f32 = match self {
            Body::Bg { .. } => 1100.0,
            Body::Form(_) => 960.0,
            _ => 560.0,
        };
        max.min(vw - 2.0 * lado)
    }
    /// The small and medium sheets use the app's white instead of the game's colour.
    fn own_accent(&self) -> bool {
        !matches!(self, Body::Bg { .. })
    }
}

fn h2() -> T {
    T::new(20.0, 600.0, pal::TEXTO).spacing(-0.01)
}

fn label_t() -> T {
    T::new(13.0, 550.0, pal::TEXTO_2)
}

fn note_t() -> T {
    T::new(12.0, 400.0, pal::TEXTO_4).wrap(18.0)
}

fn manual_error(e: &str) -> String {
    match e {
        "exists" => t("manual.exists"),
        "no program" => t("manual.noexe"),
        "empty name" => t("manual.noname"),
        "not a program" => t("manual.notexe"),
        "not a picture" => t("manual.notimg"),
        _ => tv("error", &[("e", e)]),
    }
}

/// A pill button placed by the painter, with its hit.
struct Btn {
    r: R,
    label: String,
    icon: Option<Icon>,
    kind: Kind,
    a: A,
}

impl App {
    fn open_sheet(&mut self, body: Body) {
        self.close_menu();
        self.sheet = None;
        let g = &self.g;
        let parent = self.l_overlay.0.clone();
        let scrim = Block::new(g, &parent);
        let panel = Block::new(g, &parent);
        let clip = Layer::new(g, &parent);
        if let Ok(c) = g.comp.CreateInsetClip() {
            let _ = clip.0.SetClip(&c);
        }
        let content = Layer::new(g, &clip.0);
        self.sheet = Some(Sheet { body, scrim, panel, clip, content, blk: None, keys: Vec::new(), panel_r: R::default(), born: false });
        self.sheet_scroll = Default::default();
        self.focus = None;
        self.paint_sheet();
    }

    pub fn close_sheet(&mut self) {
        if self.sheet.take().is_some() {
            self.drop_hits(Region::Sheet);
            if matches!(self.focus, Some(Fid::CollName | Fid::ManualName | Fid::ManualArgs)) {
                self.focus = None;
            }
            // tokens of pictures picked and not saved go away with the sheet (as the page did)
            self.st.picked.lock().unwrap().clear();
        }
    }

    // ------------------------------------------------------------ opening each sheet

    pub fn open_backgrounds(&mut self, id: &str) {
        let id = id.to_string();
        self.open_sheet(Body::Bg { id: id.clone(), data: None });
        let h = self.handle.clone();
        let id2 = id.clone();
        spawn(
            move || crate::commands::backgrounds(h.state(), id2).map(|b| serde_json::to_value(b).unwrap_or(Value::Null)),
            move |a, r| {
                let Some(s) = a.sheet.as_mut() else { return };
                let Body::Bg { id: sid, data } = &mut s.body else { return };
                if *sid != id {
                    return;
                }
                *data = Some(r.map(|v| BgData {
                    options: v
                        .get("options")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default()
                        .into_iter()
                        .map(|o| {
                            (
                                o.get("index").and_then(Value::as_u64).unwrap_or(0) as usize,
                                o.get("thumb").and_then(Value::as_str).unwrap_or("").to_string(),
                                o.get("kind").and_then(Value::as_str).unwrap_or("").to_string(),
                                o.get("current").and_then(Value::as_bool).unwrap_or(false),
                            )
                        })
                        .collect(),
                    has_key: v.get("hasKey").and_then(Value::as_bool).unwrap_or(false),
                    custom: v.get("custom").and_then(Value::as_bool).unwrap_or(false),
                }));
                a.paint_sheet();
            },
        );
    }

    fn base_art(&self, id: Option<&str>, own: &HashMap<String, Option<String>>) -> HashMap<String, Option<String>> {
        let g = id.and_then(|id| self.game(id));
        KINDS
            .iter()
            .map(|k| {
                let has_own = own.get(*k).is_some_and(|v| v.is_some());
                let store = g.and_then(|g| match *k {
                    "cover" => g.art.cover.clone(),
                    "hero" => g.art.hero.clone(),
                    "logo" => g.art.logo.clone(),
                    _ => g.art.icon.clone(),
                });
                (k.to_string(), if has_own { None } else { store })
            })
            .collect()
    }

    /// Add a game by hand (None) or edit one.
    pub fn open_manual(&mut self, id: Option<String>) {
        let mut f = Form { art_only: false, id: id.clone(), exe: None, exe_path: String::new(), exe_missing: false, suggested: String::new(), art: HashMap::new(), preview: HashMap::new(), base: HashMap::new() };
        let mut name = String::new();
        let mut args = String::new();
        if let Some(id) = &id {
            match crate::commands::manual_game(id.clone()).map(|m| serde_json::to_value(m).unwrap_or(Value::Null)) {
                Ok(m) => {
                    let s = |k: &str| m.get(k).and_then(Value::as_str).unwrap_or("").to_string();
                    f.exe_path = s("exe");
                    f.exe_missing = !m.get("exeFound").and_then(Value::as_bool).unwrap_or(true);
                    name = s("name");
                    args = s("args");
                    let own: HashMap<String, Option<String>> = KINDS.iter().map(|k| (k.to_string(), m.get("art").and_then(|a| a.get(*k)).and_then(Value::as_str).map(str::to_string))).collect();
                    f.base = self.base_art(Some(id), &own);
                    f.preview = own;
                }
                Err(e) => return self.toast(&tv("error", &[("e", &e)]), true, 3200),
            }
        }
        self.fields.insert(Fid::ManualName, Field::new(&name, 120));
        self.fields.insert(Fid::ManualArgs, Field::new(&args, 500));
        let new = id.is_none();
        self.open_sheet(Body::Form(f));
        if new {
            self.focus_field(Fid::ManualName);
        }
    }

    /// Own art for any game.
    pub fn open_art(&mut self, id: &str) {
        if self.game(id).is_none() {
            return;
        }
        match crate::commands::game_art(self.handle.state(), id.to_string()) {
            Ok(own) => {
                let base = self.base_art(Some(id), &own);
                let f = Form { art_only: true, id: Some(id.to_string()), exe: None, exe_path: String::new(), exe_missing: false, suggested: String::new(), art: HashMap::new(), preview: own, base };
                self.open_sheet(Body::Form(f));
            }
            Err(e) => self.toast(&tv("error", &[("e", &e)]), true, 3200),
        }
    }

    pub fn ask_collection_name(&mut self, coll: Option<(i64, String)>, game: Option<String>) {
        let name = coll.as_ref().map(|c| c.1.clone()).unwrap_or_default();
        let mut f = Field::new(&name, 60);
        f.anchor = 0;
        self.fields.insert(Fid::CollName, f);
        self.open_sheet(Body::Coll { coll, game });
        self.focus_field(Fid::CollName);
    }

    pub fn confirm_delete_collection(&mut self, c: (i64, String)) {
        self.open_sheet(Body::DelColl(c.0, c.1));
    }

    fn confirm_remove_manual(&mut self, id: String) {
        self.open_sheet(Body::DelManual(id));
    }

    // ------------------------------------------------------------ painting

    pub fn paint_sheet(&mut self) {
        let Some(mut s) = self.sheet.take() else { return };
        let (vw, vh) = (self.w, self.h);
        let w = s.body.width(vw, self.lado());
        let iw = w - 2.0 * PAD - 2.0;
        let (arte, no_arte) = if s.body.own_accent() { (pal::DESTAQUE, pal::NO_DESTAQUE) } else { (self.arte, self.no_arte) };
        let mut ops: Vec<Box<dyn Fn(&P)>> = Vec::new();
        let mut hits: Vec<Hit> = Vec::new();
        let mut btns: Vec<Btn> = Vec::new();
        let mut keys: Vec<Key> = Vec::new();
        let hov = self.hover.clone();
        let sc = self.g.scale();
        let g = &self.g;
        let mut y = 0.0f32;
        // the head: title, and on the right the buttons of the background sheet
        let title = match &s.body {
            Body::Bg { id, .. } => tv("bg.title", &[("name", &self.game(id).map(|g| g.name.clone()).unwrap_or_default())]),
            Body::Form(f) if f.art_only => tv("art.title", &[("name", &f.id.as_deref().and_then(|i| self.game(i)).map(|g| g.name.clone()).unwrap_or_default())]),
            Body::Form(f) => match &f.id {
                Some(i) => tv("manual.title.edit", &[("name", &self.game(i).map(|g| g.name.clone()).unwrap_or_else(|| self.fields.get(&Fid::ManualName).map(|f| f.text.clone()).unwrap_or_default()))]),
                None => t("manual.title.add"),
            },
            Body::Coll { coll: Some((_, n)), .. } => tv("coll.rename.title", &[("name", n)]),
            Body::Coll { .. } => t("coll.new"),
            Body::DelColl(..) => t("coll.delete"),
            Body::DelManual(id) => tv("manual.remove.title", &[("name", &self.game(id).map(|g| g.name.clone()).unwrap_or_default())]),
        };
        let mut head_right = 0.0;
        if let Body::Bg { data, .. } = &s.body {
            let mut x = iw;
            let close = t("close");
            let cw = Pill::new(&close, None, Kind::Ghost).small().w(g);
            x -= cw;
            btns.push(Btn { r: R::new(x, 0.0, cw, 34.0), label: close, icon: None, kind: Kind::Ghost, a: A::SheetClose });
            if let Some(Ok(d)) = data {
                if d.custom {
                    let l = t("bg.default");
                    let dw = Pill::new(&l, None, Kind::Ghost).small().w(g);
                    x -= 12.0 + dw;
                    btns.push(Btn { r: R::new(x, 0.0, dw, 34.0), label: l, icon: None, kind: Kind::Ghost, a: A::BgDefault });
                }
            }
            head_right = iw - x + 16.0;
        }
        let tw = iw - head_right;
        let th = g.measure(&title, &h2().wrap(26.0), tw).1.max(34.0);
        {
            let ht = h2().wrap(26.0);
            ops.push(Box::new(move |p| p.text(&title, &ht, R::new(0.0, (34.0f32 - 26.0).max(0.0) / 2.0 * if th > 34.0 { 0.0 } else { 1.0 }, tw, th))));
        }
        y += th + 16.0;
        let status_t = T::new(13.0, 400.0, pal::TEXTO_3).wrap(19.5);
        match &s.body {
            Body::Bg { data, .. } => match data {
                None => {
                    let l = t("bg.loading");
                    let st = status_t.clone();
                    ops.push(Box::new(move |p| p.text(&l, &st, R::new(0.0, y, iw, 19.5))));
                    y += 19.5;
                }
                Some(Err(e)) => {
                    let l = tv("error", &[("e", e)]);
                    let st = status_t.clone();
                    ops.push(Box::new(move |p| p.text(&l, &st, R::new(0.0, y, iw, 40.0))));
                    y += 19.5;
                }
                Some(Ok(d)) => {
                    let cols = (((iw + 12.0) / (240.0 + 12.0)).floor() as usize).max(1);
                    let cw = (iw - 12.0 * (cols as f32 - 1.0)) / cols as f32;
                    let ch = (cw * 31.0 / 96.0).round();
                    let n = d.options.len() + 1;
                    for i in 0..n {
                        let r = R::new((i % cols) as f32 * (cw + 12.0), y + (i / cols) as f32 * (ch + 12.0), cw, ch);
                        if let Some((idx, thumb, kind, cur)) = d.options.get(i).cloned() {
                            let key = Key::new(&thumb, (cw * sc).round() as u32, (ch * sc).round() as u32, true, 0.5);
                            let px = self.images.get(&key);
                            keys.push(key);
                            let a = A::BgPick(idx);
                            let on = hov.as_ref() == Some(&a);
                            let badge = t(&format!("bg.kind.{kind}"));
                            ops.push(Box::new(move |p| {
                                p.rrect(r, 10.0, pal::SUPERFICIE_2);
                                if let Some(px) = &px {
                                    p.image(px, r, 10.0, 1.0);
                                }
                                if cur {
                                    p.stroke(R::new(r.x - 1.0, r.y - 1.0, r.w + 2.0, r.h + 2.0), 11.0, arte, 2.0);
                                } else {
                                    p.stroke(R::new(r.x - 0.5, r.y - 0.5, r.w + 1.0, r.h + 1.0), 10.5, if on { pal::WHITE.a(0.4) } else { pal::BORDA }, 1.0);
                                }
                                let bt = T::new(12.0, 550.0, pal::TEXTO_2);
                                let bw = p.g.text_w(&badge, &bt) + 16.0;
                                let br = R::new(r.x + 8.0, r.bottom() - 8.0 - 22.0, bw, 22.0);
                                p.rrect(br, 11.0, pal::BLACK.a(0.55));
                                p.rrect(br, 11.0, pal::WHITE.a(0.08));
                                p.text(&badge, &bt, R::new(br.x + 8.0, br.y, bw, 22.0));
                            }));
                            hits.push(Hit { r, a });
                        } else {
                            let on = hov.as_ref() == Some(&A::BgOwn);
                            let l = t("bg.own");
                            ops.push(Box::new(move |p| {
                                p.dashed(r, 10.0, pal::BORDA_FORTE, 1.0);
                                p.text(&l, &T::new(13.0, 400.0, if on { pal::TEXTO } else { pal::TEXTO_3 }).center(), r);
                            }));
                            hits.push(Hit { r, a: A::BgOwn });
                        }
                    }
                    y += n.div_ceil(cols) as f32 * (ch + 12.0) - 12.0;
                    if !d.has_key {
                        let l = t("bg.nokey");
                        let nh = g.measure(&l, &note_t(), iw).1;
                        y += 16.0;
                        ops.push(Box::new(move |p| p.text(&l, &note_t(), R::new(0.0, y, iw, nh + 4.0))));
                        y += nh;
                    }
                }
            },
            Body::Form(f) => {
                let focus = self.focus;
                let caret = self.caret_on;
                if !f.art_only {
                    // the program
                    let l = t("manual.exe");
                    ops.push(Box::new(move |p| p.text(&l, &label_t(), R::new(0.0, y, iw, 19.5))));
                    y += 19.5 + 8.0;
                    let bl = if f.exe_path.is_empty() { t("manual.exe.pick") } else { t("manual.exe.change") };
                    let bw = Pill::new(&bl, None, Kind::Ghost).small().w(g);
                    let pr = R::new(0.0, y, iw - 8.0 - bw, 40.0);
                    let path = if f.exe_path.is_empty() { t("manual.exe.none") } else { f.exe_path.clone() };
                    let empty = f.exe_path.is_empty();
                    ops.push(Box::new(move |p| {
                        p.rrect(pr, 20.0, pal::FUNDO);
                        p.stroke(pr, 20.0, pal::BORDA, 1.0);
                        let tt = T::new(13.0, 400.0, if empty { pal::TEXTO_4 } else { pal::TEXTO_2 });
                        let r = R::new(pr.x + 17.0, pr.y, pr.w - 34.0, 40.0);
                        if empty {
                            p.text(&path, &tt, r);
                        } else {
                            // as the page does (direction: rtl): the end of the path stays in sight, flush right
                            let mut tr = tt.clone();
                            tr.align = crate::gfx::Align::Right;
                            p.text_tail(&path, &tr, r);
                        }
                    }));
                    btns.push(Btn { r: R::new(iw - bw, y + 3.0, bw, 34.0), label: bl, icon: None, kind: Kind::Ghost, a: A::ManualPickExe });
                    y += 40.0;
                    if f.exe_missing && f.exe.is_none() {
                        let l = t("manual.exe.missing");
                        let nh = g.measure(&l, &note_t(), iw).1;
                        y += 8.0;
                        ops.push(Box::new(move |p| p.text(&l, &note_t().color(pal::ERRO), R::new(0.0, y, iw, nh + 4.0))));
                        y += nh;
                    }
                    y += 24.0;
                    // name and arguments
                    let colw = (iw - 16.0) / 2.0;
                    for (i, (fid, lk, phk)) in [(Fid::ManualName, "manual.name", "manual.name.placeholder"), (Fid::ManualArgs, "manual.args", "manual.args.placeholder")].into_iter().enumerate() {
                        let x = i as f32 * (colw + 16.0);
                        let l = t(lk);
                        ops.push(Box::new(move |p| p.text(&l, &label_t(), R::new(x, y, colw, 19.5))));
                        let fr = R::new(x, y + 19.5 + 8.0, colw, 40.0);
                        let field = self.fields.get(&fid).cloned().unwrap_or_default();
                        let ph = t(phk);
                        let focused = focus == Some(fid);
                        ops.push(Box::new(move |p| {
                            p.rrect(fr, 20.0, pal::SUPERFICIE);
                            p.stroke(fr, 20.0, if focused { pal::WHITE.a(0.32) } else { pal::BORDA_FORTE }, 1.0);
                            widgets::field_text(p, &field, R::new(fr.x + 17.0, fr.y, fr.w - 34.0, 40.0), &T::new(13.0, 400.0, pal::TEXTO), &ph, focused, caret);
                        }));
                        hits.push(Hit { r: fr, a: A::Field(fid) });
                        self.field_geo.insert(fid, (17.0, colw - 34.0, T::new(13.0, 400.0, pal::TEXTO)));
                    }
                    y += 19.5 + 8.0 + 40.0 + 24.0;
                    let l = t("manual.art");
                    ops.push(Box::new(move |p| p.text(&l, &label_t(), R::new(0.0, y, iw, 19.5))));
                    y += 19.5 + 8.0;
                }
                // the four art slots: 132 | 1fr | 210 | 100
                let mid = (iw - 132.0 - 210.0 - 100.0 - 3.0 * 16.0).max(120.0);
                let widths = [132.0, mid, 210.0, 100.0];
                let ratios = [1.5, 31.0 / 96.0, 1.0 / 3.0, 1.0];
                let mut x = 0.0;
                let mut slots_h: f32 = 0.0;
                for (i, k) in KINDS.iter().enumerate() {
                    let (tw, th) = (widths[i], (widths[i] * ratios[i]).round());
                    let tile = R::new(x, y, tw, th);
                    let src = f.preview.get(*k).cloned().flatten();
                    let base = if src.is_none() { f.base.get(*k).cloned().flatten() } else { None };
                    let contain = i >= 2;
                    let img = src.clone().or(base.clone()).map(|s| {
                        let (kw, kh) = if contain { (tw - 16.0, th - 16.0) } else { (tw, th) };
                        Key::new(&s, (kw * sc).round() as u32, (kh * sc).round() as u32, !contain, 0.5)
                    });
                    let px = img.as_ref().and_then(|k| self.images.get(k));
                    keys.extend(img);
                    let a = A::ArtSlot(k);
                    let on = hov.as_ref() == Some(&a);
                    let (has, is_base) = (src.is_some(), base.is_some());
                    let pick = t("art.pick");
                    let swap = t("art.swap");
                    ops.push(Box::new(move |p| {
                        p.rrect(tile, 10.0, pal::FUNDO);
                        if contain && (has || is_base) {
                            // checkerboard behind logos and icons
                            p.clip(tile);
                            let mut cy = tile.y;
                            let mut row = 0;
                            while cy < tile.bottom() {
                                let mut cx = tile.x + if row % 2 == 0 { 0.0 } else { 8.0 };
                                p.fill(R::new(tile.x, cy, tile.w, 8.0), C::hex(0x121417));
                                while cx < tile.right() {
                                    p.fill(R::new(cx, cy, 8.0, 8.0), C::hex(0x1a1c21));
                                    cx += 16.0;
                                }
                                cy += 8.0;
                                row += 1;
                            }
                            p.unclip();
                        }
                        if let Some(px) = &px {
                            let op = if has { 1.0 } else if on { 0.22 } else { 0.38 };
                            if contain {
                                let (pw, ph) = (px.w as f32 / p.g.scale(), px.h as f32 / p.g.scale());
                                p.image(px, R::new(tile.x + (tile.w - pw) / 2.0, tile.y + (tile.h - ph) / 2.0, pw, ph), 0.0, op);
                            } else {
                                p.image(px, tile, 10.0, op);
                            }
                        }
                        if has || is_base {
                            p.stroke(R::new(tile.x + 0.5, tile.y + 0.5, tile.w - 1.0, tile.h - 1.0), 9.5, if on { pal::WHITE.a(0.4) } else { pal::BORDA }, 1.0);
                        } else {
                            p.dashed(R::new(tile.x + 0.5, tile.y + 0.5, tile.w - 1.0, tile.h - 1.0), 9.5, if on { pal::WHITE.a(0.4) } else { pal::BORDA_FORTE }, 1.0);
                        }
                        let fg = if on { pal::TEXTO } else { pal::TEXTO_4 };
                        if is_base {
                            let st = T::new(12.0, 550.0, pal::TEXTO);
                            let sw = p.g.text_w(&swap, &st) + 20.0 + 14.0 + 4.0;
                            let sr = R::new(tile.x + (tile.w - sw) / 2.0, tile.y + (tile.h - 26.0) / 2.0, sw, 26.0);
                            p.rrect(sr, 13.0, pal::BLACK.a(0.62));
                            p.icon(Icon::Plus, R::new(sr.x + 10.0, sr.y + 6.0, 14.0, 14.0), Ink::Stroke(pal::TEXTO, 1.7));
                            p.text(&swap, &st, R::new(sr.x + 28.0, sr.y, sw - 28.0, 26.0));
                        } else if !has {
                            let pt = T::new(12.0, 400.0, fg).center();
                            let lh = 18.0;
                            let total = 20.0 + 4.0 + lh;
                            let ty = tile.y + (tile.h - total) / 2.0;
                            p.icon(Icon::Plus, R::new(tile.x + (tile.w - 20.0) / 2.0, ty, 20.0, 20.0), Ink::Stroke(fg, 1.7));
                            p.text(&pick, &pt, R::new(tile.x + 4.0, ty + 24.0, tile.w - 8.0, lh));
                        }
                    }));
                    hits.push(Hit { r: tile, a });
                    // caption
                    let cap_y = y + th + 8.0;
                    let b = t(&format!("art.{k}"));
                    let sub = if is_base { t(if f.art_only { "art.from.store" } else { "art.from.auto" }) } else { t(&format!("art.hint.{k}")) };
                    let st = T::new(12.0, 400.0, pal::TEXTO_4).wrap(18.0);
                    let sh = g.measure(&sub, &st, tw).1;
                    let mut ch = 19.5 + 2.0 + sh;
                    let rm = has.then(|| t("art.remove"));
                    if let Some(rm) = &rm {
                        let ra = A::ArtRemove(k);
                        let ron = hov.as_ref() == Some(&ra);
                        let rw = g.text_w(rm, &T::new(12.0, 400.0, pal::TEXTO_3)).ceil();
                        let rr = R::new(x, cap_y + ch + 2.0, rw, 18.0);
                        let rm = rm.clone();
                        ops.push(Box::new(move |p| {
                            let c = if ron { pal::TEXTO } else { pal::TEXTO_3 };
                            p.text(&rm, &T::new(12.0, 400.0, c), rr);
                            p.fill(R::new(rr.x, rr.y + 16.0, rw, 1.0), c);
                        }));
                        hits.push(Hit { r: rr, a: ra });
                        ch += 2.0 + 18.0;
                    }
                    ops.push(Box::new(move |p| {
                        p.text(&b, &T::new(13.0, 550.0, pal::TEXTO_2), R::new(x, cap_y, tw, 19.5));
                        p.text(&sub, &st, R::new(x, cap_y + 21.5, tw, sh + 4.0));
                    }));
                    slots_h = slots_h.max(th + 8.0 + ch);
                    x += tw + 16.0;
                }
                y += slots_h;
                let nt = t(if f.art_only { "art.sub" } else { "manual.art.sub" });
                let nh = g.measure(&nt, &note_t(), iw).1;
                y += 8.0;
                ops.push(Box::new(move |p| p.text(&nt, &note_t(), R::new(0.0, y, iw, nh + 4.0))));
                y += nh + 24.0 + 8.0;
                // foot
                let main = if f.art_only || f.id.is_some() { t("save") } else { t("manual.add") };
                let cancel = t("cancel");
                let cw = Pill::new(&cancel, None, Kind::Ghost).small().w(g);
                let mw = Pill::new(&main, None, Kind::Primary).small().w(g);
                btns.push(Btn { r: R::new(iw - cw, y, cw, 34.0), label: cancel, icon: None, kind: Kind::Ghost, a: A::SheetCancel });
                btns.push(Btn { r: R::new(iw - cw - 12.0 - mw, y, mw, 34.0), label: main, icon: None, kind: Kind::Primary, a: A::ManualSave });
                if !f.art_only && f.id.is_some() {
                    let l = t("manual.remove");
                    let rw = Pill::new(&l, None, Kind::Warn).small().w(g);
                    btns.push(Btn { r: R::new(0.0, y, rw, 34.0), label: l, icon: None, kind: Kind::Warn, a: A::ManualRemove });
                }
                y += 34.0;
            }
            Body::Coll { coll, .. } => {
                let main = if coll.is_some() { t("save") } else { t("coll.create") };
                let cancel = t("cancel");
                let cw = Pill::new(&cancel, None, Kind::Ghost).small().w(g);
                let mw = Pill::new(&main, None, Kind::Primary).small().w(g);
                let fw = iw - 16.0 - mw - cw;
                let fr = R::new(0.0, y, fw, 40.0);
                let field = self.fields.get(&Fid::CollName).cloned().unwrap_or_default();
                let ph = t("coll.placeholder");
                let focused = self.focus == Some(Fid::CollName);
                let caret = self.caret_on;
                ops.push(Box::new(move |p| {
                    p.rrect(fr, 20.0, pal::SUPERFICIE);
                    p.stroke(fr, 20.0, if focused { pal::WHITE.a(0.32) } else { pal::BORDA_FORTE }, 1.0);
                    widgets::field_text(p, &field, R::new(fr.x + 17.0, fr.y, fr.w - 34.0, 40.0), &T::new(13.0, 400.0, pal::TEXTO), &ph, focused, caret);
                }));
                hits.push(Hit { r: fr, a: A::Field(Fid::CollName) });
                self.field_geo.insert(Fid::CollName, (17.0, fw - 34.0, T::new(13.0, 400.0, pal::TEXTO)));
                btns.push(Btn { r: R::new(fw + 8.0, y + 3.0, mw, 34.0), label: main, icon: None, kind: Kind::Primary, a: A::CollSave });
                btns.push(Btn { r: R::new(fw + 16.0 + mw, y + 3.0, cw, 34.0), label: cancel, icon: None, kind: Kind::Ghost, a: A::SheetCancel });
                y += 40.0;
            }
            Body::DelColl(_, name) | Body::DelManual(name) => {
                let msg = match &s.body {
                    Body::DelColl(..) => tv("coll.delete.confirm", &[("name", name)]),
                    _ => t("manual.remove.confirm"),
                };
                let mh = g.measure(&msg, &status_t, iw).1;
                let st = status_t.clone();
                ops.push(Box::new(move |p| p.text(&msg, &st, R::new(0.0, y, iw, mh + 4.0))));
                y += mh + 16.0;
                let main = if matches!(s.body, Body::DelColl(..)) { t("delete") } else { t("manual.remove.do") };
                let mw = Pill::new(&main, None, Kind::Danger).small().w(g);
                let cancel = t("cancel");
                let cw = Pill::new(&cancel, None, Kind::Ghost).small().w(g);
                btns.push(Btn { r: R::new(0.0, y, mw, 34.0), label: main, icon: None, kind: Kind::Danger, a: A::Confirm });
                btns.push(Btn { r: R::new(mw + 12.0, y, cw, 34.0), label: cancel, icon: None, kind: Kind::Ghost, a: A::SheetCancel });
                y += 34.0;
            }
        }
        let content_h = y;
        // place the panel
        let max_h = vh - 140.0;
        let ph = (content_h + 2.0 * PAD + 2.0).min(max_h);
        let pr = R::new(((vw - w) / 2.0).round(), ((vh - ph) / 2.0).round(), w, ph);
        s.panel_r = pr;
        let inner = R::new(pr.x + 1.0 + PAD, pr.y + 1.0 + PAD, iw, ph - 2.0 - 2.0 * PAD);
        self.sheet_scroll.max = (content_h - inner.h).max(0.0);
        self.sheet_scroll.clamp();
        for b in &btns {
            hits.push(Hit { r: b.r, a: b.a.clone() });
        }
        let pills: Vec<(R, String, Option<Icon>, Kind, bool)> = btns.into_iter().map(|b| (b.r, b.label, b.icon, b.kind, hov.as_ref() == Some(&b.a))).collect();
        // scrim, panel, content
        let g = &self.g;
        s.scrim.paint(g, R::new(0.0, 0.0, vw, vh), |p| p.fill(R::new(0.0, 0.0, vw, vh), C(5.0 / 255.0, 6.0 / 255.0, 8.0 / 255.0, 0.7)));
        const SH: f32 = 40.0;
        s.panel.paint(g, R::new(pr.x - SH, pr.y - SH, pr.w + 2.0 * SH, pr.h + 2.0 * SH), |p| {
            let r = R::new(SH, SH, pr.w, pr.h);
            p.soft_shadow(r, 14.0, 40.0, 18.0, 0.6);
            p.rrect(r, 14.0, pal::SUPERFICIE);
            p.stroke(R::new(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0), 13.5, pal::BORDA_FORTE, 1.0);
        });
        let _ = s.clip.0.SetOffset(Vector3::new(g.snap(inner.x), g.snap(inner.y), 0.0));
        let _ = s.clip.0.SetSize(windows_numerics::Vector2::new(inner.w + 40.0, inner.h));
        let blk = s.blk.get_or_insert_with(|| Block::new(g, &s.content.0));
        blk.paint(g, R::new(0.0, 0.0, iw + 2.0, content_h.max(1.0)), |p| {
            for op in &ops {
                op(p);
            }
            for (r, l, icon, kind, h) in &pills {
                let mut pl = Pill::new(l, *icon, *kind).small();
                pl.disabled = false;
                widgets::pill(p, *r, &pl, *h, arte, no_arte);
            }
        });
        s.keys = keys;
        let first = !s.born;
        s.born = true;
        // hits are in content coordinates: moved to the window
        let hits: Vec<Hit> = hits.into_iter().map(|h| Hit { r: h.r.moved(inner.x, inner.y), a: h.a }).collect();
        self.sheet = Some(s);
        self.set_hits("sheet-panel", Region::Sheet, false, None, vec![Hit { r: R::new(0.0, 0.0, vw, vh), a: A::Scrim }, Hit { r: pr, a: A::Block }]);
        self.set_hits("sheet", Region::Sheet, true, Some(inner), hits);
        self.sheet_scrolled();
        if first {
            if let Some(s) = &self.sheet {
                self.g.anim_scalar(&s.scrim.visual(), "Opacity", 0.0, 1.0, 300, 0);
                for v in [s.panel.visual(), s.clip.visual()] {
                    self.g.anim_scalar(&v, "Opacity", 0.0, 1.0, 300, 0);
                }
                let o = s.panel.vis.Offset().unwrap_or_default();
                self.g.anim_vec3(&s.panel.visual(), "Offset", Vector3::new(o.x, o.y + 12.0, 0.0), o, 300);
                let o2 = s.clip.0.Offset().unwrap_or_default();
                self.g.anim_vec3(&s.clip.visual(), "Offset", Vector3::new(o2.x, o2.y + 12.0, 0.0), o2, 300);
            }
        }
    }

    pub fn sheet_scrolled(&mut self) {
        if let Some(s) = &self.sheet {
            s.content.set_offset(&self.g, 0.0, -self.sheet_scroll.y);
        }
    }

    pub fn sheet_picture(&mut self, key: &Key) {
        if self.sheet.as_ref().is_some_and(|s| s.keys.contains(key)) {
            self.dirty.sheet = true;
        }
    }

    // ------------------------------------------------------------ clicks

    pub fn sheet_click(&mut self, a: A) {
        let Some(s) = &self.sheet else { return };
        let h = self.handle.clone();
        match (&s.body, a) {
            (Body::Bg { id, .. }, A::BgPick(i)) => {
                let id = id.clone();
                spawn(move || crate::commands::set_background(h.clone(), h.state(), id, Some(i)).map(Some), |a, r| a.bg_done(r));
            }
            (Body::Bg { id, .. }, A::BgDefault) => {
                let id = id.clone();
                spawn(move || crate::commands::set_background(h.clone(), h.state(), id, None).map(Some), |a, r| a.bg_done(r));
            }
            (Body::Bg { id, .. }, A::BgOwn) => {
                let id = id.clone();
                spawn(move || crate::commands::pick_background(h.clone(), h.state(), id), |a, r| a.bg_done(r));
            }
            (Body::Form(_), A::ManualPickExe) => self.pick_manual("exe"),
            (Body::Form(_), A::ArtSlot(k)) => self.pick_manual(k),
            (Body::Form(_), A::ArtRemove(k)) => {
                if let Some(Sheet { body: Body::Form(f), .. }) = self.sheet.as_mut() {
                    f.art.insert(k.to_string(), String::new());
                    f.preview.insert(k.to_string(), None);
                }
                self.paint_sheet();
            }
            (Body::Form(_), A::ManualSave) => self.save_manual(),
            (Body::Form(f), A::ManualRemove) => {
                if let Some(id) = f.id.clone() {
                    self.confirm_remove_manual(id);
                }
            }
            (Body::Coll { .. }, A::CollSave) => self.save_collection_name(),
            (Body::DelColl(id, _), A::Confirm) => {
                let id = *id;
                spawn(move || crate::commands::delete_collection(h.state(), id).map(|_| ()), |a, r| {
                    if a.shelf_done(r) {
                        a.close_sheet();
                    }
                });
            }
            (Body::DelManual(id), A::Confirm) => {
                let id = id.clone();
                let name = self.game(&id).map(|g| g.name.clone()).unwrap_or_default();
                spawn(
                    {
                        let id = id.clone();
                        move || crate::commands::remove_manual(h.clone(), h.state(), id)
                    },
                    move |a, r| match r {
                        Ok(list) => {
                            a.set_games(list);
                            a.close_sheet();
                            if a.featured.as_deref() == Some(id.as_str()) {
                                a.featured = None;
                            }
                            a.toast(&tv("manual.removed", &[("name", &name)]), false, 3200);
                            if let Some(t) = a.test.as_mut() {
                                t.note("manualLeft", Value::Bool(a.by_id.contains_key(&id)));
                            }
                            if a.view == View::Game {
                                a.show(View::Library, false);
                            } else {
                                a.refresh_visible();
                            }
                        }
                        Err(e) => a.toast(&tv("error", &[("e", &e)]), true, 3200),
                    },
                );
            }
            _ => {}
        }
    }

    fn bg_done(&mut self, r: Result<Option<crate::state::GameView>, String>) {
        match r {
            Ok(Some(v)) => {
                self.update_game(v);
                self.close_sheet();
                self.refresh_visible();
            }
            Ok(None) => {}
            Err(e) => self.toast(&tv("error", &[("e", &e)]), true, 3200),
        }
    }

    /// After a call that changes the collections: true when it worked.
    pub fn shelf_done(&mut self, r: Result<(), String>) -> bool {
        match r {
            Ok(()) => {
                self.reload_shelf();
                self.refresh_visible();
                true
            }
            Err(e) => {
                self.shelf_error(&e);
                false
            }
        }
    }

    fn save_collection_name(&mut self) {
        let Some(Sheet { body: Body::Coll { coll, game }, .. }) = &self.sheet else { return };
        let (coll, game) = (coll.clone(), game.clone());
        let name = self.fields.get(&Fid::CollName).map(|f| f.text.trim().to_string()).unwrap_or_default();
        if name.is_empty() {
            self.toast(&t("coll.empty"), true, 3200);
            return;
        }
        let h = self.handle.clone();
        let n2 = name.clone();
        let g2 = game.clone();
        let is_new = coll.is_none();
        spawn(
            move || match coll {
                Some((id, _)) => crate::commands::rename_collection(h.state(), id, n2).map(|_| ()),
                None => crate::commands::create_collection(h.state(), n2, g2).map(|_| ()),
            },
            move |a, r| {
                if a.shelf_done(r) {
                    a.close_sheet();
                    if let (true, Some(g)) = (is_new, &game) {
                        let gname = a.game(g).map(|g| g.name.clone()).unwrap_or_default();
                        a.toast(&tv("coll.added", &[("name", &gname), ("coll", &name)]), false, 3200);
                    }
                }
            },
        );
    }

    /// The file dialog for the program or a picture (a thread: the window keeps drawing); the test run picks
    /// invented files instead.
    pub fn pick_manual(&mut self, kind: &'static str) {
        let h = self.handle.clone();
        let test = self.test.is_some();
        spawn(
            move || {
                let r = if test { crate::commands::test_pick(h.state(), kind.to_string()).map(Some) } else { crate::commands::pick_file(h.clone(), h.state(), kind.to_string()) };
                r.map(|o| o.map(|p| serde_json::to_value(p).unwrap_or(Value::Null)))
            },
            move |a, r| match r {
                Ok(Some(v)) => a.manual_picked(kind, &v),
                Ok(None) => {}
                Err(e) => a.toast(&manual_error(&e), true, 3200),
            },
        );
    }

    /// A file came back: the program fills the name while the field still holds the last suggestion.
    pub fn manual_picked(&mut self, kind: &str, v: &Value) {
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let name_now = self.fields.get(&Fid::ManualName).map(|f| f.text.clone()).unwrap_or_default();
        let Some(Sheet { body: Body::Form(f), .. }) = self.sheet.as_mut() else { return };
        if kind == "exe" {
            f.exe = Some(s("token"));
            f.exe_path = s("path");
            let suggested = s("name");
            if name_now.trim().is_empty() || name_now == f.suggested {
                self.fields.insert(Fid::ManualName, Field::new(&suggested, 120));
            }
            f.suggested = suggested;
        } else {
            f.art.insert(kind.to_string(), s("token"));
            f.preview.insert(kind.to_string(), Some(s("preview")));
        }
        self.paint_sheet();
    }

    pub fn save_manual(&mut self) {
        let Some(Sheet { body: Body::Form(f), .. }) = &self.sheet else { return };
        let h = self.handle.clone();
        let art = f.art.clone();
        let id = f.id.clone();
        if f.art_only {
            let Some(id) = id else { return };
            spawn(
                move || crate::commands::save_art(h.clone(), h.state(), id, art),
                |a, r| match r {
                    Ok(v) => {
                        a.update_game(v);
                        a.close_sheet();
                        if a.view == View::Game {
                            a.render_game();
                        } else {
                            a.refresh_visible();
                        }
                    }
                    Err(e) => a.toast(&manual_error(&e), true, 3200),
                },
            );
            return;
        }
        let name = self.fields.get(&Fid::ManualName).map(|f| f.text.clone()).unwrap_or_default();
        let args = self.fields.get(&Fid::ManualArgs).map(|f| f.text.clone()).unwrap_or_default();
        if id.is_none() && f.exe.is_none() {
            self.toast(&t("manual.noexe"), true, 3200);
            return;
        }
        if name.trim().is_empty() {
            self.toast(&t("manual.noname"), true, 3200);
            self.focus_field(Fid::ManualName);
            return;
        }
        let form = serde_json::json!({ "name": name, "exe": f.exe, "args": args, "art": art });
        let is_new = id.is_none();
        spawn(
            move || {
                let form: crate::commands::ManualForm = serde_json::from_value(form).map_err(|e| e.to_string())?;
                crate::commands::save_manual(h.clone(), h.state(), id, form)
            },
            move |a, r| match r {
                Ok(v) => {
                    let (vid, vname) = (v.id.clone(), v.name.clone());
                    a.update_game(v);
                    a.close_sheet();
                    if is_new {
                        a.toast(&tv("manual.added", &[("name", &vname)]), false, 3200);
                        a.open_game(&vid);
                    } else if a.view == View::Game {
                        a.render_game();
                    } else {
                        a.refresh_visible();
                    }
                    if let Some(t) = a.test.as_mut() {
                        t.saved(&vid);
                    }
                }
                Err(e) => a.toast(&manual_error(&e), true, 3200),
            },
        );
    }
}
