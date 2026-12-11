//! The library: the head (title, count, add game, search, the filter bar, cover size, grid or list) and the games,
//! in a grid of covers or a list. Only the cards near the screen exist; each cover is decoded at the size it shows.

use crate::app::{beat_text, cmp_name, game_color, source_label, App, Fid, Hit, Region, A, BARRA, SHOWS, SORTS, STORES};
use crate::fmt;
use crate::gfx::{pal, remove_visual, Block, Gfx, Icon, Ink, Layer, Pix, C, R, T};
use crate::i18n::{t, tv};
use crate::images::Key;
use crate::state::GameView;
use crate::widgets;
use std::collections::HashMap;
use windows_core::Interface;
use win::UI::Composition::{CompositionDrawingSurface, CompositionStretch, ContainerVisual, SpriteVisual};
use windows_numerics::{Vector2, Vector3};

const DAY: i64 = 86400;
pub const LIST_COLS: [(&str, &str); 7] = [("az", "col.name"), ("source", "col.source"), ("played", "col.played"), ("recent", "col.last"), ("size", "col.size"), ("beat", "col.beat"), ("score", "col.score")];
/// Shadow room around a cover's frame.
const FP: f32 = 44.0;

struct Card {
    cont: ContainerVisual,
    frame: SpriteVisual,
    base: Option<Block>,
    pic: Option<Block>,
    over: Option<Block>,
    text: Block,
    key: Option<Key>,
    pos: (f32, f32),
}

impl Drop for Card {
    fn drop(&mut self) {
        remove_visual(&self.cont);
    }
}

struct Row {
    blk: Block,
    key: Option<Key>,
}

#[derive(Default, Clone, Copy)]
pub struct Geo {
    pub x0: f32,
    pub y0: f32,
    pub cols: usize,
    pub cw: f32,
    pub ch: f32,
    pub row_h: f32,
}

#[derive(Default)]
pub struct Lib {
    layer: Option<Layer>,
    head: Option<Block>,
    empty: Option<Block>,
    cards: HashMap<String, Card>,
    rows: HashMap<usize, Row>,
    sticky: Option<Block>,
    list_head_y: f32,
    pub items: Vec<String>,
    pub geo: Geo,
    pub slider: Option<R>,
    pub last_bar: String,
    frames: Option<((i32, i32), CompositionDrawingSurface, CompositionDrawingSurface)>,
    hovered: Option<String>,
    pressed: Option<String>,
    content_h: f32,
    icon_wait: HashMap<Key, String>,
    row_hover: HashMap<usize, bool>,
    pub rows_dirty: bool,
}

impl Lib {
    pub fn clear(&mut self) {
        let bar = std::mem::take(&mut self.last_bar);
        *self = Lib::default();
        self.last_bar = bar;
    }
}

