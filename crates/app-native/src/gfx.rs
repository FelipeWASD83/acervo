//! Drawing: the system compositor (Windows.UI.Composition, composed by the DWM) holds a tree of visuals; each block
//! of the interface is a sprite whose surface Direct2D draws once and again only when that block changes. Direct3D
//! runs on WARP (software) on purpose: on the GPU the video driver alone costs ~110 MB in this process.
//! Everything here works in DIP (CSS pixels); the root visual is scaled by the window's DPI and surfaces are made in
//! physical pixels, so text and pictures stay sharp.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};
use std::collections::HashMap;

use win::Foundation::Size;
use win::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use win::UI::Composition::*;
use win::Win32::Foundation::*;
use win::Win32::Graphics::Direct2D::Common::*;
use win::Win32::Graphics::Direct2D::*;
use win::Win32::Graphics::Direct3D::*;
use win::Win32::Graphics::Direct3D11::*;
use win::Win32::Graphics::DirectWrite::*;
use win::Win32::Graphics::Dxgi::Common::*;
use win::Win32::Graphics::Dxgi::*;
use win::Win32::System::WinRT::Composition::*;
use windows_core::{Interface, PCWSTR, HSTRING};
use windows_numerics::{Matrix3x2, Vector2, Vector3};

const GEIST: &[u8] = include_bytes!("../../../ui/fonts/geist-latin-wght-normal.woff2");

