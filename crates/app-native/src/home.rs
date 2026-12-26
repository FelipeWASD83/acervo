//! The start screen: the featured game over the whole window (its background crossfades), the title or logo, the
//! facts and the buttons. `Stage` (the crossfading picture with its shade) is shared with the game page.

use crate::app::{beat_text, App, Hit, Region, A};
use crate::fmt;
use crate::gfx::{pal, remove_visual, Block, Gfx, Grad, Icon, Layer, C, R, T};
use crate::i18n::t;
use crate::images::{Images, Key};
use crate::state::GameView;
use crate::widgets::{self, Kind, Pill};
use windows_core::Interface;
use std::sync::atomic::{AtomicU64, Ordering};
use win::UI::Composition::{ContainerVisual, SpriteVisual};
use windows_numerics::{Vector2, Vector3};

static FADE_GEN: AtomicU64 = AtomicU64::new(1);

/// A picture filling a box, that crossfades to the next one (opacity 280 ms, scale 1.02 to 1 in 900 ms), with the
/// shade gradients on top.
#[derive(Default)]
pub struct Stage {
    layer: Option<Layer>,
    front: Option<(String, Key, SpriteVisual)>,
    fading: Vec<(u64, SpriteVisual)>,
    pub want: Option<Key>,
    want_fade: bool,
    shade: Vec<SpriteVisual>,
    shade_sig: String,
    size: (f32, f32),
}

impl Stage {
    pub fn layer(&mut self, g: &Gfx, parent: &ContainerVisual) -> ContainerVisual {
        if self.layer.is_none() {
            let l = Layer::new(g, parent);
            // the pictures never draw outside their box (the 1.02 zoom)
            if let Ok(clip) = g.comp.CreateInsetClip() {
                let _ = l.0.SetClip(&clip);
            }
            self.layer = Some(l);
        }
        self.layer.as_ref().unwrap().0.clone()
    }

    pub fn set_offset(&self, g: &Gfx, x: f32, y: f32) {
        if let Some(l) = &self.layer {
            l.set_offset(g, x, y);
        }
    }

    /// Shows `src` (an art address) filling `w` x `h`; `fade` animates the change.
    pub fn set(&mut self, g: &Gfx, imgs: &mut Images, parent: &ContainerVisual, src: Option<&str>, w: f32, h: f32, fade: bool) {
        let layer = self.layer(g, parent);
        let _ = layer.SetSize(Vector2::new(w, h));
        self.size = (w, h);
        if let Some((_, _, s)) = &self.front {
            let _ = s.SetSize(Vector2::new(w, h));
            let _ = s.SetCenterPoint(Vector3::new(w / 2.0, h / 2.0, 0.0));
        }
        let Some(src) = src else {
            if let Some((_, _, s)) = self.front.take() {
                self.fade_out(g, s, fade);
            }
            self.want = None;
            return;
        };
        let sc = g.scale();
        let key = Key::new(src, (w * sc).round() as u32, (h * sc).round() as u32, true, 0.3);
        let same_src = self.front.as_ref().is_some_and(|(s, _, _)| s == src);
        if same_src && self.front.as_ref().is_some_and(|(_, k, _)| *k == key) {
            self.want = None;
            return;
        }
        // the same picture at a new size comes back silently; another picture crossfades
        self.want_fade = fade && !same_src;
        self.want = Some(key.clone());
        if let Some(px) = imgs.get(&key) {
            self.show(g, &key, &px);
        }
    }

    /// A picture arrived; true when it was this stage's.
    pub fn arrived(&mut self, g: &Gfx, key: &Key, px: Option<&crate::gfx::Pix>) -> bool {
        if self.want.as_ref() != Some(key) {
            return false;
        }
        match px {
            Some(px) => self.show(g, key, px),
            None => self.want = None,
        }
        true
    }