pub fn pass_show(g: &GameView, show: &str) -> bool {
    if show == "hidden" {
        return g.hidden;
    }
    if g.hidden {
        return false;
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    match show {
        "favorites" => g.favorite,
        "playing" => g.running,
        "recent30" => g.last_played.is_some_and(|t| t > 0 && t >= now - 30 * DAY),
        "never" => g.minutes == 0 && g.last_played.is_none_or(|t| t == 0),
        "over10" => g.minutes >= 600,
        _ => true,
    }
}

#[derive(Clone, Default)]
pub struct Over {
    pub show: Option<String>,
    pub store: Option<String>,
    pub genre: Option<String>,
    pub collection: Option<i64>,
}

impl App {
    /// The games that pass every row, with one row replaced by `over` (to count what a choice would give).
    pub fn passing(&self, over: &Over) -> Vec<&GameView> {
        let show = over.show.clone().unwrap_or_else(|| self.show.clone());
        let store = over.store.clone().unwrap_or_else(|| self.store.clone());
        let genre = over.genre.clone().unwrap_or_else(|| self.genre.clone());
        let coll = over.collection.unwrap_or(self.collection);
        let q = self.query.trim().to_lowercase();
        self.games
            .iter()
            .filter(|g| {
                pass_show(g, &show)
                    && (store.is_empty() || g.source == store)
                    && (genre.is_empty() || g.genres.contains(&genre))
                    && (coll == 0 || g.collections.contains(&coll))
                    && (q.is_empty() || g.name.to_lowercase().contains(&q))
            })
            .collect()
    }

    pub fn sorted<'a>(&self, mut list: Vec<&'a GameView>) -> Vec<&'a GameView> {
        let by_name = |a: &GameView, b: &GameView| cmp_name(&a.sort_name, &b.sort_name);
        let sort = self.sort.as_str();
        list.sort_by(|a, b| match sort {
            "played" => b.minutes.cmp(&a.minutes).then_with(|| by_name(a, b)),
            "size" => b.size_bytes.unwrap_or(0).cmp(&a.size_bytes.unwrap_or(0)).then_with(|| by_name(a, b)),
            "score" => b.score.unwrap_or(0).cmp(&a.score.unwrap_or(0)).then_with(|| by_name(a, b)),
            "source" => store_index(a.source).cmp(&store_index(b.source)).then_with(|| by_name(a, b)),
            "recent" => b.last_played.unwrap_or(0).cmp(&a.last_played.unwrap_or(0)).then_with(|| by_name(a, b)),
            _ => by_name(a, b),
        });
        list
    }

    pub fn all_genres(&self) -> Vec<String> {
        let mut v: Vec<String> = Vec::new();
        for g in &self.games {
            for x in &g.genres {
                if !v.contains(x) {
                    v.push(x.clone());
                }
            }
        }
        v.sort_by(|a, b| cmp_name(a, b));
        v
    }

    pub fn available_stores(&self) -> Vec<&'static str> {
        STORES
            .into_iter()
            .filter(|s| match *s {
                "cartucho" => self.has_cartucho || self.games.iter().any(|g| g.source == *s),
                "other" => self.settings.other_enabled || self.games.iter().any(|g| g.source == *s),
                _ => self.games.iter().any(|g| g.source == *s),
            })
            .collect()
    }

    pub fn save_filters(&mut self) {
        let p = serde_json::json!({ "show": self.show, "store": self.store, "genre": self.genre, "collection": self.collection });
        self.save_settings(p);
    }

    /// A stored choice that no longer exists falls back to "everything"; options with nothing in them hide.
    fn visible_shows(&mut self) -> Vec<&'static str> {
        if self.collection != 0 && !self.collections.iter().any(|c| c.id == self.collection) {
            self.collection = 0;
        }
        let genres = self.all_genres();
        if !self.genre.is_empty() && !genres.contains(&self.genre) {
            self.genre.clear();
        }
        let stores = self.available_stores();
        if !self.store.is_empty() && !stores.contains(&self.store.as_str()) {
            self.store.clear();
        }
        let shows: Vec<&'static str> = SHOWS
            .into_iter()
            .filter(|s| *s == "all" || *s == self.show || !self.passing(&Over { show: Some(s.to_string()), store: Some(String::new()), genre: Some(String::new()), collection: Some(0) }).is_empty())
            .collect();
        if !shows.contains(&self.show.as_str()) {
            self.show = "all".into();
        }
        shows
    }

    /// The page's renderLibrary().
    pub fn render_library(&mut self) {
        if self.lib.layer.is_none() {
            self.lib.layer = Some(Layer::new(&self.g, &self.l_page.0));
        }
        let ids: Vec<String> = self.sorted(self.passing(&Over::default())).into_iter().map(|g| g.id.clone()).collect();
        if ids != self.lib.items {
            // the cards are rebuilt in the new order (a card that stays keeps its picture)
            self.lib.rows.clear();
        }
        self.lib.items = ids;
        // a card whose data changed is painted again
        let keep: Vec<String> = self.lib.cards.keys().cloned().collect();
        for id in keep {
            if !self.lib.items.contains(&id) {
                self.lib.cards.remove(&id);
            }
        }
        self.lib.cards.clear();
        self.lib.rows.clear();
        self.paint_library();
    }

    pub fn paint_library(&mut self) {
        let head_h = self.paint_lib_head();
        let n = self.lib.items.len();
        let (esq, lado) = (self.esq(), self.lado());
        let w = self.w - esq - lado;
        let y0 = BARRA + 24.0 + head_h + 32.0;
        let mut hits = Vec::new();
        let content_h;
        if self.lib_view == "grid" {
            let cs = self.cover_size as f32;
            let cols = (((w + 24.0) / (cs + 24.0)).floor() as usize).max(1);
            let cw = ((w - 24.0 * (cols as f32 - 1.0)) / cols as f32).floor();
            let ch = (cw * 1.5).round();
            let row_h = ch + 8.0 + 19.5 + 2.0 + 18.0;
            self.lib.geo = Geo { x0: esq, y0, cols, cw, ch, row_h };
            let rows = n.div_ceil(cols);
            for (i, id) in self.lib.items.iter().enumerate() {
                let (c, r) = (i % cols, i / cols);
                hits.push(Hit { r: R::new(esq + c as f32 * (cw + 24.0), y0 + r as f32 * (row_h + 32.0), cw, row_h), a: A::Card(id.clone()) });
            }
            content_h = y0 + if rows > 0 { rows as f32 * (row_h + 32.0) - 32.0 } else { 0.0 };
            self.lib.sticky = None;
        } else {
            self.lib.geo = Geo { x0: esq, y0, cols: 1, cw: w, ch: 60.0, row_h: 76.0 };
            self.lib.list_head_y = y0;
            let hy = y0 + 44.0 + 4.0;
            for (i, id) in self.lib.items.iter().enumerate() {
                hits.push(Hit { r: R::new(esq, hy + i as f32 * 76.0, w, 76.0), a: A::Row(id.clone()) });
            }
            content_h = hy + n as f32 * 76.0;
        }
        // empty
        let empty_h = if n == 0 {
            let msg = if self.games.is_empty() { t("lib.none") } else { t("lib.none.filter") };
            let st = T::new(15.0, 400.0, pal::TEXTO_3);
            let parent = self.lib.layer.as_ref().unwrap().0.clone();
            let g = &self.g;
            let blk = self.lib.empty.get_or_insert_with(|| Block::new(g, &parent));
            let ey = if self.lib_view == "grid" { y0 } else { y0 + 48.0 };
            blk.paint(g, R::new(esq, ey, w, 22.5 + 96.0), |p| p.text(&msg, &st, R::new(0.0, 48.0, w, 22.5)));
            ey + 22.5 + 96.0
        } else {
            self.lib.empty = None;
            0.0
        };
        self.lib.content_h = content_h.max(empty_h) + 64.0;
        self.set_hits("lib-items", Region::Page, true, None, hits);
        self.scroll.max = (self.lib.content_h - self.h).max(0.0);
        self.scroll.clamp();
        self.library_scrolled();
    }

    /// Paints the head and returns its height (without the 32 under it).
    fn paint_lib_head(&mut self) -> f32 {
        let shows = self.visible_shows();
        let (esq, lado) = (self.esq(), self.lado());
        let w = self.w - esq - lado;
        let g = &self.g;
        let hov = self.hover.clone();
        let mut hits: Vec<Hit> = Vec::new();
        let mut ops: Vec<Box<dyn Fn(&crate::gfx::P)>> = Vec::new();
        let x0 = esq;
        let y0 = BARRA + 24.0;
        // ---- top row: title + count | add game + search
        let title_t = T::new(32.0, 650.0, pal::TEXTO).spacing(-0.025);
        let title = t("nav.library");
        let n = self.lib.items.len();
        let count = if n == 1 { t("game.count1") } else { tv("games.count", &[("n", &n.to_string())]) };
        let count_t = T::new(15.0, 400.0, pal::TEXTO_4).tnum();
        let tw = g.text_w(&title, &title_t).ceil();
        let cw = g.text_w(&count, &count_t).ceil();
        let add_label = t("add.game");
        let add = widgets::Pill::new(&add_label, Some(Icon::Plus), widgets::Kind::Ghost).small();
        let add_w = add.w(g);
        let actions_w = add_w + 12.0 + 300.0;
        let left_w = tw + 12.0 + cw;
        let (ax, ay) = if left_w + 24.0 + actions_w <= w { (w - actions_w, 0.0) } else { (0.0, 35.2 + 16.0) };
        let top_h = if ay > 0.0 { ay + 36.0 } else { 36.0f32.max(35.2) };
        let title_y = if ay > 0.0 { 0.0 } else { (36.0 - 35.2) / 2.0 };
        {
            let (title, count) = (title.clone(), count.clone());
            let (title_t, count_t) = (title_t.clone(), count_t.clone());
            ops.push(Box::new(move |p| {
                p.text(&title, &title_t, R::new(0.0, title_y, tw + 4.0, 35.2));
                // baseline of the count on the title's: 32px and 15px Geist share a baseline about 6px lower
                p.text(&count, &count_t, R::new(tw + 12.0, title_y + 8.5, cw + 4.0, 22.5));
            }));
        }
        let add_r = R::new(ax, ay + 1.0, add_w, 34.0);
        let add_on = hov.as_ref() == Some(&A::AddGame);
        {
            let add_label = add_label.clone();
            ops.push(Box::new(move |p| {
                let pl = widgets::Pill::new(&add_label, Some(Icon::Plus), widgets::Kind::Ghost).small();
                widgets::pill(p, add_r, &pl, add_on, pal::DESTAQUE, pal::NO_DESTAQUE);
            }));
        }
        hits.push(Hit { r: add_r.moved(x0, y0), a: A::AddGame });
        let sr = R::new(ax + add_w + 12.0, ay, 300.0, 36.0);
        let focused = self.focus == Some(Fid::Search);
        let field = self.fields.get(&Fid::Search).cloned().unwrap_or_default();
        let caret = self.caret_on;
        let ph = t("search");
        ops.push(Box::new(move |p| {
            p.rrect(sr, 18.0, pal::SUPERFICIE);
            p.stroke(sr, 18.0, if focused { pal::BORDA_FORTE } else { pal::BORDA }, 1.0);
            p.icon(Icon::Search, R::new(sr.x + 13.0, sr.y + 10.0, 16.0, 16.0), Ink::Stroke(pal::TEXTO_4, 1.8));
            let kt = T::new(11.0, 500.0, pal::TEXTO_4).center();
            let kr = R::new(sr.right() - 9.0 - 20.0, sr.y + 8.5, 20.0, 19.0);
            p.stroke(kr, 5.0, pal::BORDA_FORTE, 1.0);
            p.text("/", &kt, kr);
            widgets::field_text(p, &field, R::new(sr.x + 37.0, sr.y, sr.w - 37.0 - 37.0, 36.0), &T::new(13.0, 400.0, pal::TEXTO), &ph, focused, caret);
        }));
        hits.push(Hit { r: sr.moved(x0, y0), a: A::Field(Fid::Search) });
        self.field_geo.insert(Fid::Search, (37.0, sr.w - 74.0, T::new(13.0, 400.0, pal::TEXTO)));

        // ---- the bar: show seg + drops | sort, size, views
        let by = top_h + 24.0;
        let labels: Vec<String> = shows.iter().map(|s| t(&format!("filter.{s}"))).collect();
        let (seg_outer, seg_btns) = widgets::seg_layout(g, 0.0, 0.0, &labels, 30.0, None);
        let stores = self.available_stores();
        let genres = self.all_genres();
        let coll_name = self.collections.iter().find(|c| c.id == self.collection).map(|c| c.name.clone());
        let mut drops: Vec<(&'static str, String, bool)> = Vec::new();
        if stores.len() > 1 {
            drops.push(("store", if self.store.is_empty() { t("row.store") } else { t(&format!("filter.{}", self.store)) }, !self.store.is_empty()));
        }
        if !genres.is_empty() {
            drops.push(("genre", if self.genre.is_empty() { t("row.genre") } else { self.genre.clone() }, !self.genre.is_empty()));
        }
        drops.push(("collection", coll_name.clone().unwrap_or_else(|| t("row.collection")), coll_name.is_some()));
        // left items: seg, then each drop (gap 12 after the seg, 8 between drops)
        let mut left: Vec<(f32, f32)> = vec![(seg_outer.w, 38.0)];
        let mut dw = Vec::new();
        for (_, label, on) in &drops {
            let (m, x) = widgets::drop_w(g, label, *on);
            dw.push((m, x));
            left.push((m + x, 36.0));
        }
        // right items
        let sort_key = if SORTS.contains(&self.sort.as_str()) { self.sort.clone() } else { "source".into() };
        let sort_lead = format!("{}: ", t("sort.label"));
        let sort_val = t(&format!("sort.{sort_key}"));
        let lead_t = T::new(13.0, 500.0, pal::TEXTO_2);
        let val_t = T::new(13.0, 550.0, pal::TEXTO);
        let sort_w = (16.0 + g.text_w(&sort_lead, &lead_t) + g.text_w(&sort_val, &val_t) + 6.0 + 14.0 + 12.0 + 2.0).ceil();
        let grid_mode = self.lib_view == "grid";
        let mut right: Vec<(f32, f32)> = vec![(sort_w, 36.0)];
        if grid_mode {
            right.push((188.0, 36.0));
        }
        right.push((4.0 + 72.0 + 4.0, 38.0));
        // flow: left group wraps by itself; the right group goes on the last left line when it fits
        let mut pos_left = Vec::new();
        let (mut x, mut y, mut line_h) = (0.0f32, 0.0f32, 38.0f32);
        for (i, (iw, ih)) in left.iter().enumerate() {
            let gap = if i == 0 { 0.0 } else if i == 1 { 12.0 } else { 8.0 };
            if x > 0.0 && x + gap + iw > w {
                x = 0.0;
                y += line_h + 12.0;
                line_h = 38.0;
            } else {
                x += gap;
            }
            pos_left.push((x, y + (38.0 - ih) / 2.0));
            x += iw;
            line_h = line_h.max(*ih);
        }
        let rw: f32 = right.iter().map(|r| r.0).sum::<f32>() + 8.0 * (right.len() as f32 - 1.0);
        let (mut rx, ry) = if x + 24.0 + rw <= w { (w - rw, y) } else { (0.0, y + line_h + 12.0) };
        let bar_h = ry + 38.0;
        let mut pos_right = Vec::new();
        for (iw, ih) in &right {
            pos_right.push((rx, ry + (38.0 - ih) / 2.0));
            rx += iw + 8.0;
        }
        // paint the seg
        let (sx, sy) = pos_left[0];
        let show_now = self.show.clone();
        let seg_items: Vec<(R, String, bool, A)> = seg_btns
            .iter()
            .zip(&labels)
            .zip(&shows)
            .map(|((r, l), s)| (r.moved(sx, by + sy), l.clone(), *s == show_now, A::Show(s)))
            .collect();
        let so = seg_outer.moved(sx, by + sy);
        {
            let items: Vec<(R, String, bool, bool)> = seg_items.iter().map(|(r, l, on, a)| (*r, l.clone(), *on, hov.as_ref() == Some(a))).collect();
            ops.push(Box::new(move |p| {
                widgets::seg_bg(p, so);
                for (r, l, on, h) in &items {
                    widgets::seg_button(p, *r, l, *on, *h);
                }
            }));
        }
        for (r, _, _, a) in &seg_items {
            hits.push(Hit { r: r.moved(x0, y0), a: a.clone() });
        }
        for (i, (key, label, on)) in drops.iter().enumerate() {
            let (px, py) = pos_left[i + 1];
            let (m, xw) = dw[i];
            let r = R::new(px, by + py, m + xw, 36.0);
            let main_a = A::Drop(key);
            let x_a = A::DropX(key);
            let (hm, hx) = (hov.as_ref() == Some(&main_a), hov.as_ref() == Some(&x_a));
            let (label, on) = (label.clone(), *on);
            ops.push(Box::new(move |p| widgets::drop(p, r, m, &label, on, hm || hx, hx)));
            hits.push(Hit { r: R::new(r.x, r.y, m, 36.0).moved(x0, y0), a: main_a });
            if on {
                hits.push(Hit { r: R::new(r.x + m, r.y, xw, 36.0).moved(x0, y0), a: x_a });
            }
        }
        // sort pill (plain)
        let (spx, spy) = pos_right[0];
        let sr2 = R::new(spx, by + spy, sort_w, 36.0);
        let sort_hover = hov.as_ref() == Some(&A::Drop("sort"));
        ops.push(Box::new(move |p| {
            p.rrect(sr2, 18.0, pal::SUPERFICIE);
            if sort_hover {
                p.stroke(sr2, 18.0, pal::WHITE.a(0.3), 1.0);
            }
            let lc = if sort_hover { pal::TEXTO } else { pal::TEXTO_2 };
            let lw = p.g.text_w(&sort_lead, &lead_t);
            p.text(&sort_lead, &lead_t.clone().color(lc), R::new(sr2.x + 17.0, sr2.y, lw + 1.0, 36.0));
            let vw = p.g.text_w(&sort_val, &val_t);
            p.text(&sort_val, &val_t, R::new(sr2.x + 17.0 + lw, sr2.y, vw + 1.0, 36.0));
            p.icon(Icon::Caret, R::new(sr2.x + 17.0 + lw + vw + 6.0, sr2.y + 11.0, 14.0, 14.0), Ink::Stroke(lc.a(0.7), 2.0));
        }));
        hits.push(Hit { r: sr2.moved(x0, y0), a: A::Drop("sort") });
        let mut ri = 1;
        if grid_mode {
            let (zx, zy) = pos_right[1];
            let zr = R::new(zx, by + zy, 188.0, 36.0);
            let v = self.cover_size as f32;
            let frac = (v - 120.0) / 180.0;
            let active = self.dragging_size;
            ops.push(Box::new(move |p| {
                p.rrect(zr, 18.0, pal::SUPERFICIE);
                p.stroke(zr, 18.0, pal::BORDA, 1.0);
                p.icon(Icon::SizeSmall, R::new(zr.x + 13.0, zr.y + 9.0, 18.0, 18.0), Ink::Stroke(pal::TEXTO_3, 1.6));
                let tr = R::new(zr.x + 13.0 + 18.0 + 8.0, zr.y + 16.0, 110.0, 4.0);
                p.rrect(tr, 2.0, pal::SUPERFICIE_2);
                let kx = tr.x + 7.0 + frac * (110.0 - 14.0);
                p.circle(kx, tr.y + 2.0, if active { 8.05 } else { 7.0 }, pal::TEXTO);
                p.icon(Icon::SizeBig, R::new(tr.right() + 8.0, zr.y + 9.0, 18.0, 18.0), Ink::Stroke(pal::TEXTO_3, 1.6));
            }));
            let track = R::new(zr.x + 39.0, zr.y, 110.0, 36.0);
            hits.push(Hit { r: track.moved(x0, y0), a: A::SizeSlider });
            ri = 2;
        }
        let (vx, vy) = pos_right[ri];
        let (vo, vb) = widgets::seg_layout(g, vx, by + vy, &["".into(), "".into()], 30.0, Some(36.0));
        let view_items: Vec<(R, Icon, bool, A)> = vec![(vb[0], Icon::Grid, grid_mode, A::LibMode("grid")), (vb[1], Icon::List, !grid_mode, A::LibMode("list"))];
        {
            let items: Vec<(R, Icon, bool, bool)> = view_items.iter().map(|(r, i, on, a)| (*r, *i, *on, hov.as_ref() == Some(a))).collect();
            ops.push(Box::new(move |p| {
                widgets::seg_bg(p, vo);
                for (r, icon, on, h) in &items {
                    if *on {
                        p.rrect(*r, r.h / 2.0, pal::SUPERFICIE_2);
                    }
                    let c = if *on || *h { pal::TEXTO } else { pal::TEXTO_3 };
                    p.icon(*icon, R::new(r.x + 10.0, r.y + 7.0, 16.0, 16.0), Ink::Stroke(c, 1.6));
                }
            }));
        }
        for (r, _, _, a) in &view_items {
            hits.push(Hit { r: r.moved(x0, y0), a: a.clone() });
        }
        let head_h = by + bar_h;
        let parent = self.lib.layer.as_ref().unwrap().0.clone();
        let blk = self.lib.head.get_or_insert_with(|| Block::new(g, &parent));
        blk.paint(g, R::new(x0, y0, w, head_h), |p| {
            for op in &ops {
                op(p);
            }
        });
        self.set_hits("lib-head", Region::Page, true, None, hits);
        head_h
    }

    /// Creates the cards (or list rows) near the screen and drops the far ones.
    pub fn library_scrolled(&mut self) {
        if let Some(l) = &self.lib.layer {
            l.set_offset(&self.g, 0.0, -self.scroll.y);
        }
        let top = self.scroll.y - self.h * 0.5;
        let bottom = self.scroll.y + self.h * 1.5;
        let geo = self.lib.geo;
        if self.lib_view == "grid" {
            let step = geo.row_h + 32.0;
            let r0 = (((top - geo.y0) / step).floor().max(0.0)) as usize;
            let r1 = (((bottom - geo.y0) / step).ceil().max(0.0)) as usize;
            let (i0, i1) = (r0 * geo.cols, ((r1 + 1) * geo.cols).min(self.lib.items.len()));
            let want: Vec<(usize, String)> = (i0..i1).map(|i| (i, self.lib.items[i].clone())).collect();
            let keep: std::collections::HashSet<&String> = want.iter().map(|(_, id)| id).collect();
            self.lib.cards.retain(|id, _| keep.contains(id));
            for (i, id) in want {
                if !self.lib.cards.contains_key(&id) {
                    self.make_card(i, &id);
                }
            }
        } else {
            self.paint_list_rows(top, bottom);
        }
    }

    fn frame_surfaces(&mut self, cw: f32, ch: f32) -> (CompositionDrawingSurface, CompositionDrawingSurface) {
        let sc = self.g.scale();
        let px = (((cw + 2.0 * FP) * sc).ceil() as i32, ((ch + 2.0 * FP) * sc).ceil() as i32);
        if let Some((k, a, b)) = &self.lib.frames {
            if *k == px {
                return (a.clone(), b.clone());
            }
        }
        let g = &self.g;
        let mk = |hover: bool| {
            let s = g.surface(px.0, px.1);
            g.draw(&s, |p| {
                let r = R::new(FP, FP, cw, ch);
                if hover {
                    widgets::glow(p, r, 10.0, 40.0, 18.0, -16.0, C(0.0, 0.0, 0.0, 0.9));
                    p.rrect(R::new(r.x - 1.0, r.y - 1.0, r.w + 2.0, r.h + 2.0), 11.0, pal::WHITE.a(0.3));
                } else {
                    widgets::glow(p, r, 10.0, 30.0, 10.0, -18.0, C(0.0, 0.0, 0.0, 0.9));
                    p.rrect(R::new(r.x - 1.0, r.y - 1.0, r.w + 2.0, r.h + 2.0), 11.0, pal::BORDA);
                }
                p.rrect(r, 10.0, pal::SUPERFICIE);
            });
            s
        };
        let (a, b) = (mk(false), mk(true));
        self.lib.frames = Some((px, a.clone(), b.clone()));
        (a, b)
    }

    fn make_card(&mut self, i: usize, id: &str) {
        let Some(game) = self.game(id).cloned() else { return };
        let geo = self.lib.geo;
        let (c, r) = (i % geo.cols, i / geo.cols);
        let pos = (geo.x0 + c as f32 * (geo.cw + 24.0), geo.y0 + r as f32 * (geo.row_h + 32.0));
        let (normal, _) = self.frame_surfaces(geo.cw, geo.ch);
        let Some(parent) = self.lib.layer.as_ref().map(|l| l.0.clone()) else { return };
        let g = &self.g;
        let cont = g.container();
        if let Ok(ch) = parent.Children() {
            let _ = ch.InsertAtTop(&cont);
        }
        let _ = cont.SetOffset(Vector3::new(g.snap(pos.0), g.snap(pos.1), 0.0));
        let _ = cont.SetSize(Vector2::new(geo.cw, geo.ch));
        let _ = cont.SetCenterPoint(Vector3::new(geo.cw / 2.0, geo.ch / 2.0, 0.0));
        let frame = g.sprite();
        if let Ok(b) = g.comp.CreateSurfaceBrushWithSurface(&normal) {
            let _ = b.SetStretch(CompositionStretch::None);
            let _ = b.SetHorizontalAlignmentRatio(0.0);
            let _ = b.SetVerticalAlignmentRatio(0.0);
            let _ = b.SetScale(Vector2::new(1.0 / g.scale(), 1.0 / g.scale()));
            let _ = frame.SetBrush(&b);
        }
        let sc = g.scale();
        let _ = frame.SetSize(Vector2::new(geo.cw + 2.0 * FP + 1.0 / sc, geo.ch + 2.0 * FP + 1.0 / sc));
        let _ = frame.SetOffset(Vector3::new(-FP, -FP, 0.0));
        if let Ok(ch) = cont.Children() {
            let _ = ch.InsertAtTop(&frame);
        }
        if let Ok(v) = cont.cast::<win::UI::Composition::Visual>() {
            g.implicit_offset(&v, 240);
        }
        let key = game.art.cover.as_ref().map(|s| Key::new(s, (geo.cw * sc).round() as u32, (geo.ch * sc).round() as u32, true, 0.5));
        let px = key.as_ref().and_then(|k| self.images.get(k));
        let g = &self.g;
        let text = Block::new(g, &parent);
        let mut card = Card { cont, frame, base: None, pic: None, over: None, text, key: key.clone(), pos };
        if px.is_none() {
            card.base = Some(self.namecard_block(&card.cont, &game, geo.cw, geo.ch));
        }
        if let Some(px) = &px {
            card.pic = Some(Self::pic_block(&self.g, &card.cont, px, geo.cw, geo.ch));
        }
        card.over = self.overlay_block(&card.cont, &game, geo.cw, geo.ch);
        self.lib.cards.insert(id.to_string(), card);
        self.paint_card_text(id);
    }

    fn pic_block(g: &Gfx, cont: &ContainerVisual, px: &Pix, cw: f32, ch: f32) -> Block {
        let mut b = Block::new(g, cont);
        b.paint(g, R::new(0.0, 0.0, cw, ch), |p| p.image(px, R::new(0.0, 0.0, cw, ch), 10.0, 1.0));
        b
    }

    /// The card without a cover (.namecard): the game's colour, the store, its icon and the name.
    fn namecard_block(&mut self, cont: &ContainerVisual, game: &GameView, cw: f32, ch: f32) -> Block {
        let sc = self.g.scale();
        let iw = (cw * 0.38).round();
        let icon_key = game.art.icon.as_ref().map(|s| Key::new(s, (iw * sc) as u32, (iw * sc) as u32, false, 0.5));
        let icon = icon_key.as_ref().and_then(|k| self.images.get(k));
        let color = game_color(game).mix(pal::SUPERFICIE, 0.45);
        let small = t(&format!("src.{}", game.source));
        let name = game.name.clone();
        let score_pad = self.sort == "score" && game.score.is_some_and(|s| s > 0);
        let g = &self.g;
        let mut b = Block::new(g, cont);
        b.paint(g, R::new(0.0, 0.0, cw, ch), |p| {
            let r = R::new(0.0, 0.0, cw, ch);
            let (dx, dy) = (160f32.to_radians().sin(), -160f32.to_radians().cos());
            let len = (cw * dx).abs() + (ch * dy).abs();
            let (cx, cy) = (cw / 2.0, ch / 2.0);
            p.linear(r, 10.0, (cx - dx * len / 2.0, cy - dy * len / 2.0), (cx + dx * len / 2.0, cy + dy * len / 2.0), &[(0.0, color), (0.7, C::hex(0x101216))]);
            p.text(&small, &T::new(12.0, 500.0, pal::WHITE.a(0.6)), R::new(16.0, 16.0, cw - 32.0, 18.0));
            if let Some(px) = &icon {
                let ir = R::new((cw - iw) / 2.0, ch * 0.38 - iw / 2.0, iw, iw);
                p.image_shadow(px, ir, 18.0, 6.0, 0.5);
                p.image(px, ir, 0.0, 1.0);
            }
            let nt = T::new(17.0, 600.0, pal::TEXTO).spacing(-0.015).wrap(17.0 * 1.2);
            let nw = cw - 32.0 - if score_pad { 40.0 } else { 0.0 };
            let (_, nh) = p.g.measure(&name, &nt, nw);
            p.text(&name, &nt, R::new(16.0, ch - 16.0 - nh, nw, nh + 2.0));
        });
        if let (Some(_), None) = (&icon_key, &icon) {
            self.lib.icon_wait.insert(icon_key.unwrap(), game.id.clone());
        }
        b
    }

    /// Favourite heart, "playing" badge and the score (when sorting by score), over the cover.
    fn overlay_block(&self, cont: &ContainerVisual, game: &GameView, cw: f32, ch: f32) -> Option<Block> {
        let score = if self.sort == "score" { game.score.filter(|s| *s > 0) } else { None };
        if !game.favorite && !game.running && score.is_none() {
            return None;
        }
        let g = &self.g;
        let mut b = Block::new(g, cont);
        let (fav, live) = (game.favorite, game.running);
        let playing = t("playing");
        b.paint(g, R::new(0.0, 0.0, cw, ch), |p| {
            if fav {
                p.circle(cw - 8.0 - 13.0, 8.0 + 13.0, 13.0, C(11.0 / 255.0, 12.0 / 255.0, 14.0 / 255.0, 0.66));
                p.icon(Icon::Heart, R::new(cw - 8.0 - 20.0, 8.0 + 6.0, 14.0, 14.0), Ink::Fill(pal::DESTAQUE));
            }
            if live {
                let bt = T::new(12.0, 550.0, pal::SUCESSO);
                let bw = p.g.text_w(&playing, &bt) + 16.0;
                let br = R::new(8.0, ch - 8.0 - 22.0, bw, 22.0);
                p.rrect(br, 11.0, C(74.0 / 255.0, 222.0 / 255.0, 128.0 / 255.0, 0.18));
                p.text(&playing, &bt, R::new(br.x + 8.0, br.y, bw, 22.0));
            }
            if let Some(s) = score {
                let w = widgets::score_w(p.g, s, false);
                let r = R::new(cw - 8.0 - w, ch - 8.0 - 26.0, w, 26.0);
                p.soft_shadow(r, 7.0, 14.0, 4.0, 0.8);
                widgets::score(p, r.x, r.y, s, false);
            }
        });
        Some(b)
    }

    fn paint_card_text(&mut self, id: &str) {
        let Some(game) = self.game(id).cloned() else { return };
        let geo = self.lib.geo;
        let hovered = self.lib.hovered.as_deref() == Some(id);
        let Some(card) = self.lib.cards.get_mut(id) else { return };
        let r = R::new(card.pos.0, card.pos.1 + geo.ch + 8.0, geo.cw, 19.5 + 2.0 + 18.0);
        let sub = if game.minutes > 0 { fmt::played(game.minutes) } else { t(&format!("src.{}", game.source)) };
        card.text.paint(&self.g, r, |p| {
            p.text(&game.name, &T::new(13.0, 500.0, if hovered { pal::TEXTO } else { pal::TEXTO_2 }), R::new(0.0, 0.0, geo.cw, 19.5));
            p.text(&sub, &T::new(12.0, 400.0, pal::TEXTO_4).tnum(), R::new(0.0, 21.5, geo.cw, 18.0));
        });
    }

    pub fn card_hover(&mut self, id: &str, on: bool) {
        if on {
            self.lib.hovered = Some(id.to_string());
        } else if self.lib.hovered.as_deref() == Some(id) {
            self.lib.hovered = None;
        }
        let geo = self.lib.geo;
        let frames = self.frame_surfaces(geo.cw, geo.ch);
        if let Some(card) = self.lib.cards.get(id) {
            let _ = card.cont.SetOffset(Vector3::new(self.g.snap(card.pos.0), self.g.snap(card.pos.1) - if on { 3.0 } else { 0.0 }, 0.0));
            if let Ok(b) = self.g.comp.CreateSurfaceBrushWithSurface(if on { &frames.1 } else { &frames.0 }) {
                let _ = b.SetStretch(CompositionStretch::None);
                let _ = b.SetHorizontalAlignmentRatio(0.0);
                let _ = b.SetVerticalAlignmentRatio(0.0);
                let _ = b.SetScale(Vector2::new(1.0 / self.g.scale(), 1.0 / self.g.scale()));
                let _ = card.frame.SetBrush(&b);
            }
        }
        self.paint_card_text(id);
    }

    pub fn card_press(&mut self, id: &str, down: bool) {
        self.lib.pressed = down.then(|| id.to_string());
        if let Some(card) = self.lib.cards.get(id) {
            let lift = if down { 1.0 } else if self.lib.hovered.as_deref() == Some(id) { 3.0 } else { 0.0 };
            let _ = card.cont.SetOffset(Vector3::new(self.g.snap(card.pos.0), self.g.snap(card.pos.1) - lift, 0.0));
            let s = if down { 0.985 } else { 1.0 };
            let _ = card.cont.SetScale(Vector3::new(s, s, 1.0));
        }
    }

    pub fn library_picture(&mut self, key: &Key) {
        // a cover for a card on screen: painted and faded in over the name card
        let ids: Vec<String> = self.lib.cards.iter().filter(|(_, c)| c.key.as_ref() == Some(key) && c.pic.is_none()).map(|(id, _)| id.clone()).collect();
        let px = self.images.get(key);
        let geo = self.lib.geo;
        for id in ids {
            let Some(card) = self.lib.cards.get_mut(&id) else { continue };
            match &px {
                Some(px) => {
                    let b = Self::pic_block(&self.g, &card.cont, px, geo.cw, geo.ch);
                    // under the heart and badges
                    if let (Some(over), Ok(ch)) = (&card.over, card.cont.Children()) {
                        let _ = ch.Remove(&b.vis);
                        let _ = ch.InsertBelow(&b.vis, &over.vis);
                    }
                    self.g.anim_scalar(&b.visual(), "Opacity", 0.0, 1.0, 240, 0);
                    card.pic = Some(b);
                    let id2 = id.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(260));
                        crate::win::post(Box::new(move |a: &mut App| {
                            if let Some(c) = a.lib.cards.get_mut(&id2) {
                                if c.pic.is_some() {
                                    c.base = None;
                                }
                            }
                        }));
                    });
                }
                None => {
                    if card.base.is_none() {
                        if let Some(game) = self.games.get(self.by_id[&id]).cloned() {
                            let cont = card.cont.clone();
                            let b = self.namecard_block(&cont, &game, geo.cw, geo.ch);
                            if let Some(card) = self.lib.cards.get_mut(&id) {
                                card.base = Some(b);
                            }
                        }
                    }
                }
            }
        }
        // an icon for a name card
        if let Some(id) = self.lib.icon_wait.remove(key) {
            let cont = self.lib.cards.get_mut(&id).and_then(|card| {
                card.base = None;
                card.pic.is_none().then(|| card.cont.clone())
            });
            if let Some(cont) = cont {
                {
                    if let Some(game) = self.game(&id).cloned() {
                        let b = self.namecard_block(&cont, &game, geo.cw, geo.ch);
                        if let Some(card) = self.lib.cards.get_mut(&id) {
                            if let Ok(ch) = card.cont.Children() {
                                let _ = ch.Remove(&b.vis);
                                let _ = ch.InsertAbove(&b.vis, &card.frame);
                            }
                            card.base = Some(b);
                        }
                    }
                }
            }
        }
        if self.lib_view == "list" && self.lib.rows.values().any(|r| r.key.as_ref() == Some(key)) {
            let rows: Vec<usize> = self.lib.rows.iter().filter(|(_, r)| r.key.as_ref() == Some(key)).map(|(i, _)| *i).collect();
            for i in rows {
                self.lib.rows.remove(&i);
            }
            let top = self.scroll.y - self.h * 0.5;
            let bottom = self.scroll.y + self.h * 1.5;
            self.paint_list_rows(top, bottom);
        }
    }

    // ------------------------------------------------------------ list

    fn list_cols(&self, w: f32) -> Vec<(f32, f32)> {
        // 40px | minmax(240px, 2.2fr) | 5 x minmax(100px, 1fr) | minmax(64px, .5fr), gap 16, inside 12px padding
        let inner = w - 24.0 - 7.0 * 16.0 - 40.0;
        let fr = inner / (2.2 + 5.0 + 0.5);
        let mut ws = vec![40.0, (2.2 * fr).max(240.0)];
        for _ in 0..5 {
            ws.push(fr.max(100.0));
        }
        ws.push((0.5 * fr).max(64.0));
        let mut x = 12.0;
        ws.into_iter()
            .map(|cw| {
                let r = (x, cw);
                x += cw + 16.0;
                r
            })
            .collect()
    }

    fn paint_list_rows(&mut self, top: f32, bottom: f32) {
        let geo = self.lib.geo;
        let cols = self.list_cols(geo.cw);
        let Some(parent) = self.lib.layer.as_ref().map(|l| l.0.clone()) else { return };
        // the sticky head
        let n = self.lib.items.len();
        if n > 0 {
            let hy = (self.lib.list_head_y - self.scroll.y).max(-8.0) + self.scroll.y;
            let hov = self.hover.clone();
            let sort = self.sort.clone();
            let mut hits = Vec::new();
            let g = &self.g;
            let blk = self.lib.sticky.get_or_insert_with(|| Block::new(g, &parent));
            let mut heads = Vec::new();
            for (i, (key, label)) in LIST_COLS.iter().enumerate() {
                let (x, w) = cols[i + 1];
                let sortable = SORTS.contains(key) || *key == "source";
                let a = A::Head(key);
                let on = sortable && (sort == *key || hov.as_ref() == Some(&a));
                if sortable {
                    let tw = g.text_w(&t(label), &T::new(12.0, 550.0, pal::TEXTO).spacing(0.02)).min(w);
                    hits.push(Hit { r: R::new(geo.x0 + x, hy + 12.0, tw, 18.0), a });
                }
                heads.push((x, w, t(label), on));
            }
            blk.paint(g, R::new(geo.x0, hy, geo.cw, 44.0), |p| {
                p.fill(R::new(0.0, 0.0, geo.cw, 43.0), pal::FUNDO);
                p.fill(R::new(0.0, 43.0, geo.cw, 1.0), pal::BORDA);
                for (x, w, l, on) in &heads {
                    p.text(l, &T::new(12.0, 550.0, if *on { pal::TEXTO } else { pal::TEXTO_4 }).spacing(0.02), R::new(*x, 12.0, *w, 18.0));
                }
            });
            if let Ok(ch) = parent.Children() {
                let _ = ch.Remove(&blk.vis);
                let _ = ch.InsertAtTop(&blk.vis);
            }
            self.set_hits("lib-listhead", Region::Page, true, None, hits);
        } else {
            self.lib.sticky = None;
        }
        let y0 = self.lib.list_head_y + 48.0;
        let i0 = (((top - y0) / 76.0).floor().max(0.0)) as usize;
        let i1 = ((((bottom - y0) / 76.0).ceil().max(0.0)) as usize).min(n);
        self.lib.rows.retain(|i, _| *i >= i0 && *i < i1);
        let hovered_row = match &self.hover {
            Some(A::Row(id)) => Some(id.clone()),
            _ => None,
        };
        let sc = self.g.scale();
        for i in i0..i1 {
            let id = self.lib.items[i].clone();
            let hov = hovered_row.as_deref() == Some(id.as_str());
            let exists = self.lib.rows.contains_key(&i);
            if exists && !self.lib.rows_dirty && self.lib.row_hover.get(&i).copied() == Some(hov) {
                continue;
            }
            let Some(game) = self.game(&id).cloned() else { continue };
            let key = game.art.cover.as_ref().map(|s| Key::new(s, (40.0 * sc).round() as u32, (60.0 * sc).round() as u32, true, 0.5));
            let px = key.as_ref().and_then(|k| self.images.get(k));
            let r = R::new(geo.x0, y0 + i as f32 * 76.0, geo.cw, 76.0);
            let g = &self.g;
            let mut blk = self.lib.rows.remove(&i).map(|r| r.blk).unwrap_or_else(|| Block::new(g, &parent));
            let cols2 = cols.clone();
            blk.paint(g, r, |p| paint_row(p, &game, &cols2, geo.cw, hov, px.as_deref()));
            self.lib.rows.insert(i, Row { blk, key });
            self.lib.row_hover.insert(i, hov);
        }
        self.lib.rows_dirty = false;
        if let Some(s) = &self.lib.sticky {
            if let Ok(ch) = parent.Children() {
                let _ = ch.Remove(&s.vis);
                let _ = ch.InsertAtTop(&s.vis);
            }
        }
    }
}

