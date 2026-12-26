//! The menu (right click on a game, the filter pills, Organize): checks, radios, counts, titles and notes.

use crate::app::{spawn, App, Hit, Region, A};
use crate::gfx::{pal, Block, Icon, Ink, R, T};
use crate::i18n::{t, tv};
use crate::library::Over;
use crate::state::GameView;
use tauri::Manager;

#[derive(Clone, Debug)]
pub enum Run {
    Store(String),
    Genre(String),
    Coll(i64),
    NewColl(Option<String>),
    RenameColl(i64),
    DeleteColl(i64),
    Sort(String),
    Play(String),
    Fav(String),
    /// (collection, game, on, x, y, full)
    Toggle(i64, String, bool, f32, f32, bool),
    Edit(String),
    Art(String),
    Hide(String, bool),
}

pub struct Do {
    pub label: String,
    pub icon: Option<Icon>,
    pub check: Option<bool>,
    pub radio: bool,
    pub count: Option<usize>,
    pub bad: bool,
    pub keep: bool,
    pub run: Run,
}

pub enum Item {
    Do(Do),
    Sep,
    Title(String),
    Note(String),
}

pub struct Menu {
    pub items: Vec<Item>,
    pub x: f32,
    pub y: f32,
    pub opener: Option<String>,
    blk: Option<Block>,
}

fn it(label: String, run: Run) -> Do {
    Do { label, icon: None, check: None, radio: false, count: None, bad: false, keep: false, run }
}

fn radio(label: String, on: bool, count: Option<usize>, run: Run) -> Item {
    Item::Do(Do { label, icon: None, check: Some(on), radio: true, count, bad: false, keep: false, run })
}

const LABEL: f32 = 13.0;

impl App {
    pub fn open_menu(&mut self, x: f32, y: f32, items: Vec<Item>, opener: Option<&str>) {
        let new = self.menu.is_none();
        let blk = self.menu.take().and_then(|m| m.blk);
        self.menu = Some(Menu { items, x, y, opener: opener.map(str::to_string), blk });
        self.paint_menu();
        if new {
            if let Some(b) = self.menu.as_ref().and_then(|m| m.blk.as_ref()) {
                self.g.anim_scalar(&b.visual(), "Opacity", 0.0, 1.0, 150, 0);
            }
        }
    }

    pub fn close_menu(&mut self) {
        if self.menu.take().is_some() {
            self.drop_owner("menu");
        }
    }