    fn show(&mut self, g: &Gfx, key: &Key, px: &crate::gfx::Pix) {
        let Some(layer) = self.layer.as_ref().map(|l| l.0.clone()) else { return };
        let (w, h) = self.size;
        let s = g.picture_sprite(&layer, px, 0.3);
        // under the shade
        if let Ok(ch) = layer.Children() {
            let _ = ch.Remove(&s);
            let _ = ch.InsertAtBottom(&s);
        }
        let _ = s.SetSize(Vector2::new(w, h));
        let _ = s.SetCenterPoint(Vector3::new(w / 2.0, h / 2.0, 0.0));
        let fade = self.want_fade;
        if fade {
            if let Ok(v) = s.cast::<win::UI::Composition::Visual>() {
                g.anim_scalar(&v, "Opacity", 0.0, 1.0, 280, 0);
                g.anim_vec3(&v, "Scale", Vector3::new(1.02, 1.02, 1.0), Vector3::new(1.0, 1.0, 1.0), 900);
            }
        }
        if let Some((_, _, old)) = self.front.take() {
            self.fade_out(g, old, fade);
        }
        self.front = Some((key.src.clone(), key.clone(), s));
        self.want = None;
    }

    fn fade_out(&mut self, g: &Gfx, s: SpriteVisual, fade: bool) {
        if !fade {
            remove_visual(&s);
            return;
        }
        if let Ok(v) = s.cast::<win::UI::Composition::Visual>() {
            g.anim_scalar(&v, "Opacity", 1.0, 0.0, 280, 0);
        }
        let gen = FADE_GEN.fetch_add(1, Ordering::Relaxed);
        self.fading.push((gen, s));
        // the old picture's memory goes back once it faded
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(320));
            crate::win::post(Box::new(move |a: &mut App| {
                a.home.stage.drop_fading(gen);
                a.gp.stage.drop_fading(gen);
            }));
        });
    }

    pub fn drop_fading(&mut self, gen: u64) {
        self.fading.retain(|(g, s)| {
            if *g == gen {
                remove_visual(s);
                false
            } else {
                true
            }
        });
    }

    /// The gradients over the picture; rebuilt only when they change.
    pub fn shade(&mut self, g: &Gfx, sig: String, grads: Vec<Grad>) {
        let (w, h) = self.size;
        let sig = format!("{sig}|{w}x{h}");
        if sig == self.shade_sig {
            return;
        }
        self.shade_sig = sig;
        for s in self.shade.drain(..) {
            remove_visual(&s);
        }
        let Some(layer) = self.layer.as_ref().map(|l| l.0.clone()) else { return };
        for gr in &grads {
            let s = g.gradient_sprite(&layer, gr);
            let _ = s.SetSize(Vector2::new(w, h));
            self.shade.push(s);
        }
    }

    pub fn has_picture(&self) -> bool {
        self.front.is_some() || self.want.is_some()
    }
}

/// rgba(11, 12, 14, a)
pub fn ink(a: f32) -> C {
    pal::FUNDO.a(a)
}

/// The start screen's shade (app.css .stage-shade): `h` turns the 150px of the top gradient into a fraction.
pub fn home_shade(arte: C, h: f32, art: bool) -> Vec<Grad> {
    if !art {
        return vec![Grad::Radial { c: (0.1, 0.9), r: (0.9, 0.8), stops: vec![(0.0, arte.a(0.22)), (0.7, arte.a(0.0))] }];
    }
    vec![
        Grad::Radial { c: (0.0, 1.0), r: (0.7, 0.6), stops: vec![(0.0, arte.a(0.2)), (0.7, arte.a(0.0))] },
        Grad::Linear { a: (0.0, 1.0), b: (0.0, 0.0), stops: vec![(0.0, ink(0.9)), (0.34, ink(0.3)), (0.55, ink(0.0))] },
        Grad::Linear { a: (0.0, 0.0), b: (1.0, 0.0), stops: vec![(0.0, ink(0.94)), (0.3, ink(0.72)), (0.62, ink(0.18)), (0.8, ink(0.0))] },
        Grad::Linear { a: (0.0, 0.0), b: (0.0, 1.0), stops: vec![(0.0, ink(0.62)), (150.0 / h.max(150.0), ink(0.0))] },
    ]
}

// ---------------------------------------------------------------- the feature block, shared with the game page

pub struct Act {
    pub label: String,
    pub icon: Icon,
    pub kind: Kind,
    pub on: bool,
    pub disabled: bool,
    pub count: Option<usize>,
    pub a: A,
}