fn store_index(s: &str) -> usize {
    STORES.iter().position(|x| *x == s).unwrap_or(STORES.len())
}

fn paint_row(p: &crate::gfx::P, g: &GameView, cols: &[(f32, f32)], w: f32, hov: bool, px: Option<&Pix>) {
    if hov {
        p.rrect(R::new(0.0, 0.0, w, 76.0), 10.0, pal::WHITE.a(0.05));
    }
    let c = if hov { pal::TEXTO_2 } else { pal::TEXTO_3 };
    let base = T::new(13.0, 400.0, c);
    let num = base.clone().tnum();
    // thumb
    let tr = R::new(cols[0].0, 8.0, 40.0, 60.0);
    match px {
        Some(px) => {
            p.rrect(R::new(tr.x - 1.0, tr.y - 1.0, 42.0, 62.0), 7.0, pal::BORDA);
            p.image(px, tr, 6.0, 1.0);
        }
        None => {
            p.rrect(R::new(tr.x - 1.0, tr.y - 1.0, 42.0, 62.0), 7.0, pal::BORDA);
            let col = game_color(g).mix(pal::SUPERFICIE, 0.45);
            let (dx, dy) = (160f32.to_radians().sin(), -160f32.to_radians().cos());
            let len = 40.0 * dx.abs() + 60.0 * dy.abs();
            let (cx, cy) = (tr.x + 20.0, tr.y + 30.0);
            p.linear(tr, 6.0, (cx - dx * len / 2.0, cy - dy * len / 2.0), (cx + dx * len / 2.0, cy + dy * len / 2.0), &[(0.0, col), (0.8, C::hex(0x101216))]);
            p.text(&fmt::initials(&g.name), &T::new(11.0, 600.0, pal::TEXTO_2).center(), tr);
        }
    }
    // name with the marks
    let (nx, nw) = cols[1];
    let nt = T::new(15.0, 500.0, pal::TEXTO);
    let mut marks_w = 0.0;
    let playing = t("playing");
    let bt = T::new(12.0, 550.0, pal::SUCESSO);
    if g.favorite {
        marks_w += 8.0 + 13.0;
    }
    if g.running {
        marks_w += 8.0 + p.g.text_w(&playing, &bt) + 16.0;
    }
    let name_w = p.g.text_w(&g.name, &nt).min(nw - marks_w);
    p.text(&g.name, &nt, R::new(nx, 0.0, name_w.max(0.0) + 1.0, 76.0));
    let mut mx = nx + name_w + 8.0;
    if g.favorite {
        p.icon(Icon::Heart, R::new(mx, 31.5, 13.0, 13.0), Ink::Fill(pal::TEXTO));
        mx += 13.0 + 8.0;
    }
    if g.running {
        let bw = p.g.text_w(&playing, &bt) + 16.0;
        let br = R::new(mx, 27.0, bw, 22.0);
        p.rrect(br, 11.0, C(74.0 / 255.0, 222.0 / 255.0, 128.0 / 255.0, 0.18));
        p.text(&playing, &bt, R::new(br.x + 8.0, br.y, bw, 22.0));
    }
    let cells = [
        (source_label(g), false),
        (if g.minutes > 0 { fmt::played(g.minutes) } else { String::new() }, true),
        (g.last_played.filter(|t| *t > 0).map(|t| fmt::when(Some(t))).unwrap_or_default(), false),
        (fmt::size(g.size_bytes), true),
        (beat_text(g), true),
    ];
    for (i, (s, n)) in cells.iter().enumerate() {
        let (x, cw) = cols[i + 2];
        p.text(s, if *n { &num } else { &base }, R::new(x, 0.0, cw, 76.0));
    }
    if let Some(s) = g.score.filter(|s| *s > 0) {
        let (x, _) = cols[7];
        widgets::score(p, x, 25.0, s, false);
    }
}

