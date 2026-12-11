//! The page's small parts, drawn the same way everywhere: pills (.pill), the score badge (.score), switches
//! (.switch), segmented buttons (.seg), drop pills (.drop) and text fields (.field / .search).

use crate::app::Field;
use crate::gfx::{pal, Gfx, Icon, Ink, C, P, R, T};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Primary,
    Ghost,
    Running,
    Danger,
    Warn,
}

pub struct Pill<'a> {
    pub label: &'a str,
    pub icon: Option<Icon>,
    pub kind: Kind,
    pub small: bool,
    /// ghost "on" (a favourite): the icon takes the art colour
    pub on: bool,
    pub disabled: bool,
    pub count: Option<usize>,
}

impl<'a> Pill<'a> {
    pub fn new(label: &'a str, icon: Option<Icon>, kind: Kind) -> Pill<'a> {
        Pill { label, icon, kind, small: false, on: false, disabled: false, count: None }
    }
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }
    fn text(&self) -> T {
        T::new(if self.small { 13.0 } else { 15.0 }, 550.0, pal::TEXTO)
    }
    pub fn h(&self) -> f32 {
        if self.small { 34.0 } else { 44.0 }
    }
    pub fn w(&self, g: &Gfx) -> f32 {
        let pad = if self.small { 16.0 } else { 24.0 };
        let mut w = pad * 2.0 + g.text_w(self.label, &self.text());
        if self.icon.is_some() {
            w += 18.0 + 8.0;
        }
        if let Some(n) = self.count {
            w += 8.0 + count_w(g, n);
        }
        if matches!(self.kind, Kind::Ghost | Kind::Running | Kind::Warn) {
            w += 2.0;
        }
        w.ceil()
    }
}

fn count_w(g: &Gfx, n: usize) -> f32 {
    (g.text_w(&n.to_string(), &T::new(12.0, 400.0, pal::TEXTO).tnum()) + 12.0).max(20.0)
}

/// Draws a pill at `r` (its width from `Pill::w`). `arte`/`no_arte` are the screen's accent pair.
pub fn pill(p: &P, r: R, s: &Pill, hover: bool, arte: C, no_arte: C) {
    let rad = r.h / 2.0;
    let mut fg = pal::TEXTO;
    let op = if s.disabled { 0.5 } else { 1.0 };
    let hover = hover && !s.disabled;
    match s.kind {
        Kind::Primary => {
            glow(p, r, rad, 28.0, 8.0, -10.0, arte.a(0.7 * op));
            p.rrect(r, rad, if hover { arte.mix(pal::WHITE, 0.14) } else { arte }.a(op));
            fg = no_arte;
        }
        Kind::Danger => {
            p.rrect(r, rad, pal::ERRO.a(op));
            fg = pal::WHITE;
        }
        Kind::Running => {
            p.rrect(r, rad, C(74.0 / 255.0, 222.0 / 255.0, 128.0 / 255.0, 0.14 * op));
            p.stroke(r, rad, C(74.0 / 255.0, 222.0 / 255.0, 128.0 / 255.0, 0.3 * op), 1.0);
            fg = pal::SUCESSO;
        }
        Kind::Ghost | Kind::Warn => {
            p.rrect(r, rad, pal::WHITE.a(if hover { 0.12 } else { 0.06 } * op));
            let border = if hover {
                if s.kind == Kind::Warn { pal::ERRO.a(0.6) } else { pal::WHITE.a(0.28) }
            } else {
                pal::BORDA_FORTE
            };
            p.stroke(r, rad, border.a(border.3 * op), 1.0);
            if s.kind == Kind::Warn {
                fg = pal::ERRO;
            }
        }
    }
    let fg = fg.a(fg.3 * op);
    let pad = if s.small { 16.0 } else { 24.0 };
    let mut x = r.x + pad + if matches!(s.kind, Kind::Ghost | Kind::Running | Kind::Warn) { 1.0 } else { 0.0 };
    if let Some(ic) = s.icon {
        let ink = match s.kind {
            Kind::Primary | Kind::Running | Kind::Danger => Ink::Fill(fg),
            _ if s.on => Ink::Both(arte.a(op), 1.7),
            _ => Ink::Stroke(fg, 1.7),
        };
        p.icon(ic, R::new(x, r.y + (r.h - 18.0) / 2.0, 18.0, 18.0), ink);
        x += 18.0 + 8.0;
    }
    let ts = s.text().color(fg);
    let tw = p.g.text_w(s.label, &ts);
    p.text(s.label, &ts, R::new(x, r.y, tw + 2.0, r.h));
    x += tw;
    if let Some(n) = s.count {
        let cw = count_w(p.g, n);
        let cr = R::new(x + 8.0, r.y + (r.h - 20.0) / 2.0, cw, 20.0);
        p.rrect(cr, 10.0, pal::WHITE.a(0.14 * op));
        p.text(&n.to_string(), &T::new(12.0, 400.0, fg).tnum().center(), cr);
    }
}