impl Act {
    pub fn pill(&self) -> Pill<'_> {
        Pill { label: &self.label, icon: Some(self.icon), kind: self.kind, small: false, on: self.on, disabled: self.disabled, count: self.count }
    }
}

/// The page's actionsHtml(): Play, Favourite and Details (start screen) or Edit/Art, Folder, Background, Organize.
pub fn actions(g: &GameView, details: bool) -> Vec<Act> {
    let id = g.id.clone();
    let mk = |label: String, icon, kind, a| Act { label, icon, kind, on: false, disabled: false, count: None, a };
    let mut v = vec![
        if g.running { mk(t("playing"), Icon::Play, Kind::Running, A::Act("play", id.clone())) } else { mk(t("play"), Icon::Play, Kind::Primary, A::Act("play", id.clone())) },
        Act { on: g.favorite, ..mk(if g.favorite { t("favorited") } else { t("favorite") }, Icon::Heart, Kind::Ghost, A::Act("fav", id.clone())) },
    ];
    if details {
        v.push(mk(t("details"), Icon::Info, Kind::Ghost, A::Act("details", id)));
    } else {
        if acervo_core::model::Source::is_hand_added(g.source) {
            v.push(mk(t("edit"), Icon::Pencil, Kind::Ghost, A::Act("edit", id.clone())));
        } else {
            v.push(mk(t("art.edit"), Icon::Pencil, Kind::Ghost, A::Act("art", id.clone())));
        }
        v.push(Act { disabled: g.install_dir.is_none(), ..mk(t("open.folder"), Icon::Folder, Kind::Ghost, A::Act("folder", id.clone())) });
        v.push(mk(t("change.bg"), Icon::Image, Kind::Ghost, A::Act("bg", id.clone())));
        v.push(Act { count: (!g.collections.is_empty()).then_some(g.collections.len()), ..mk(t("organize"), Icon::Stack, Kind::Ghost, A::Act("organize", id)) });
    }
    v
}

/// Lays pills out left to right, wrapping at `maxw` (gap 12). Returns each pill's rectangle and the height.
pub fn flow(g: &Gfx, acts: &[Act], maxw: f32) -> (Vec<R>, f32) {
    let (mut x, mut y) = (0.0, 0.0);
    let mut out = Vec::new();
    for a in acts {
        let p = a.pill();
        let (w, h) = (p.w(g), p.h());
        if x > 0.0 && x + w > maxw {
            x = 0.0;
            y += h + 12.0;
        }
        out.push(R::new(x, y, w, h));
        x += w + 12.0;
    }
    let h = out.last().map(|r| r.bottom()).unwrap_or(0.0);
    (out, h)
}

pub enum Fact {
    Text(String, String),
    Score(u8),
}

pub fn facts(g: &GameView) -> Vec<Fact> {
    let mut v = vec![Fact::Text(fmt::when(g.last_played), t("last.played"))];
    if g.minutes > 0 {
        v.push(Fact::Text(fmt::played(g.minutes), t("time.played")));
    }
    if let Some(b) = g.size_bytes.filter(|b| *b > 0) {
        v.push(Fact::Text(fmt::size(Some(b)), t("size")));
    }
    let beat = beat_text(g);
    if !beat.is_empty() {
        v.push(Fact::Text(beat, t("beat")));
    }
    if let Some(s) = g.score.filter(|s| *s > 0) {
        v.push(Fact::Score(s));
    }
    v.push(Fact::Text(t(&format!("src.{}", g.source)), g.platform.clone().unwrap_or_else(|| t("source"))));
    v
}

fn fact_b() -> T {
    T::new(20.0, 550.0, pal::TEXTO).spacing(-0.01).tnum()
}

fn fact_s() -> T {
    T::new(12.0, 400.0, pal::TEXTO_3)
}

/// Fact positions (x, y, width) and the height of the facts row.
fn facts_layout(g: &Gfx, fs: &[Fact], maxw: f32) -> (Vec<(f32, f32, f32)>, f32) {
    let (mut x, mut y) = (0.0, 0.0);
    let mut out = Vec::new();
    for (i, f) in fs.iter().enumerate() {
        let (bw, sw) = match f {
            Fact::Text(b, s) => (g.text_w(b, &fact_b()), g.text_w(s, &fact_s())),
            Fact::Score(s) => (widgets::score_w(g, *s, true), g.text_w("Metacritic", &fact_s())),
        };
        let inner = bw.max(sw).ceil();
        let sep = if i > 0 { 25.0 } else { 0.0 };
        let w = inner + sep;
        if x > 0.0 && x + w > maxw {
            x = 0.0;
            y += 50.0 + 8.0;
        }
        out.push((x, y, w));
        x += w + 24.0;
    }
    (out, if fs.is_empty() { 0.0 } else { y + 50.0 })
}