impl App {
    /// The games the library shows now, in order.
    pub fn games_in_view(&self) -> Vec<&GameView> {
        self.lib.items.iter().filter_map(|id| self.game(id)).collect()
    }

    /// Cards on screen and how many already show their cover (the page's coverImgs).
    pub fn lib_cover_stats(&self) -> serde_json::Value {
        let total = self.lib.cards.len();
        let ok = self.lib.cards.values().filter(|c| c.pic.is_some()).count();
        let with_cover = self.lib.cards.values().filter(|c| c.key.is_some()).count();
        serde_json::json!({ "total": total, "ok": ok, "complete": ok, "decoded": ok, "withCover": with_cover })
    }

    /// Where a filter pill is on screen (for the test's menu photo).
    pub fn lib_drop_rect(&self, key: &'static str) -> R {
        let a = A::Drop(key);
        for set in &self.hits {
            for h in &set.hits {
                if h.a == a {
                    let dy = if set.scroll { self.scroll.y } else { 0.0 };
                    return h.r.moved(0.0, -dy);
                }
            }
        }
        R::new(self.esq(), BARRA + 120.0, 0.0, 0.0)
    }

    /// Dragging the cover size slider: the grid follows at once, the setting is saved 300 ms after it stops.
    pub fn size_drag(&mut self, x: f32) {
        let Some(r) = self.lib.slider else { return };
        let frac = ((x - r.x - 7.0) / (r.w - 14.0)).clamp(0.0, 1.0);
        let v = ((120.0 + frac * 180.0) / 4.0).round() as i64 * 4;
        if v as f32 != self.cover_size as f32 {
            self.cover_size = v as _;
            self.lib.cards.clear();
            self.paint_library();
            self.size_save_at = Some(std::time::Instant::now() + std::time::Duration::from_millis(300));
            crate::win::set_timer(crate::win::TIMER_TOAST, 100);
        }
    }
}