    pub fn paint_menu(&mut self) {
        let Some(m) = self.menu.as_mut() else { return };
        let g = &self.g;
        let lt = T::new(LABEL, 400.0, pal::TEXTO_2);
        let ct = T::new(12.0, 400.0, pal::TEXTO_4).tnum();
        let nt = T::new(13.0, 400.0, pal::TEXTO_4).wrap(19.5);
        let tt = T::new(12.0, 550.0, pal::TEXTO_4);
        // width: the widest row, between 240 and 360
        let mut cw: f32 = 0.0;
        for i in &m.items {
            if let Item::Do(Do { label, icon, check, count, .. }) = i {
                let lead = if check.is_some() || icon.is_some() { 16.0 + 12.0 } else { 0.0 };
                let cnt = count.map(|n| 12.0 + g.text_w(&n.to_string(), &ct)).unwrap_or(0.0);
                cw = cw.max(12.0 + lead + g.text_w(label, &lt) + cnt + 12.0);
            } else if let Item::Title(s) = i {
                cw = cw.max(24.0 + g.text_w(s, &tt));
            }
        }
        let w = (cw + 12.0 + 2.0).clamp(240.0, 360.0).ceil();
        let iw = w - 12.0 - 2.0;
        let mut rows = Vec::new();
        let mut y = 7.0;
        for i in &m.items {
            let h = match i {
                Item::Do(_) => 36.0,
                Item::Sep => 13.0,
                Item::Title(_) => 8.0 + 18.0 + 4.0,
                Item::Note(s) => 16.0 + g.measure(s, &nt, iw.min(300.0) - 24.0).1,
            };
            rows.push((y, h));
            y += h;
        }
        let h = (y + 7.0).min(self.h - 16.0);
        let x = m.x.min(self.w - w - 8.0).max(8.0);
        let yy = m.y.min(self.h - h - 8.0).max(8.0);
        let r = R::new(x, yy, w, h);
        let hov = self.hover.clone();
        let mut hits = vec![Hit { r, a: A::Block }];
        for (k, (i, (ry, rh))) in m.items.iter().zip(&rows).enumerate() {
            if let Item::Do(_) = i {
                hits.push(Hit { r: R::new(x + 7.0, yy + ry, iw, *rh), a: A::MenuItem(k) });
            }
        }
        const PAD: f32 = 40.0;
        let parent = self.l_top.0.clone();
        let blk = m.blk.get_or_insert_with(|| Block::new(g, &parent));
        let items = &m.items;
        blk.paint(g, R::new(x - PAD, yy - PAD, w + 2.0 * PAD, h + 2.0 * PAD), |p| {
            let rr = R::new(PAD, PAD, w, h);
            crate::widgets::glow(p, rr, 14.0, 48.0, 18.0, -12.0, pal::BLACK.a(0.9));
            p.rrect(rr, 14.0, pal::BLACK.a(0.92));
            p.stroke(rr, 14.0, pal::BORDA_FORTE, 1.0);
            p.clip(rr);
            for (k, (i, (ry, rh))) in items.iter().zip(&rows).enumerate() {
                let row = R::new(PAD + 7.0, PAD + ry, iw, *rh);
                match i {
                    Item::Sep => p.fill(R::new(row.x + 8.0, row.y + 6.0, row.w - 16.0, 1.0), pal::BORDA),
                    Item::Title(s) => p.text(s, &tt, R::new(row.x + 12.0, row.y + 8.0, row.w - 24.0, 18.0)),
                    Item::Note(s) => p.text(s, &nt, R::new(row.x + 12.0, row.y + 8.0, iw.min(300.0) - 24.0, rh - 16.0 + 2.0)),
                    Item::Do(Do { label, icon, check, radio, count, bad, .. }) => {
                        let on = hov.as_ref() == Some(&A::MenuItem(k));
                        if on {
                            p.rrect(row, 8.0, pal::WHITE.a(0.08));
                        }
                        let c = if *bad { pal::ERRO } else if on { pal::TEXTO } else { pal::TEXTO_2 };
                        let mut lx = row.x + 12.0;
                        if let Some(ck) = check {
                            let b = R::new(lx, row.y + 10.0, 16.0, 16.0);
                            if *radio {
                                if *ck {
                                    p.circle(b.x + 8.0, b.y + 8.0, 8.0, pal::TEXTO);
                                    p.circle(b.x + 8.0, b.y + 8.0, 7.0, pal::FUNDO);
                                    p.circle(b.x + 8.0, b.y + 8.0, 4.0, pal::TEXTO);
                                    p.circle(b.x + 8.0, b.y + 8.0, 3.0, pal::TEXTO);
                                } else {
                                    p.ring(b.x + 8.0, b.y + 8.0, 8.0, pal::BORDA_FORTE, 1.0);
                                }
                            } else if *ck {
                                p.rrect(b, 5.0, pal::TEXTO);
                                p.icon(Icon::Check, R::new(b.x + 2.0, b.y + 2.0, 12.0, 12.0), Ink::Stroke(pal::FUNDO, 2.4));
                            } else {
                                p.stroke(b, 5.0, pal::BORDA_FORTE, 1.0);
                            }
                            lx += 16.0 + 12.0;
                        } else if let Some(ic) = icon {
                            p.icon(*ic, R::new(lx, row.y + 10.0, 16.0, 16.0), Ink::Stroke(c, 1.7));
                            lx += 16.0 + 12.0;
                        }
                        let cntw = count.map(|n| 12.0 + p.g.text_w(&n.to_string(), &ct)).unwrap_or(0.0);
                        p.text(label, &lt.clone().color(c), R::new(lx, row.y, row.right() - 12.0 - cntw - lx, 36.0));
                        if let Some(n) = count {
                            let s = n.to_string();
                            let nw = p.g.text_w(&s, &ct);
                            p.text(&s, &ct, R::new(row.right() - 12.0 - nw, row.y, nw + 1.0, 36.0));
                        }
                    }
                }
            }
            p.unclip();
        });
        self.set_hits("menu", Region::Menu, false, None, hits);
    }

    pub fn menu_click(&mut self, k: usize) {
        let Some(m) = &self.menu else { return };
        let Some(Item::Do(Do { run, keep, .. })) = m.items.get(k) else { return };
        let (run, keep) = (run.clone(), *keep);
        if !keep {
            self.close_menu();
        }
        match run {
            Run::Store(s) => {
                self.store = s;
                self.save_filters();
                self.render_library();
            }
            Run::Genre(s) => {
                self.genre = s;
                self.save_filters();
                self.render_library();
            }
            Run::Coll(c) => {
                self.collection = c;
                self.save_filters();
                self.render_library();
            }
            Run::Sort(s) => {
                self.sort = s.clone();
                self.save_settings(serde_json::json!({ "sort": s }));
                self.render_library();
            }
            Run::NewColl(game) => self.ask_collection_name(None, game),
            Run::RenameColl(id) => {
                if let Some(c) = self.collections.iter().find(|c| c.id == id) {
                    let c = (c.id, c.name.clone());
                    self.ask_collection_name(Some(c), None);
                }
            }
            Run::DeleteColl(id) => {
                if let Some(c) = self.collections.iter().find(|c| c.id == id) {
                    let c = (c.id, c.name.clone());
                    self.confirm_delete_collection(c);
                }
            }
            Run::Play(id) => self.act("play", &id, None),
            Run::Fav(id) => self.act("fav", &id, None),
            Run::Edit(id) => self.open_manual(Some(id)),
            Run::Art(id) => self.open_art(&id),
            Run::Hide(id, on) => self.set_hidden(&id, on),
            Run::Toggle(coll, game, on, x, y, full) => {
                let h = self.handle.clone();
                let g2 = game.clone();
                spawn(
                    move || crate::commands::set_collection(h.state(), coll, g2, on).map(|_| ()),
                    move |a, r| {
                        match r {
                            Ok(()) => {
                                a.reload_shelf();
                                a.refresh_visible();
                            }
                            Err(e) => a.shelf_error(&e),
                        }
                        // the menu stays open with the new marks
                        if a.menu.is_some() {
                            a.open_game_menu(&game, x, y, full);
                        }
                    },
                );
            }
        }
    }