fn paint_facts(p: &crate::gfx::P, fs: &[Fact], lay: &[(f32, f32, f32)], ox: f32, oy: f32) {
    for (i, (f, (x, y, w))) in fs.iter().zip(lay).enumerate() {
        let (x, y) = (ox + x, oy + y);
        let mut cx = x;
        if i > 0 {
            p.fill(R::new(x, y, 1.0, 50.0), pal::BORDA_FORTE);
            cx += 25.0;
        }
        let cw = w - (cx - x);
        match f {
            Fact::Text(b, s) => {
                p.text(b, &fact_b(), R::new(cx, y, cw + 4.0, 30.0));
                p.text(s, &fact_s(), R::new(cx, y + 32.0, cw + 4.0, 18.0));
            }
            Fact::Score(s) => {
                widgets::score(p, cx, y + 1.0, *s, true);
                p.text("Metacritic", &fact_s(), R::new(cx, y + 32.0, cw + 4.0, 18.0));
            }
        }
    }
}

/// --t-titulo: clamp(40px, 4.4vw, 76px)
pub fn title_style(w: f32) -> T {
    let size = (w * 0.044).clamp(40.0, 76.0);
    T::new(size, 650.0, pal::TEXTO).spacing(-0.035).wrap(size * 1.02)
}

#[derive(Default)]
pub struct Home {
    pub stage: Stage,
    layer: Option<Layer>,
    feature: Option<Block>,
    empty: Option<Block>,
    pub logo_key: Option<Key>,
    pub id: Option<String>,
}

impl Home {
    pub fn clear(&mut self) {
        *self = Home::default();
    }
}

/// The logo's box on the start screen: max min(520px, 42vw) x 190px.
pub fn logo_box(w: f32) -> (f32, f32) {
    ((w * 0.42).min(520.0), 190.0)
}

impl App {
    pub fn render_home(&mut self, swap: bool) {
        if self.home.layer.is_none() {
            self.home.layer = Some(Layer::new(&self.g, &self.l_page.0));
        }
        let parent = self.home.layer.as_ref().unwrap().0.clone();
        let game = self.pick_featured().cloned();
        let (w, h) = (self.w, self.h);
        let Some(game) = game else {
            self.home.id = None;
            self.home.stage.set(&self.g, &mut self.images, &parent, None, w, h, false);
            self.home.stage.shade(&self.g, "none".into(), home_shade(pal::DESTAQUE, h, false));
            self.home.feature = None;
            self.drop_owner("home");
            let esq = self.esq();
            let blk = self.home.empty.get_or_insert_with(|| Block::new(&self.g, &parent));
            let st = T::new(20.0, 400.0, pal::TEXTO_2).wrap(30.0);
            let msg = t("home.none");
            let (_, th) = self.g.measure(&msg, &st, 520.0);
            let r = R::new(esq, h - 0.3 * h - th, 520.0, th.ceil() + 2.0);
            blk.paint(&self.g, r, |p| p.text(&msg, &st, R::new(0.0, 0.0, 520.0, th + 2.0)));
            self.ready_now();
            return;
        };
        self.home.empty = None;
        self.set_accent(game.color.as_deref());
        let src = game.art.hero.clone().or_else(|| game.art.cover.clone());
        self.home.stage.set(&self.g, &mut self.images, &parent, src.as_deref(), w, h, true);
        let art = src.is_some();
        self.home.stage.shade(&self.g, format!("{}|{art}", self.arte.key()), home_shade(self.arte, h, art));
        let changed = self.home.id.as_deref() != Some(game.id.as_str());
        self.home.id = Some(game.id.clone());
        self.paint_home_feature();
        if swap && changed {
            if let Some(b) = &self.home.feature {
                let v = b.visual();
                let r = b.r;
                self.g.anim_scalar(&v, "Opacity", 0.0, 1.0, 300, 0);
                self.g.anim_vec3(&v, "Offset", Vector3::new(self.g.snap(r.x), self.g.snap(r.y) + 10.0, 0.0), Vector3::new(self.g.snap(r.x), self.g.snap(r.y), 0.0), 300);
            }
        }
        if !self.home.stage.has_picture() || self.home.stage.want.is_none() {
            self.ready_now();
        }
    }