// ---------------------------------------------------------------- geometry and colour

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl R {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> R {
        R { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && py >= self.y && px < self.x + self.w && py < self.y + self.h
    }
    pub fn inset(&self, dx: f32, dy: f32) -> R {
        R::new(self.x + dx, self.y + dy, (self.w - 2.0 * dx).max(0.0), (self.h - 2.0 * dy).max(0.0))
    }
    pub fn moved(&self, dx: f32, dy: f32) -> R {
        R::new(self.x + dx, self.y + dy, self.w, self.h)
    }
    pub fn d2(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
    pub fn intersects(&self, o: &R) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
}

/// Straight (not premultiplied) RGBA, 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct C(pub f32, pub f32, pub f32, pub f32);

impl C {
    pub const fn hex(v: u32) -> C {
        C(((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0, 1.0)
    }
    pub const fn a(self, a: f32) -> C {
        C(self.0, self.1, self.2, a)
    }
    pub fn from_hex_str(s: &str) -> Option<C> {
        crate::fmt::hex(s).map(|(r, g, b)| C(r, g, b, 1.0))
    }
    pub fn d2(&self) -> D2D1_COLOR_F {
        D2D1_COLOR_F { r: self.0, g: self.1, b: self.2, a: self.3 }
    }
    pub fn ui(&self) -> win::UI::Color {
        let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        win::UI::Color { A: b(self.3), R: b(self.0), G: b(self.1), B: b(self.2) }
    }
    pub fn key(&self) -> u32 {
        let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
        (b(self.3) << 24) | (b(self.0) << 16) | (b(self.1) << 8) | b(self.2)
    }
    pub fn svg(&self) -> String {
        let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02x}{:02x}{:02x}", b(self.0), b(self.1), b(self.2))
    }
    /// Mixes towards `o` by `t` (like color-mix in srgb).
    pub fn mix(self, o: C, t: f32) -> C {
        C(self.0 + (o.0 - self.0) * t, self.1 + (o.1 - self.1) * t, self.2 + (o.2 - self.2) * t, self.3 + (o.3 - self.3) * t)
    }
}

/// The palette of app.css (:root).
pub mod pal {
    use super::C;
    pub const FUNDO: C = C::hex(0x0b0c0e);
    pub const SUPERFICIE: C = C::hex(0x15171b);
    pub const SUPERFICIE_2: C = C::hex(0x1d2026);
    pub const TEXTO: C = C::hex(0xf2f3f5);
    pub const TEXTO_2: C = C::hex(0xc9ccd2);
    pub const TEXTO_3: C = C::hex(0x9a9fa8);
    pub const TEXTO_4: C = C::hex(0x7d828c);
    pub const BORDA: C = C(1.0, 1.0, 1.0, 0.08);
    pub const BORDA_FORTE: C = C(1.0, 1.0, 1.0, 0.16);
    pub const DESTAQUE: C = C::hex(0xf2f3f5);
    pub const NO_DESTAQUE: C = C::hex(0x0b0c0e);
    pub const PILULA_PRETA: C = C(0.0, 0.0, 0.0, 0.8);
    pub const ERRO: C = C::hex(0xff6b6b);
    pub const SUCESSO: C = C::hex(0x4ade80);
    pub const NOTA_HI: C = C::hex(0x4ade80);
    pub const NOTA_MID: C = C::hex(0xfacc15);
    pub const NOTA_LO: C = C::hex(0xff6b6b);
    pub const WHITE: C = C(1.0, 1.0, 1.0, 1.0);
    pub const BLACK: C = C(0.0, 0.0, 0.0, 1.0);
    pub const CLEAR: C = C(0.0, 0.0, 0.0, 0.0);
}

// ---------------------------------------------------------------- text styles

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug)]
pub struct T {
    pub size: f32,
    pub weight: f32,
    pub color: C,
    pub align: Align,
    pub wrap: bool,
    /// cut with "…" at the end when it does not fit
    pub ellipsis: bool,
    /// line height in DIP (None = the font's)
    pub line: Option<f32>,
    /// letter spacing in em
    pub spacing: f32,
    /// tabular numbers
    pub tnum: bool,
    /// single line: centred vertically in the rectangle; wrapped text starts at the top
    pub top: bool,
}

impl T {
    pub fn new(size: f32, weight: f32, color: C) -> T {
        T { size, weight, color, align: Align::Left, wrap: false, ellipsis: true, line: None, spacing: 0.0, tnum: false, top: false }
    }
    pub fn center(mut self) -> T {
        self.align = Align::Center;
        self
    }
    pub fn right(mut self) -> T {
        self.align = Align::Right;
        self
    }
    pub fn wrap(mut self, line: f32) -> T {
        self.wrap = true;
        self.ellipsis = false;
        self.line = Some(line);
        self.top = true;
        self
    }
    pub fn spacing(mut self, em: f32) -> T {
        self.spacing = em;
        self
    }
    pub fn tnum(mut self) -> T {
        self.tnum = true;
        self
    }
    pub fn color(mut self, c: C) -> T {
        self.color = c;
        self
    }
    pub fn top(mut self) -> T {
        self.top = true;
        self
    }
    pub fn no_ellipsis(mut self) -> T {
        self.ellipsis = false;
        self
    }
}

// ---------------------------------------------------------------- icons (the same SVG as the page)

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Icon {
    Logo,
    WinMin,
    WinMax,
    WinClose,
    Home,
    Library,
    Settings,
    Play,
    Heart,
    Folder,
    Image,
    Info,
    Back,
    Stack,
    EyeOff,
    Eye,
    Plus,
    Check,
    Caret,
    X,
    Pencil,
    Search,
    SizeSmall,
    SizeBig,
    Grid,
    List,
}

impl Icon {
    fn svg(self) -> (&'static str, &'static str) {
        match self {
            Icon::Logo => ("0 0 24 24", r#"<rect x="3" y="5" width="5" height="14" rx="1.5"/><rect x="9.5" y="3" width="5" height="16" rx="1.5"/><rect x="16" y="6" width="5" height="13" rx="1.5"/><rect x="2" y="20" width="20" height="1.6" rx=".8"/>"#),
            Icon::WinMin => ("0 0 12 12", r#"<path d="M1 6h10"/>"#),
            Icon::WinMax => ("0 0 12 12", r#"<rect x="1.5" y="1.5" width="9" height="9" rx="1"/>"#),
            Icon::WinClose => ("0 0 12 12", r#"<path d="M2 2l8 8M10 2l-8 8"/>"#),
            Icon::Home => ("0 0 24 24", r#"<path d="M4 10.5 12 4l8 6.5V19a1 1 0 0 1-1 1h-4.5v-5.5h-5V20H5a1 1 0 0 1-1-1Z"/>"#),
            Icon::Library => ("0 0 24 24", r#"<rect x="4" y="4" width="6.5" height="6.5" rx="1.6"/><rect x="13.5" y="4" width="6.5" height="6.5" rx="1.6"/><rect x="4" y="13.5" width="6.5" height="6.5" rx="1.6"/><rect x="13.5" y="13.5" width="6.5" height="6.5" rx="1.6"/>"#),
            Icon::Settings => ("0 0 24 24", r#"<path d="M12 15.2a3.2 3.2 0 1 0 0-6.4 3.2 3.2 0 0 0 0 6.4Z"/><path d="M19.4 13.5a7.6 7.6 0 0 0 0-3l2-1.6-2-3.4-2.4 1a7.5 7.5 0 0 0-2.6-1.5L14 2.5h-4l-.4 2.5A7.5 7.5 0 0 0 7 6.5l-2.4-1-2 3.4 2 1.6a7.6 7.6 0 0 0 0 3l-2 1.6 2 3.4 2.4-1a7.5 7.5 0 0 0 2.6 1.5l.4 2.5h4l.4-2.5a7.5 7.5 0 0 0 2.6-1.5l2.4 1 2-3.4Z"/>"#),
            Icon::Play => ("0 0 24 24", r#"<path d="M7 4.8v14.4a1 1 0 0 0 1.5.86l11.6-7.2a1 1 0 0 0 0-1.72L8.5 3.94A1 1 0 0 0 7 4.8Z"/>"#),
            Icon::Heart => ("0 0 24 24", r#"<path d="M12 20s-7.5-4.6-7.5-10.2A4.3 4.3 0 0 1 12 7.3a4.3 4.3 0 0 1 7.5 2.5C19.5 15.4 12 20 12 20Z"/>"#),
            Icon::Folder => ("0 0 24 24", r#"<path d="M3.5 7.5a2 2 0 0 1 2-2h4l2 2h7a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2Z"/>"#),
            Icon::Image => ("0 0 24 24", r#"<rect x="3.5" y="5" width="17" height="14" rx="2"/><circle cx="9" cy="10" r="1.6"/><path d="m4 17 5-4.5 4 3.5 3-2.5 4 3.5"/>"#),
            Icon::Info => ("0 0 24 24", r#"<circle cx="12" cy="12" r="8.5"/><path d="M12 11v5M12 8h.01"/>"#),
            Icon::Back => ("0 0 24 24", r#"<path d="M15 5l-7 7 7 7"/>"#),
            Icon::Stack => ("0 0 24 24", r#"<path d="M12 4 3.5 8.5 12 13l8.5-4.5Z"/><path d="m3.5 12.5 8.5 4.5 8.5-4.5"/><path d="m3.5 16.5 8.5 4.5 8.5-4.5"/>"#),
            Icon::EyeOff => ("0 0 24 24", r#"<path d="M3 3l18 18"/><path d="M10.6 6.2A9.6 9.6 0 0 1 12 6c5.5 0 9 6 9 6a15.7 15.7 0 0 1-2.9 3.6M6.4 7.6C4.2 9.2 3 12 3 12s3.5 6 9 6a8.6 8.6 0 0 0 3.6-.8"/><path d="M9.9 9.9a3 3 0 0 0 4.2 4.2"/>"#),
            Icon::Eye => ("0 0 24 24", r#"<path d="M3 12s3.5-6 9-6 9 6 9 6-3.5 6-9 6-9-6-9-6Z"/><circle cx="12" cy="12" r="2.8"/>"#),
            Icon::Plus => ("0 0 24 24", r#"<path d="M12 5v14M5 12h14"/>"#),
            Icon::Check => ("0 0 24 24", r#"<path d="m5 12.5 4.5 4.5L19 7.5"/>"#),
            Icon::Caret => ("0 0 24 24", r#"<path d="m7 10 5 5 5-5"/>"#),
            Icon::X => ("0 0 24 24", r#"<path d="M7 7l10 10M17 7 7 17"/>"#),
            Icon::Pencil => ("0 0 24 24", r#"<path d="M4.5 19.5h4l10-10a2.8 2.8 0 0 0-4-4l-10 10Z"/><path d="m13.5 6.5 4 4"/>"#),
            Icon::Search => ("0 0 24 24", r#"<circle cx="11" cy="11" r="6.5"/><path d="m16 16 4.5 4.5"/>"#),
            Icon::SizeSmall => ("0 0 24 24", r#"<rect x="7" y="9" width="4" height="6" rx="1"/><rect x="13" y="9" width="4" height="6" rx="1"/>"#),
            Icon::SizeBig => ("0 0 24 24", r#"<rect x="4" y="5" width="7" height="14" rx="1.6"/><rect x="13" y="5" width="7" height="14" rx="1.6"/>"#),
            Icon::Grid => ("0 0 24 24", r#"<rect x="4" y="4" width="6.5" height="6.5" rx="1.4"/><rect x="13.5" y="4" width="6.5" height="6.5" rx="1.4"/><rect x="4" y="13.5" width="6.5" height="6.5" rx="1.4"/><rect x="13.5" y="13.5" width="6.5" height="6.5" rx="1.4"/>"#),
            Icon::List => ("0 0 24 24", r#"<path d="M9 6.5h11M9 12h11M9 17.5h11"/><circle cx="5" cy="6.5" r="1.2"/><circle cx="5" cy="12" r="1.2"/><circle cx="5" cy="17.5" r="1.2"/>"#),
        }
    }
}

/// How an icon is painted (the page's CSS per place: fill, or stroke with a width).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ink {
    Fill(C),
    Stroke(C, f32),
    /// stroke and fill (the "on" heart)
    Both(C, f32),
}

// ---------------------------------------------------------------- pictures

/// Decoded BGRA pixels, premultiplied, at the size they are shown.
pub struct Pix {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}

impl Pix {
    pub fn bytes(&self) -> usize {
        self.bgra.len()
    }
}

/// Decodes `path` and fits it into `w` x `h` pixels: `cover` crops to fill (focus is `fy`, 0 top .. 1 bottom, like
/// object-position), otherwise it keeps the whole picture inside (contain).
pub fn decode(path: &std::path::Path, w: u32, h: u32, cover: bool, fy: f32) -> Option<Pix> {
    let img = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    Some(fit(img, w, h, cover, fy))
}

/// Fits the picture into `w` x `h`. The pixels are premultiplied and put in BGRA order on the source (smaller than the
/// result in the common case of a background stretched to the window), then resized with a bilinear filter by
/// fast_image_resize (SIMD, fixed point, no float copy of the source). The `image` crate's resize did the same in
/// ~85 ms for a background at 3440 x 1440, most of the time the window took to show its first screen.
pub fn fit(img: image::DynamicImage, w: u32, h: u32, cover: bool, fy: f32) -> Pix {
    use fast_image_resize::{images::Image, pixels::PixelType, FilterType, ResizeAlg, ResizeOptions, Resizer};
    let (iw, ih) = (img.width().max(1), img.height().max(1));
    let (w, h) = (w.max(1), h.max(1));
    let (crop, tw, th) = if cover {
        let s = (w as f32 / iw as f32).max(h as f32 / ih as f32);
        let (sw, sh) = (((w as f32) / s).round().clamp(1.0, iw as f32) as u32, ((h as f32) / s).round().clamp(1.0, ih as f32) as u32);
        let x0 = (iw - sw) / 2;
        let y0 = (((ih - sh) as f32) * fy).round() as u32;
        ((x0, y0, sw, sh), w, h)
    } else {
        let s = (w as f32 / iw as f32).min(h as f32 / ih as f32);
        ((0, 0, iw, ih), ((iw as f32) * s).round().max(1.0) as u32, ((ih as f32) * s).round().max(1.0) as u32)
    };
    let mut v = img.into_rgba8().into_raw();
    for px in v.chunks_exact_mut(4) {
        let a = px[3] as u32;
        let (r, g, b) = (px[0] as u32, px[1] as u32, px[2] as u32);
        px[0] = ((b * a + 127) / 255) as u8;
        px[1] = ((g * a + 127) / 255) as u8;
        px[2] = ((r * a + 127) / 255) as u8;
    }
    if crop == (0, 0, iw, ih) && (tw, th) == (iw, ih) {
        return Pix { w: tw, h: th, bgra: v };
    }
    let opts = ResizeOptions::new()
        .resize_alg(ResizeAlg::Convolution(FilterType::Bilinear))
        .use_alpha(false)
        .crop(crop.0 as f64, crop.1 as f64, crop.2 as f64, crop.3 as f64);
    let mut dst = Image::new(tw, th, PixelType::U8x4);
    match Image::from_vec_u8(iw, ih, v, PixelType::U8x4) {
        Ok(src) if Resizer::new().resize(&src, &mut dst, &opts).is_ok() => Pix { w: tw, h: th, bgra: dst.into_vec() },
        _ => Pix { w: tw, h: th, bgra: vec![0; tw as usize * th as usize * 4] },
    }
}

// ---------------------------------------------------------------- the device

pub struct Gfx {
    pub comp: Compositor,
    pub gdev: CompositionGraphicsDevice,
    pub d3d: ID3D11Device,
    pub dw: IDWriteFactory7,
    fonts: IDWriteFontCollection2,
    formats: RefCell<HashMap<(u32, u32), IDWriteTextFormat3>>,
    svgs: RefCell<HashMap<(Icon, u32, u32, u32), ID2D1SvgDocument>>,
    pub scale: Cell<f32>,
    pub easing: CompositionEasingFunction,
}

fn d3d_warp() -> windows_core::Result<ID3D11Device> {
    let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_0];
    let mut dev = None;
    let gpu = std::env::var("ACERVO_RENDER").is_ok_and(|v| v == "gpu");
    unsafe {
        if gpu {
            let f: IDXGIFactory6 = CreateDXGIFactory1()?;
            let adapter: IDXGIAdapter1 = f.EnumAdapterByGpuPreference(0, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE)?;
            D3D11CreateDevice(&adapter, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, Some(&levels), D3D11_SDK_VERSION, Some(&mut dev), None, None)?;
        } else {
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_WARP, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, Some(&levels), D3D11_SDK_VERSION, Some(&mut dev), None, None)?;
        }
    }
    dev.ok_or_else(|| windows_core::Error::from(E_FAIL))
}

fn load_geist(dw: &IDWriteFactory7) -> windows_core::Result<IDWriteFontCollection2> {
    unsafe {
        let loader = dw.CreateInMemoryFontFileLoader()?;
        dw.RegisterFontFileLoader(&loader)?;
        let stream = dw.UnpackFontFile(DWRITE_CONTAINER_TYPE_WOFF2, GEIST.as_ptr() as *const _, GEIST.len() as u32)?;
        let size = stream.GetFileSize()?;
        let mut frag = std::ptr::null_mut();
        let mut ctx = std::ptr::null_mut();
        stream.ReadFileFragment(&mut frag, 0, size, &mut ctx)?;
        let ttf = std::slice::from_raw_parts(frag as *const u8, size as usize).to_vec();
        stream.ReleaseFileFragment(ctx);
        // no owner object: DirectWrite keeps its own copy of the data
        let file = loader.CreateInMemoryFontFileReference(dw, ttf.as_ptr() as *const _, ttf.len() as u32, None)?;
        let builder = dw.CreateFontSetBuilder()?;
        IDWriteFontSetBuilder1::AddFontFile(&builder, &file)?;
        let set = builder.CreateFontSet()?;
        dw.CreateFontCollectionFromFontSet(&set, DWRITE_FONT_FAMILY_MODEL_TYPOGRAPHIC)
    }
}

impl Gfx {
    pub fn new(comp: Compositor) -> windows_core::Result<Gfx> {
        unsafe {
            let d3d = d3d_warp()?;
            let dxgi: IDXGIDevice = d3d.cast()?;
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d = factory.CreateDevice(&dxgi)?;
            let cinterop: ICompositorInterop = comp.cast()?;
            let gdev = cinterop.CreateGraphicsDevice(&d2d)?;
            let dw: IDWriteFactory7 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let fonts = load_geist(&dw)?;
            // cubic-bezier(0.23, 1, 0.32, 1), the page's --curva
            let easing: CompositionEasingFunction = comp.CreateCubicBezierEasingFunction(Vector2::new(0.23, 1.0), Vector2::new(0.32, 1.0))?.cast()?;
            Ok(Gfx { comp, gdev, d3d, dw, fonts, formats: Default::default(), svgs: Default::default(), scale: Cell::new(1.0), easing })
        }
    }

    pub fn scale(&self) -> f32 {
        self.scale.get()
    }

    /// Snaps a DIP coordinate to a whole physical pixel.
    pub fn snap(&self, v: f32) -> f32 {
        let s = self.scale();
        (v * s).round() / s
    }

    fn format(&self, size: f32, weight: f32) -> IDWriteTextFormat3 {
        let key = (size.to_bits(), weight.to_bits());
        if let Some(f) = self.formats.borrow().get(&key) {
            return f.clone();
        }
        let axis = [DWRITE_FONT_AXIS_VALUE { axisTag: DWRITE_FONT_AXIS_TAG_WEIGHT, value: weight }];
        let f = unsafe { self.dw.CreateTextFormat(windows_core::w!("Geist"), &self.fonts, &axis, size, windows_core::w!("pt-br")) }.expect("text format");
        self.formats.borrow_mut().insert(key, f.clone());
        f
    }

    /// A text layout for `s` in a box of `w` x `h` DIP.
    pub fn layout(&self, s: &str, t: &T, w: f32, h: f32) -> IDWriteTextLayout {
        let wide: Vec<u16> = s.encode_utf16().collect();
        let f = self.format(t.size, t.weight);
        unsafe {
            let l = self.dw.CreateTextLayout(&wide, &f, w.max(0.0), h.max(0.0)).expect("text layout");
            let all = DWRITE_TEXT_RANGE { startPosition: 0, length: wide.len() as u32 };
            let _ = l.SetTextAlignment(match t.align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            let _ = l.SetParagraphAlignment(if t.top || t.wrap { DWRITE_PARAGRAPH_ALIGNMENT_NEAR } else { DWRITE_PARAGRAPH_ALIGNMENT_CENTER });
            let _ = l.SetWordWrapping(if t.wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP });
            if t.ellipsis {
                if let Ok(sign) = self.dw.CreateEllipsisTrimmingSign(&l) {
                    let tr = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
                    let _ = l.SetTrimming(&tr, &sign);
                }
            }
            if let Some(line) = t.line {
                let _ = l.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, line, line * 0.8);
            }
            if t.spacing != 0.0 {
                if let Ok(l1) = l.cast::<IDWriteTextLayout1>() {
                    let _ = l1.SetCharacterSpacing(0.0, t.spacing * t.size, 0.0, all);
                }
            }
            if t.tnum {
                if let Ok(ty) = self.dw.CreateTypography() {
                    let _ = ty.AddFontFeature(DWRITE_FONT_FEATURE { nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, parameter: 1 });
                    let _ = l.SetTypography(&ty, all);
                }
            }
            l
        }
    }

    /// Width and height of one line of `s` (or of the wrapped block when `t.wrap`, at `max_w`).
    pub fn measure(&self, s: &str, t: &T, max_w: f32) -> (f32, f32) {
        let mut t2 = t.clone();
        t2.ellipsis = false;
        let l = self.layout(s, &t2, if t.wrap { max_w } else { 100_000.0 }, 100_000.0);
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            let _ = l.GetMetrics(&mut m);
        }
        (m.widthIncludingTrailingWhitespace, m.height)
    }

    pub fn text_w(&self, s: &str, t: &T) -> f32 {
        self.measure(s, t, 0.0).0
    }

    // ------------------------------------------------------------ surfaces

    pub fn surface(&self, wpx: i32, hpx: i32) -> CompositionDrawingSurface {
        self.gdev
            .CreateDrawingSurface(Size { Width: wpx.max(1) as f32, Height: hpx.max(1) as f32 }, DirectXPixelFormat::B8G8R8A8UIntNormalized, DirectXAlphaMode::Premultiplied)
            .expect("drawing surface")
    }

    /// Draws a whole surface (cleared first) in DIP.
    pub fn draw(&self, s: &CompositionDrawingSurface, f: impl FnOnce(&P)) {
        let Ok(interop) = s.cast::<ICompositionDrawingSurfaceInterop>() else { return };
        unsafe {
            let mut off = POINT::default();
            let Ok(dc) = interop.BeginDraw::<ID2D1DeviceContext>(None, &mut off) else { return };
            let sc = self.scale();
            dc.SetDpi(96.0 * sc, 96.0 * sc);
            dc.SetTransform(&Matrix3x2::translation(off.x as f32 / sc, off.y as f32 / sc));
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            dc.Clear(Some(&pal::CLEAR.d2()));
            if let Ok(dc5) = dc.cast::<ID2D1DeviceContext5>() {
                let base = Matrix3x2::translation(off.x as f32 / sc, off.y as f32 / sc);
                f(&P { dc: dc5, g: self, base });
            }
            let _ = interop.EndDraw();
        }
    }

    pub fn sprite(&self) -> SpriteVisual {
        self.comp.CreateSpriteVisual().expect("sprite")
    }

    pub fn container(&self) -> ContainerVisual {
        self.comp.CreateContainerVisual().expect("container")
    }

    pub fn color_brush(&self, c: C) -> CompositionColorBrush {
        self.comp.CreateColorBrushWithColor(c.ui()).expect("brush")
    }

    pub fn ms(ms: u32) -> win::Foundation::TimeSpan {
        win::Foundation::TimeSpan { duration: ms as i64 * 10_000 }
    }

    /// Animates a scalar property ("Opacity") from `a` to `b`.
    pub fn anim_scalar(&self, v: &Visual, prop: &str, a: f32, b: f32, ms: u32, delay: u32) {
        if let Ok(an) = self.comp.CreateScalarKeyFrameAnimation() {
            let _ = an.InsertKeyFrame(0.0, a);
            let _ = an.InsertKeyFrameWithEasingFunction(1.0, b, &self.easing);
            let _ = an.SetDuration(Self::ms(ms));
            if delay > 0 {
                let _ = an.SetDelayTime(Self::ms(delay));
                let _ = an.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay);
            }
            let _ = v.StartAnimation(&HSTRING::from(prop), &an);
        }
    }

    /// Animates a Vector3 property ("Offset", "Scale").
    pub fn anim_vec3(&self, v: &Visual, prop: &str, a: Vector3, b: Vector3, ms: u32) {
        if let Ok(an) = self.comp.CreateVector3KeyFrameAnimation() {
            let _ = an.InsertKeyFrame(0.0, a);
            let _ = an.InsertKeyFrameWithEasingFunction(1.0, b, &self.easing);
            let _ = an.SetDuration(Self::ms(ms));
            let _ = v.StartAnimation(&HSTRING::from(prop), &an);
        }
    }

    /// Offset changes of this visual glide over `ms` (like a CSS transition on transform).
    pub fn implicit_offset(&self, v: &Visual, ms: u32) {
        let Ok(coll) = self.comp.CreateImplicitAnimationCollection() else { return };
        let Ok(an) = self.comp.CreateVector3KeyFrameAnimation() else { return };
        let _ = an.InsertExpressionKeyFrameWithEasingFunction(1.0, &HSTRING::from("this.FinalValue"), &self.easing);
        let _ = an.SetDuration(Self::ms(ms));
        let _ = an.SetTarget(&HSTRING::from("Offset"));
        let _ = coll.Insert(&HSTRING::from("Offset"), &an);
        let _ = v.SetImplicitAnimations(&coll);
    }

    /// A soft shadow under a sprite, shaped by its own picture.
    pub fn shadow(&self, s: &SpriteVisual, blur: f32, dy: f32, alpha: f32) {
        let Ok(sh) = self.comp.CreateDropShadow() else { return };
        let _ = sh.SetBlurRadius(blur);
        let _ = sh.SetOffset(Vector3::new(0.0, dy, 0.0));
        let _ = sh.SetColor(pal::BLACK.ui());
        let _ = sh.SetOpacity(alpha);
        if let Ok(b) = s.Brush() {
            let _ = sh.SetMask(&b);
        }
        let _ = s.SetShadow(&sh);
    }

    fn svg_doc(&self, dc: &ID2D1DeviceContext5, icon: Icon, ink: Ink, size: f32) -> Option<ID2D1SvgDocument> {
        let (ckey, w, mode) = match ink {
            Ink::Fill(c) => (c.key(), 0u32, 0u32),
            Ink::Stroke(c, w) => (c.key(), w.to_bits(), 1),
            Ink::Both(c, w) => (c.key(), w.to_bits(), 2),
        };
        let key = (icon, ckey ^ (mode << 30).rotate_left(3), w, size.to_bits());
        if let Some(d) = self.svgs.borrow().get(&key) {
            return Some(d.clone());
        }
        let (vb, inner) = icon.svg();
        let attrs = match ink {
            Ink::Fill(c) => format!(r#"fill="{}" fill-opacity="{}" stroke="none""#, c.svg(), c.3),
            Ink::Stroke(c, w) => format!(r#"fill="none" stroke="{}" stroke-opacity="{}" stroke-width="{}" stroke-linejoin="round" stroke-linecap="round""#, c.svg(), c.3, w),
            Ink::Both(c, w) => format!(r#"fill="{0}" fill-opacity="{1}" stroke="{0}" stroke-opacity="{1}" stroke-width="{2}" stroke-linejoin="round" stroke-linecap="round""#, c.svg(), c.3, w),
        };
        let xml = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{vb}" width="{size}" height="{size}"><g {attrs}>{inner}</g></svg>"#);
        unsafe {
            let stream = win::Win32::UI::Shell::SHCreateMemStream(Some(xml.as_bytes()))?;
            let doc = dc.CreateSvgDocument(&stream, D2D_SIZE_F { width: size, height: size }).ok()?;
            self.svgs.borrow_mut().insert(key, doc.clone());
            Some(doc)
        }
    }

    pub fn forget_caches(&self) {
        self.svgs.borrow_mut().clear();
    }
}

// ---------------------------------------------------------------- the painter

pub struct P<'a> {
    pub dc: ID2D1DeviceContext5,
    pub g: &'a Gfx,
    base: Matrix3x2,
}

#[derive(Clone, Copy)]
pub enum Corners {
    All(f32),
}

impl P<'_> {
    fn brush(&self, c: C) -> ID2D1SolidColorBrush {
        unsafe { self.dc.CreateSolidColorBrush(&c.d2(), None).expect("brush") }
    }

    pub fn fill(&self, r: R, c: C) {
        unsafe { self.dc.FillRectangle(&r.d2(), &self.brush(c)) }
    }

    pub fn rrect(&self, r: R, rad: f32, c: C) {
        let rr = D2D1_ROUNDED_RECT { rect: r.d2(), radiusX: rad.min(r.w / 2.0).min(r.h / 2.0), radiusY: rad.min(r.w / 2.0).min(r.h / 2.0) };
        unsafe { self.dc.FillRoundedRectangle(&rr, &self.brush(c)) }
    }

    /// A border drawn inside `r` (like CSS border with box-sizing).
    pub fn stroke(&self, r: R, rad: f32, c: C, w: f32) {
        let r2 = r.inset(w / 2.0, w / 2.0);
        let rad = (rad - w / 2.0).max(0.0);
        let rr = D2D1_ROUNDED_RECT { rect: r2.d2(), radiusX: rad.min(r2.w / 2.0).min(r2.h / 2.0), radiusY: rad.min(r2.w / 2.0).min(r2.h / 2.0) };
        unsafe { self.dc.DrawRoundedRectangle(&rr, &self.brush(c), w, None) }
    }

    /// A dashed border (the empty art tiles).
    pub fn dashed(&self, r: R, rad: f32, c: C, w: f32) {
        let r2 = r.inset(w / 2.0, w / 2.0);
        unsafe {
            let Ok(f) = self.dc.GetFactory() else { return };
            let Ok(f1) = f.cast::<ID2D1Factory1>() else { return };
            let props = D2D1_STROKE_STYLE_PROPERTIES1 { dashStyle: D2D1_DASH_STYLE_DASH, dashCap: D2D1_CAP_STYLE_FLAT, ..Default::default() };
            let Ok(style) = f1.CreateStrokeStyle(&props, None) else { return };
            let rr = D2D1_ROUNDED_RECT { rect: r2.d2(), radiusX: rad, radiusY: rad };
            self.dc.DrawRoundedRectangle(&rr, &self.brush(c), w, &style);
        }
    }

    pub fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, c: C, w: f32) {
        unsafe { self.dc.DrawLine(Vector2::new(x1, y1), Vector2::new(x2, y2), &self.brush(c), w, None) }
    }

    pub fn circle(&self, cx: f32, cy: f32, rad: f32, c: C) {
        let e = D2D1_ELLIPSE { point: Vector2::new(cx, cy), radiusX: rad, radiusY: rad };
        unsafe { self.dc.FillEllipse(&e, &self.brush(c)) }
    }

    pub fn ring(&self, cx: f32, cy: f32, rad: f32, c: C, w: f32) {
        let e = D2D1_ELLIPSE { point: Vector2::new(cx, cy), radiusX: rad - w / 2.0, radiusY: rad - w / 2.0 };
        unsafe { self.dc.DrawEllipse(&e, &self.brush(c), w, None) }
    }

    /// Text in `r`: one line is centred vertically; wrapped text starts at the top.
    pub fn text(&self, s: &str, t: &T, r: R) {
        if s.is_empty() {
            return;
        }
        let l = self.g.layout(s, t, r.w, r.h);
        unsafe {
            ID2D1RenderTarget::DrawTextLayout(&self.dc, Vector2::new(r.x, r.y), &l, &self.brush(t.color), D2D1_DRAW_TEXT_OPTIONS_NONE);
        }
    }

    /// Text that keeps its end when cut (paths): "…\games\x\game.exe".
    pub fn text_tail(&self, s: &str, t: &T, r: R) {
        let mut t2 = t.clone();
        t2.ellipsis = false;
        if self.g.text_w(s, &t2) <= r.w {
            return self.text(s, &t2, r);
        }
        let chars: Vec<char> = s.chars().collect();
        let (mut lo, mut hi) = (0usize, chars.len());
        while lo < hi {
            let mid = (lo + hi) / 2;
            let cand: String = std::iter::once('…').chain(chars[mid..].iter().copied()).collect();
            if self.g.text_w(&cand, &t2) <= r.w { hi = mid } else { lo = mid + 1 }
        }
        let cand: String = std::iter::once('…').chain(chars[lo.min(chars.len())..].iter().copied()).collect();
        self.text(&cand, &t2, r);
    }

    pub fn icon(&self, icon: Icon, r: R, ink: Ink) {
        let size = r.w.min(r.h);
        let Some(doc) = self.g.svg_doc(&self.dc, icon, ink, size) else { return };
        unsafe {
            let mut cur = Matrix3x2::default();
            self.dc.GetTransform(&mut cur);
            let x = r.x + (r.w - size) / 2.0;
            let y = r.y + (r.h - size) / 2.0;
            self.dc.SetTransform(&(Matrix3x2::translation(x, y) * cur));
            self.dc.DrawSvgDocument(&doc);
            self.dc.SetTransform(&cur);
        }
    }

    fn bitmap(&self, px: &Pix) -> Option<ID2D1Bitmap1> {
        let sc = self.g.scale();
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0 * sc,
            dpiY: 96.0 * sc,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            colorContext: std::mem::ManuallyDrop::new(None),
        };
        unsafe { self.dc.CreateBitmap(D2D_SIZE_U { width: px.w, height: px.h }, Some(px.bgra.as_ptr() as *const _), px.w * 4, &props).ok() }
    }

    /// A picture in `r` with rounded corners. `px` should already be the size of `r` in physical pixels (cover-fit);
    /// a picture of another size is centred (contain).
    pub fn image(&self, px: &Pix, r: R, rad: f32, opacity: f32) {
        let Some(bmp) = self.bitmap(px) else { return };
        let sc = self.g.scale();
        let (bw, bh) = (px.w as f32 / sc, px.h as f32 / sc);
        let x = r.x + (r.w - bw) / 2.0;
        let y = r.y + (r.h - bh) / 2.0;
        let dest = R::new(x, y, bw, bh);
        unsafe {
            if rad <= 0.0 {
                self.dc.DrawBitmap(&bmp, Some(&dest.d2()), opacity, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
                return;
            }
            let props = D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR };
            let bprops = D2D1_BRUSH_PROPERTIES { opacity, transform: Matrix3x2::translation(x, y) };
            let Ok(brush) = self.dc.CreateBitmapBrush(&bmp, Some(&props), Some(&bprops)) else { return };
            let clip = R::new(x.max(r.x), y.max(r.y), bw.min(r.w), bh.min(r.h));
            let rr = D2D1_ROUNDED_RECT { rect: clip.d2(), radiusX: rad, radiusY: rad };
            self.dc.FillRoundedRectangle(&rr, &brush);
        }
    }

    fn stops(&self, stops: &[(f32, C)]) -> Option<ID2D1GradientStopCollection> {
        let st: Vec<D2D1_GRADIENT_STOP> = stops.iter().map(|(p, c)| D2D1_GRADIENT_STOP { position: *p, color: c.d2() }).collect();
        unsafe { ID2D1RenderTarget::CreateGradientStopCollection(&self.dc, &st, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok() }
    }

    /// Fills `r` (rounded by `rad`) with a linear gradient from `a` to `b` (points in DIP).
    pub fn linear(&self, r: R, rad: f32, a: (f32, f32), b: (f32, f32), stops: &[(f32, C)]) {
        let Some(sc) = self.stops(stops) else { return };
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2::new(a.0, a.1), endPoint: Vector2::new(b.0, b.1) };
        unsafe {
            let Ok(br) = self.dc.CreateLinearGradientBrush(&props, None, &sc) else { return };
            if rad > 0.0 {
                self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.d2(), radiusX: rad, radiusY: rad }, &br);
            } else {
                self.dc.FillRectangle(&r.d2(), &br);
            }
        }
    }

    /// Fills `r` with an elliptical radial gradient centred at `c` with radii `rx`, `ry`.
    pub fn radial(&self, r: R, c: (f32, f32), rx: f32, ry: f32, stops: &[(f32, C)]) {
        let Some(sc) = self.stops(stops) else { return };
        let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: Vector2::new(c.0, c.1), gradientOriginOffset: Vector2::new(0.0, 0.0), radiusX: rx, radiusY: ry };
        unsafe {
            let Ok(br) = self.dc.CreateRadialGradientBrush(&props, None, &sc) else { return };
            self.dc.FillRectangle(&r.d2(), &br);
        }
    }

    pub fn clip(&self, r: R) {
        unsafe { self.dc.PushAxisAlignedClip(&r.d2(), D2D1_ANTIALIAS_MODE_ALIASED) }
    }

    pub fn unclip(&self) {
        unsafe { self.dc.PopAxisAlignedClip() }
    }

    /// Moves the drawing origin (for painting a sub-part at its own coordinates).
    pub fn translate(&self, dx: f32, dy: f32) {
        unsafe {
            let mut cur = Matrix3x2::default();
            self.dc.GetTransform(&mut cur);
            self.dc.SetTransform(&(Matrix3x2::translation(dx, dy) * cur));
        }
    }

    pub fn reset(&self) {
        unsafe { self.dc.SetTransform(&self.base) }
    }

    /// A blurred rounded shadow under `r` (used where a composition shadow can't reach, inside one surface).
    pub fn soft_shadow(&self, r: R, rad: f32, blur: f32, dy: f32, alpha: f32) {
        self.soft_shadow_color(r, rad, blur, dy, C(0.0, 0.0, 0.0, alpha));
    }

    /// The same, in a colour (the primary pill's glow in the art colour).
    ///
    /// On an HDR screen Windows turns every window into linear light before laying the visuals over each other, so a
    /// see-through layer blends in linear light and not in sRGB as it was drawn (and as the browser did it): a coloured
    /// glow over the dark page comes out several times stronger, washed and blown out. There the glow's alpha is
    /// raised to 2.2 pixel by pixel first, which over a dark background gives back the sRGB blend.
    pub fn soft_shadow_color(&self, r: R, rad: f32, blur: f32, dy: f32, c: C) {
        unsafe {
            let Ok(list) = self.dc.CreateCommandList() else { return };
            let Ok(target) = self.dc.GetTarget() else { return };
            let mut cur = Matrix3x2::default();
            self.dc.GetTransform(&mut cur);
            self.dc.SetTarget(&list);
            self.dc.SetTransform(&Matrix3x2::identity());
            self.rrect(R::new(r.x, r.y, r.w, r.h), rad, pal::BLACK);
            let _ = list.Close();
            self.dc.SetTarget(&target);
            self.dc.SetTransform(&cur);
            let Ok(fx) = self.dc.CreateEffect(&CLSID_D2D1Shadow) else { return };
            fx.SetInput(0, &list, true);
            let sd = (blur / 2.0).to_ne_bytes();
            let _ = fx.SetValue(D2D1_SHADOW_PROP_BLUR_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &sd);
            let col = [c.0, c.1, c.2, c.3];
            let bytes: Vec<u8> = col.iter().flat_map(|v| v.to_ne_bytes()).collect();
            let _ = fx.SetValue(D2D1_SHADOW_PROP_COLOR.0 as u32, D2D1_PROPERTY_TYPE_VECTOR4, &bytes);
            let coloured = c.0 + c.1 + c.2 > 0.0;
            let out = if coloured && linear_blend() {
                let Ok(gt) = self.dc.CreateEffect(&CLSID_D2D1GammaTransfer) else { return };
                let Ok(shadow) = fx.cast::<ID2D1Image>() else { return };
                gt.SetInput(0, &shadow, true);
                let _ = gt.SetValue(D2D1_GAMMATRANSFER_PROP_ALPHA_EXPONENT.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &2.2f32.to_ne_bytes());
                gt
            } else {
                fx
            };
            if let Ok(img) = out.cast::<ID2D1Image>() {
                self.dc.DrawImage(&img, Some(&Vector2::new(0.0, dy)), None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
            }
        }
    }
}

impl P<'_> {
    /// drop-shadow() of a picture with transparency (the logo): the shadow follows the picture's own shape.
    pub fn image_shadow(&self, px: &Pix, r: R, blur: f32, dy: f32, alpha: f32) {
        let Some(bmp) = self.bitmap(px) else { return };
        let sc = self.g.scale();
        let (bw, bh) = (px.w as f32 / sc, px.h as f32 / sc);
        unsafe {
            let Ok(fx) = self.dc.CreateEffect(&CLSID_D2D1Shadow) else { return };
            if let Ok(img) = bmp.cast::<ID2D1Image>() {
                fx.SetInput(0, &img, true);
            }
            let sd = (blur / 2.0).to_ne_bytes();
            let _ = fx.SetValue(D2D1_SHADOW_PROP_BLUR_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &sd);
            let col = [0.0f32, 0.0, 0.0, alpha];
            let bytes: Vec<u8> = col.iter().flat_map(|v| v.to_ne_bytes()).collect();
            let _ = fx.SetValue(D2D1_SHADOW_PROP_COLOR.0 as u32, D2D1_PROPERTY_TYPE_VECTOR4, &bytes);
            if let Ok(img) = fx.cast::<ID2D1Image>() {
                let x = r.x + (r.w - bw) / 2.0;
                let y = r.y + (r.h - bh) / 2.0;
                self.dc.DrawImage(&img, Some(&Vector2::new(x, y + dy)), None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
            }
        }
    }
}

/// A CSS gradient as a compositor brush (no surface, so no memory): points and radii are relative to the sprite.
pub enum Grad {
    Linear { a: (f32, f32), b: (f32, f32), stops: Vec<(f32, C)> },
    Radial { c: (f32, f32), r: (f32, f32), stops: Vec<(f32, C)> },
}

impl Gfx {
    pub fn gradient_sprite(&self, parent: &ContainerVisual, gr: &Grad) -> SpriteVisual {
        let s = self.sprite();
        let add = |coll: windows_core::Result<CompositionColorGradientStopCollection>, stops: &[(f32, C)]| {
            if let Ok(coll) = coll {
                for (o, c) in stops {
                    if let Ok(st) = self.comp.CreateColorGradientStopWithOffsetAndColor(o.clamp(0.0, 1.0), c.ui()) {
                        let _ = coll.Append(&st);
                    }
                }
            }
        };
        match gr {
            Grad::Linear { a, b, stops } => {
                if let Ok(br) = self.comp.CreateLinearGradientBrush() {
                    let _ = br.SetStartPoint(Vector2::new(a.0, a.1));
                    let _ = br.SetEndPoint(Vector2::new(b.0, b.1));
                    add(br.ColorStops(), stops);
                    let _ = s.SetBrush(&br);
                }
            }
            Grad::Radial { c, r, stops } => {
                if let Ok(br) = self.comp.CreateRadialGradientBrush() {
                    let _ = br.SetEllipseCenter(Vector2::new(c.0, c.1));
                    let _ = br.SetEllipseRadius(Vector2::new(r.0, r.1));
                    add(br.ColorStops(), stops);
                    let _ = s.SetBrush(&br);
                }
            }
        }
        if let Ok(ch) = parent.Children() {
            let _ = ch.InsertAtTop(&s);
        }
        s
    }

    /// A sprite that shows a decoded picture (its own surface, the picture's size), filling the sprite.
    pub fn picture_sprite(&self, parent: &ContainerVisual, px: &Pix, fy: f32) -> SpriteVisual {
        let s = self.sprite();
        let surf = picture_surface(self, px);
        if let Ok(b) = self.comp.CreateSurfaceBrushWithSurface(&surf) {
            let _ = b.SetStretch(CompositionStretch::UniformToFill);
            let _ = b.SetHorizontalAlignmentRatio(0.5);
            let _ = b.SetVerticalAlignmentRatio(fy);
            let _ = s.SetBrush(&b);
        }
        if let Ok(ch) = parent.Children() {
            let _ = ch.InsertAtTop(&s);
        }
        s
    }
}

pub fn remove_visual(v: &impl Interface) {
    if let Ok(v) = v.cast::<Visual>() {
        if let Ok(p) = v.Parent() {
            if let Ok(ch) = p.Children() {
                let _ = ch.Remove(&v);
            }
        }
    }
}

// ---------------------------------------------------------------- blocks

/// One painted rectangle of the interface: a sprite with its own surface, placed in DIP inside its parent.
pub struct Block {
    pub vis: SpriteVisual,
    surf: Option<CompositionDrawingSurface>,
    brush: Option<CompositionSurfaceBrush>,
    px: (i32, i32),
    pub r: R,
}

impl Block {
    pub fn new(g: &Gfx, parent: &ContainerVisual) -> Block {
        let vis = g.sprite();
        if let Ok(ch) = parent.Children() {
            let _ = ch.InsertAtTop(&vis);
        }
        Block { vis, surf: None, brush: None, px: (0, 0), r: R::default() }
    }

    /// Places and paints the block. Its picture is redrawn whole; the surface is kept when the size didn't change.
    pub fn paint(&mut self, g: &Gfx, r: R, f: impl FnOnce(&P)) {
        let sc = g.scale();
        let px = ((r.w * sc).ceil().max(1.0) as i32, (r.h * sc).ceil().max(1.0) as i32);
        if self.surf.is_none() || self.px != px {
            let s = g.surface(px.0, px.1);
            let b = g.comp.CreateSurfaceBrushWithSurface(&s).expect("surface brush");
            let _ = b.SetStretch(CompositionStretch::None);
            let _ = b.SetHorizontalAlignmentRatio(0.0);
            let _ = b.SetVerticalAlignmentRatio(0.0);
            let _ = self.vis.SetBrush(&b);
            self.surf = Some(s);
            self.brush = Some(b);
            self.px = px;
        }
        // the surface is in pixels and the tree in DIPs (the root carries the scale): shrink the brush back
        if let Some(b) = &self.brush {
            let _ = b.SetScale(Vector2::new(1.0 / g.scale(), 1.0 / g.scale()));
        }
        self.place(g, r);
        if let Some(s) = &self.surf {
            g.draw(s, f);
        }
    }

    pub fn place(&mut self, g: &Gfx, r: R) {
        self.r = r;
        let sc = g.scale();
        let (w, h) = (self.px.0 as f32 / sc, self.px.1 as f32 / sc);
        let _ = self.vis.SetSize(Vector2::new(w.max(r.w), h.max(r.h)));
        let _ = self.vis.SetOffset(Vector3::new(g.snap(r.x), g.snap(r.y), 0.0));
    }

    pub fn show(&self, on: bool) {
        let _ = self.vis.SetIsVisible(on);
    }

    /// Drops the surface (memory) but keeps the visual.
    pub fn clear(&mut self) {
        let _ = self.vis.SetBrush(None::<&CompositionBrush>);
        self.surf = None;
        self.brush = None;
        self.px = (0, 0);
    }

    pub fn remove(&self) {
        if let Ok(p) = self.vis.Parent() {
            if let Ok(ch) = p.Children() {
                let _ = ch.Remove(&self.vis);
            }
        }
    }

    pub fn visual(&self) -> Visual {
        self.vis.cast().expect("visual")
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        self.remove();
    }
}

/// A container that removes itself from its parent when dropped.
pub struct Layer(pub ContainerVisual);

impl Layer {
    pub fn new(g: &Gfx, parent: &ContainerVisual) -> Layer {
        let c = g.container();
        if let Ok(ch) = parent.Children() {
            let _ = ch.InsertAtTop(&c);
        }
        Layer(c)
    }
    pub fn visual(&self) -> Visual {
        self.0.cast().expect("visual")
    }
    pub fn set_offset(&self, g: &Gfx, x: f32, y: f32) {
        let _ = self.0.SetOffset(Vector3::new(g.snap(x), g.snap(y), 0.0));
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
        if let Ok(p) = self.0.Parent() {
            if let Ok(ch) = p.Children() {
                let _ = ch.Remove(&self.0);
            }
        }
    }
}

/// A sprite filled with a picture (no D2D painting: the pixels go straight into its surface).
pub fn picture_surface(g: &Gfx, px: &Pix) -> CompositionDrawingSurface {
    let s = g.surface(px.w as i32, px.h as i32);
    g.draw(&s, |p| {
        let sc = g.scale();
        p.image(px, R::new(0.0, 0.0, px.w as f32 / sc, px.h as f32 / sc), 0.0, 1.0);
    });
    s
}

// ---------------------------------------------------------------- capture (the --shots pictures)

/// Takes one frame of the window as the DWM composed it and writes it as PNG.
pub fn capture(hwnd: HWND, d3d: &ID3D11Device, path: &std::path::Path, pump: &dyn Fn()) -> Result<(), String> {
    use win::Graphics::Capture::*;
    use win::Graphics::DirectX::Direct3D11::IDirect3DDevice;
    use win::Win32::System::WinRT::Direct3D11::*;
    use win::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
    let e = |x: windows_core::Error| x.message().to_string();
    unsafe {
        let interop = windows_core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>().map_err(e)?;
        let item: GraphicsCaptureItem = interop.CreateForWindow(hwnd).map_err(e)?;
        let size = item.Size().map_err(e)?;
        let dxgi: IDXGIDevice = d3d.cast().map_err(e)?;
        let dev: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dxgi).map_err(e)?.cast().map_err(e)?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&dev, DirectXPixelFormat::B8G8R8A8UIntNormalized, 1, size).map_err(e)?;
        let session = pool.CreateCaptureSession(&item).map_err(e)?;
        let _ = session.SetIsBorderRequired(false);
        let _ = session.SetIsCursorCaptureEnabled(false);
        session.StartCapture().map_err(e)?;
        let t0 = std::time::Instant::now();
        let frame = loop {
            pump();
            if let Ok(f) = pool.TryGetNextFrame() {
                break f;
            }
            if t0.elapsed() > std::time::Duration::from_secs(4) {
                return Err("no frame".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(8));
        };
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface().map_err(e)?.cast().map_err(e)?;
        let tex: ID3D11Texture2D = access.GetInterface().map_err(e)?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        tex.GetDesc(&mut desc);
        desc.Usage = D3D11_USAGE_STAGING;
        desc.BindFlags = 0;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        desc.MiscFlags = 0;
        let mut staging = None;
        d3d.CreateTexture2D(&desc, None, Some(&mut staging)).map_err(e)?;
        let staging = staging.ok_or("staging")?;
        let ctx = d3d.GetImmediateContext().map_err(e)?;
        ctx.CopyResource(&staging, &tex);
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut m)).map_err(e)?;
        let (w, h) = (desc.Width as usize, desc.Height as usize);
        let mut out = vec![0u8; w * h * 4];
        for y in 0..h {
            let src = std::slice::from_raw_parts((m.pData as *const u8).add(y * m.RowPitch as usize), w * 4);
            for x in 0..w {
                let o = (y * w + x) * 4;
                out[o] = src[x * 4 + 2];
                out[o + 1] = src[x * 4 + 1];
                out[o + 2] = src[x * 4];
                out[o + 3] = 255;
            }
        }
        ctx.Unmap(&staging, 0);
        let _ = session.Close();
        let _ = pool.Close();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        image::save_buffer(path, &out, w as u32, h as u32, image::ColorType::Rgba8).map_err(|x| x.to_string())?;
        let _ = (PCWSTR::null(),);
        Ok(())
    }
}

/// Whether the window is on a screen where Windows blends the visuals in linear light (HDR on).
static LINEAR_BLEND: AtomicBool = AtomicBool::new(false);

pub fn linear_blend() -> bool {
    LINEAR_BLEND.load(Ordering::Relaxed)
}

/// Sets it; true when it changed (then what was painted with the old value has to be painted again).
pub fn set_linear_blend(on: bool) -> bool {
    LINEAR_BLEND.swap(on, Ordering::Relaxed) != on
}

/// Whether HDR is on for this monitor: the output's colour space is BT.2020 with the PQ curve. Read from DXGI
/// (a factory and its outputs, no device), a few milliseconds.
pub fn monitor_hdr(mon: win::Win32::Graphics::Gdi::HMONITOR) -> bool {
    if std::env::var("ACERVO_LINEAR_BLEND").is_ok_and(|v| v == "1") {
        return true; // tests: the HDR path without an HDR screen
    }
    unsafe {
        let Ok(f) = CreateDXGIFactory1::<IDXGIFactory1>() else { return false };
        let mut i = 0;
        while let Ok(a) = f.EnumAdapters1(i) {
            let mut j = 0;
            while let Ok(o) = a.EnumOutputs(j) {
                if let Ok(o6) = o.cast::<IDXGIOutput6>() {
                    if let Ok(d) = o6.GetDesc1() {
                        if d.Monitor == mon {
                            return d.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
                        }
                    }
                }
                j += 1;
            }
            i += 1;
        }
    }
    false
}