/// box-shadow with a negative spread (the primary pill's glow).
pub fn glow(p: &P, r: R, rad: f32, blur: f32, dy: f32, spread: f32, c: C) {
    let rr = R::new(r.x - spread, r.y - spread, r.w + 2.0 * spread, r.h + 2.0 * spread);
    p.soft_shadow_color(rr, (rad + spread).max(0.0), blur, dy, c);
}

/// The Metacritic badge: 75 and up green, 50 to 74 yellow, under 50 red. Returns its width.
pub fn score_w(g: &Gfx, score: u8, big: bool) -> f32 {
    let t = T::new(if big { 15.0 } else { 13.0 }, 650.0, pal::FUNDO).tnum();
    (g.text_w(&score.to_string(), &t) + 12.0).max(if big { 38.0 } else { 34.0 }).ceil()
}

/// The score badge's colour (Metacritic's bands).
pub fn score_color(score: u8) -> C {
    if score >= 75 { pal::NOTA_HI } else if score >= 50 { pal::NOTA_MID } else { pal::NOTA_LO }
}

pub fn score(p: &P, x: f32, y: f32, score: u8, big: bool) -> R {
    let w = score_w(p.g, score, big);
    let h = if big { 28.0 } else { 26.0 };
    let r = R::new(x, y, w, h);
    let c = score_color(score);
    p.rrect(r, 7.0, c);
    p.text(&score.to_string(), &T::new(if big { 15.0 } else { 13.0 }, 650.0, pal::FUNDO).tnum().center(), r);
    r
}

/// The settings switch (40 x 24).
pub fn switch(p: &P, x: f32, y: f32, on: bool) -> R {
    let r = R::new(x, y, 40.0, 24.0);
    if on {
        p.rrect(r, 12.0, pal::DESTAQUE);
        p.circle(r.x + 3.0 + 16.0 + 8.0, r.y + 12.0, 8.0, pal::NO_DESTAQUE);
    } else {
        p.rrect(r, 12.0, pal::SUPERFICIE_2);
        p.stroke(r, 12.0, pal::BORDA_FORTE, 1.0);
        p.circle(r.x + 3.0 + 8.0, r.y + 12.0, 8.0, pal::TEXTO_3);
    }
    r
}

/// A segmented control: returns each button's rectangle. `h` is the button height (28, or 30 in the library).
pub fn seg_layout(g: &Gfx, x: f32, y: f32, labels: &[String], h: f32, icon_w: Option<f32>) -> (R, Vec<R>) {
    let t = T::new(13.0, 400.0, pal::TEXTO);
    let mut bx = x + 4.0;
    let mut rs = Vec::new();
    for l in labels {
        let w = icon_w.unwrap_or_else(|| (g.text_w(l, &t) + 24.0).ceil());
        rs.push(R::new(bx, y + 4.0, w, h));
        bx += w;
    }
    (R::new(x, y, bx + 4.0 - x, h + 8.0), rs)
}

pub fn seg_bg(p: &P, outer: R) {
    p.rrect(outer, outer.h / 2.0, pal::SUPERFICIE);
    p.stroke(outer, outer.h / 2.0, pal::BORDA, 1.0);
}

pub fn seg_button(p: &P, r: R, label: &str, pressed: bool, hover: bool) {
    if pressed {
        p.rrect(r, r.h / 2.0, pal::SUPERFICIE_2);
    }
    let c = if pressed || hover { pal::TEXTO } else { pal::TEXTO_3 };
    p.text(label, &T::new(13.0, 400.0, c).center(), r);
}

/// A drop pill (.drop): width of the label part and of the clear button when it is on.
pub fn drop_w(g: &Gfx, label: &str, on: bool) -> (f32, f32) {
    let t = T::new(13.0, 500.0, pal::TEXTO);
    let lw = g.text_w(label, &t).min(260.0 - 16.0 - 12.0 - 20.0);
    let main = 16.0 + lw + 6.0 + 14.0 + if on { 4.0 } else { 12.0 };
    (main.ceil() + 2.0, if on { 30.0 } else { 0.0 })
}