    pub fn paint_home_feature(&mut self) {
        let Some(id) = self.home.id.clone() else { return };
        let Some(game) = self.game(&id).cloned() else { return };
        let Some(parent) = self.home.layer.as_ref().map(|l| l.0.clone()) else { return };
        let (w, h) = (self.w, self.h);
        let maxw = (w * 0.56).min(760.0);
        let esq = self.esq();
        let g = &self.g;
        // title: the logo (contain in its box) or the name
        let (lw, lh) = logo_box(w);
        let sc = g.scale();
        let logo_key = game.art.logo.as_ref().map(|s| Key::new(s, (lw * sc) as u32, (lh * sc) as u32, false, 1.0));
        let logo_px = logo_key.as_ref().and_then(|k| self.images.get(k));
        let logo_failed = logo_key.as_ref().is_some_and(|k| self.images.failed(k));
        self.home.logo_key = logo_key.clone();
        let ts = title_style(w);
        let (title_h, use_logo) = match (&logo_px, logo_key.is_some() && !logo_failed) {
            (Some(px), _) => (px.h as f32 / sc, true),
            (None, true) => (0.0, true),
            _ => (self.g.measure(&game.name, &ts, maxw).1, false),
        };
        let fs = facts(&game);
        let (flay, fh) = facts_layout(&self.g, &fs, maxw);
        let acts = actions(&game, true);
        let (alay, ah) = flow(&self.g, &acts, maxw);
        let gap = 24.0;
        let total = if title_h > 0.0 { title_h + gap } else { 0.0 } + fh + gap + ah;
        let bottom = (h * 0.11).clamp(56.0, 140.0);
        let top = h - bottom - total;
        const PAD: f32 = 48.0;
        let r = R::new(esq - PAD, top - PAD, maxw + 2.0 * PAD, total + 2.0 * PAD);
        let hov = self.hover.clone();
        let (arte, no_arte) = (self.arte, self.no_arte);
        let name = game.name.clone();
        let blk = self.home.feature.get_or_insert_with(|| Block::new(&self.g, &parent));
        let mut hits = Vec::new();
        let ty = PAD + if title_h > 0.0 { title_h + gap } else { 0.0 };
        let ay = ty + fh + gap;
        for (ar, a) in alay.iter().zip(&acts) {
            if !a.disabled {
                hits.push(Hit { r: ar.moved(r.x + PAD, r.y + ay), a: a.a.clone() });
            }
        }
        let g = &self.g;
        blk.paint(g, r, |p| {
            if use_logo {
                if let Some(px) = &logo_px {
                    let pw = px.w as f32 / sc;
                    let ph = px.h as f32 / sc;
                    let lr = R::new(PAD, PAD, pw, ph);
                    p.image_shadow(px, lr, 24.0, 4.0, 0.5);
                    p.image(px, lr, 0.0, 1.0);
                }
            } else {
                p.text(&name, &ts, R::new(PAD, PAD, maxw, title_h + 4.0));
            }
            paint_facts(p, &fs, &flay, PAD, ty);
            for (ar, a) in alay.iter().zip(&acts) {
                let on = hov.as_ref() == Some(&a.a);
                widgets::pill(p, ar.moved(PAD, ay), &a.pill(), on, arte, no_arte);
            }
        });
        self.set_hits("home", Region::Page, false, None, hits);
    }

    pub fn home_picture(&mut self, key: &Key) {
        if self.view != crate::app::View::Home {
            return;
        }
        let px = self.images.get(key);
        if self.home.stage.arrived(&self.g, key, px.as_deref()) {
            self.ready_now();
        }
        if self.home.logo_key.as_ref() == Some(key) {
            self.paint_home_feature();
        }
    }
}