    pub fn shelf_error(&mut self, e: &str) {
        let msg = match e {
            "exists" => t("coll.exists"),
            "empty name" => t("coll.empty"),
            _ => tv("error", &[("e", e)]),
        };
        self.toast(&msg, true, 3200);
    }

    /// The filter pills' menus (and the sort), under the pill.
    pub fn open_drop(&mut self, key: &'static str, r: R) {
        let (x, y) = (r.x, r.bottom() + 8.0);
        let mut items = Vec::new();
        match key {
            "store" => {
                items.push(radio(t("all.stores"), self.store.is_empty(), None, Run::Store(String::new())));
                for s in self.available_stores() {
                    let n = self.passing(&Over { store: Some(s.to_string()), ..Default::default() }).len();
                    items.push(radio(t(&format!("filter.{s}")), self.store == s, Some(n), Run::Store(s.to_string())));
                }
            }
            "genre" => {
                items.push(radio(t("all.genres"), self.genre.is_empty(), None, Run::Genre(String::new())));
                for g in self.all_genres() {
                    let n = self.passing(&Over { genre: Some(g.clone()), ..Default::default() }).len();
                    items.push(radio(g.clone(), self.genre == g, Some(n), Run::Genre(g)));
                }
            }
            "collection" => {
                items.push(radio(t("all.collections"), self.collection == 0, None, Run::Coll(0)));
                for c in &self.collections {
                    let n = self.passing(&Over { collection: Some(c.id), ..Default::default() }).len();
                    items.push(radio(c.name.clone(), self.collection == c.id, Some(n), Run::Coll(c.id)));
                }
                if self.collections.is_empty() {
                    items.push(Item::Note(t("coll.none")));
                }
                items.push(Item::Sep);
                items.push(Item::Do(Do { icon: Some(Icon::Plus), ..it(format!("{}…", t("coll.new")), Run::NewColl(None)) }));
                if let Some(c) = self.collections.iter().find(|c| c.id == self.collection) {
                    items.push(Item::Do(it(tv("coll.rename.this", &[("name", &c.name)]), Run::RenameColl(c.id))));
                    items.push(Item::Do(Do { bad: true, ..it(tv("coll.delete.this", &[("name", &c.name)]), Run::DeleteColl(c.id)) }));
                }
            }
            "sort" => {
                for s in crate::app::SORTS {
                    items.push(radio(t(&format!("sort.{s}")), self.sort == s, None, Run::Sort(s.to_string())));
                }
            }
            _ => {}
        }
        self.open_menu(x, y, items, Some(key));
    }

    /// Right click on a game (full) or the Organize button (collections, edit, hide).
    pub fn open_game_menu(&mut self, id: &str, x: f32, y: f32, full: bool) {
        let Some(g) = self.game(id).cloned() else { return };
        let g: GameView = g;
        let mut items = Vec::new();
        if full {
            items.push(Item::Do(Do { icon: Some(Icon::Play), ..it(t("play"), Run::Play(id.into())) }));
            items.push(Item::Do(Do { icon: Some(Icon::Heart), ..it(if g.favorite { t("unfavorite") } else { t("favorite") }, Run::Fav(id.into())) }));
            items.push(Item::Sep);
        }
        items.push(Item::Title(t("row.collection")));
        for c in &self.collections {
            let on = g.collections.contains(&c.id);
            items.push(Item::Do(Do { check: Some(on), keep: true, ..it(c.name.clone(), Run::Toggle(c.id, id.into(), !on, x, y, full)) }));
        }
        items.push(Item::Do(Do { icon: Some(Icon::Plus), ..it(format!("{}…", t("coll.new")), Run::NewColl(Some(id.into()))) }));
        items.push(Item::Sep);
        if acervo_core::model::Source::is_hand_added(g.source) {
            items.push(Item::Do(Do { icon: Some(Icon::Pencil), ..it(format!("{}…", t("edit")), Run::Edit(id.into())) }));
        } else {
            items.push(Item::Do(Do { icon: Some(Icon::Pencil), ..it(format!("{}…", t("art.edit")), Run::Art(id.into())) }));
        }
        items.push(Item::Do(Do {
            icon: Some(if g.hidden { Icon::Eye } else { Icon::EyeOff }),
            ..it(if g.hidden { t("menu.unhide") } else { t("menu.hide") }, Run::Hide(id.into(), !g.hidden))
        }));
        self.open_menu(x, y, items, None);
    }
}