pub fn drop(p: &P, r: R, main_w: f32, label: &str, on: bool, hover_main: bool, hover_x: bool) {
    let rad = r.h / 2.0;
    let (bg, border, fg) = if on {
        (Some(pal::TEXTO), pal::TEXTO, pal::FUNDO)
    } else if hover_main {
        (None, pal::WHITE.a(0.3), pal::TEXTO)
    } else {
        (None, pal::BORDA_FORTE, pal::TEXTO_2)
    };
    if let Some(b) = bg {
        p.rrect(r, rad, b);
    }
    p.stroke(r, rad, border, 1.0);
    let t = T::new(13.0, 500.0, fg);
    let lw = p.g.text_w(label, &t).min(260.0 - 16.0 - 12.0 - 20.0);
    p.text(label, &t, R::new(r.x + 17.0, r.y, lw + 1.0, r.h));
    p.icon(Icon::Caret, R::new(r.x + 17.0 + lw + 6.0, r.y + (r.h - 14.0) / 2.0, 14.0, 14.0), Ink::Stroke(fg.a(0.7), 2.0));
    if on {
        let xr = R::new(r.x + main_w, r.y + (r.h - 30.0) / 2.0, 30.0, 30.0);
        p.icon(Icon::X, R::new(xr.x + 8.5, xr.y + 8.5, 13.0, 13.0), Ink::Stroke(fg.a(if hover_x { 1.0 } else { 0.6 }), 2.0));
    }
}

/// The text inside a field, with caret and selection. `r` is the text area (without padding).
pub fn field_text(p: &P, f: &Field, r: R, t: &T, placeholder: &str, focused: bool, caret_on: bool) {
    let shown: String = if f.password { "•".repeat(f.text.chars().count()) } else { f.text.clone() };
    p.clip(r);
    if shown.is_empty() {
        if !placeholder.is_empty() {
            p.text(placeholder, &t.clone().color(pal::TEXTO_4), r);
        }
    } else {
        let off = scroll_for(p.g, &shown, f.caret, t, r.w);
        let (a, b) = (f.caret.min(f.anchor), f.caret.max(f.anchor));
        if focused && a != b {
            let xa = prefix_w(p.g, &shown, a, t);
            let xb = prefix_w(p.g, &shown, b, t);
            p.fill(R::new(r.x + xa - off, r.y + (r.h - 20.0) / 2.0, xb - xa, 20.0), pal::DESTAQUE.a(0.4));
        }
        let mut tt = t.clone();
        tt.ellipsis = false;
        p.text(&shown, &tt, R::new(r.x - off, r.y, 100_000.0, r.h));
    }
    if focused && caret_on {
        let off = if shown.is_empty() { 0.0 } else { scroll_for(p.g, &shown, f.caret, t, r.w) };
        let x = r.x + prefix_w(p.g, &shown, f.caret, t) - off;
        p.fill(R::new(x.round(), r.y + (r.h - 18.0) / 2.0, 1.0, 18.0), pal::TEXTO);
    }
    p.unclip();
}

pub fn prefix_w(g: &Gfx, s: &str, n: usize, t: &T) -> f32 {
    let pre: String = s.chars().take(n).collect();
    let mut tt = t.clone();
    tt.ellipsis = false;
    g.text_w(&pre, &tt)
}

/// How far the text moves left so the caret stays visible.
pub fn scroll_for(g: &Gfx, s: &str, caret: usize, t: &T, w: f32) -> f32 {
    let x = prefix_w(g, s, caret, t);
    (x - w + 2.0).max(0.0)
}

/// The char index nearest to `x` in the field's text.
pub fn index_at(g: &Gfx, f: &Field, t: &T, x: f32, w: f32) -> usize {
    let shown: String = if f.password { "•".repeat(f.text.chars().count()) } else { f.text.clone() };
    let off = scroll_for(g, &shown, f.caret, t, w);
    let x = x + off;
    let n = shown.chars().count();
    let mut best = 0;
    let mut bd = f32::MAX;
    for i in 0..=n {
        let d = (prefix_w(g, &shown, i, t) - x).abs();
        if d < bd {
            bd = d;
            best = i;
        }
    }
    best
}
