//! Drawing onto a see-through picture that becomes the window.
use std::collections::HashMap;

use windows::core::{w, Interface, Result, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET};
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};
use windows_numerics::{Matrix3x2, Vector2};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl R {
    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
    fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
}
pub const fn r(x: f32, y: f32, w: f32, h: f32) -> R {
    R { x, y, w, h }
}

/// Colour with alpha, each 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct C(pub f32, pub f32, pub f32, pub f32);
impl C {
    pub const WHITE: C = C(0.965, 0.977, 1.0, 1.);
    pub fn a(self, a: f32) -> C {
        C(self.0, self.1, self.2, self.3 * a)
    }
    /// On the way to another colour, `k` from 0 to 1.
    pub fn mix(self, o: C, k: f32) -> C {
        let f = |a: f32, b: f32| a + (b - a) * k;
        C(f(self.0, o.0), f(self.1, o.1), f(self.2, o.2), f(self.3, o.3))
    }
}

/// The dark of the panel, and of what stands on coloured buttons.
pub const INK: C = C(0.048, 0.073, 0.115, 1.);

/// Pixels, blue first, multiplied by alpha.
#[derive(Clone)]
pub struct Pix {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Al {
    Left,
    Mid,
    Right,
}

pub struct Gfx {
    dc: HDC,
    bmp: HBITMAP,
    bits: *mut u8,
    pub w: i32,
    pub h: i32,
    /// The window's own picture, and where drawing goes right now.
    main: ID2D1DCRenderTarget,
    rt: ID2D1RenderTarget,
    f: ID2D1Factory,
    dw: IDWriteFactory,
    fonts: HashMap<(u32, bool, Al, bool), IDWriteTextFormat>,
    icons: HashMap<usize, ID2D1PathGeometry>,
    pics: HashMap<String, ID2D1Bitmap>,
    pub fade: f32,
    pub scale: f32,
    /// Backgrounds that are drawn once and used until something about them changes.
    kept: Option<(Vec<i32>, ID2D1Bitmap)>,
    /// On a light panel all that is white elsewhere is dark.
    pub light: bool,
}

impl Gfx {
    pub fn new() -> Result<Self> {
        unsafe {
            let f: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            // Drawn by the processor: the pictures are small and rare, and the
            // graphics driver would cost far more memory than that.
            let rt = f.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                ..Default::default()
            })?;
            let dw = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Self { dc: CreateCompatibleDC(None), bmp: HBITMAP::default(), bits: std::ptr::null_mut(), w: 0, h: 0, rt: rt.cast()?, main: rt, f, dw, fonts: HashMap::new(), icons: HashMap::new(), pics: HashMap::new(), fade: 1., scale: 1., kept: None, light: false })
        }
    }

    pub fn size(&mut self, w: i32, h: i32) -> Result<()> {
        if (w, h) == (self.w, self.h) {
            return Ok(());
        }
        unsafe {
            let bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
            let mut bits = std::ptr::null_mut();
            let b = CreateDIBSection(Some(self.dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0)?;
            SelectObject(self.dc, b.into());
            if !self.bmp.is_invalid() {
                let _ = DeleteObject(self.bmp.into());
            }
            (self.bmp, self.bits, self.w, self.h) = (b, bits.cast(), w, h);
        }
        Ok(())
    }

    pub fn begin(&mut self, scale: f32) -> Result<()> {
        unsafe {
            self.main.BindDC(self.dc, &RECT { left: 0, top: 0, right: self.w, bottom: self.h })?;
            self.rt.BeginDraw();
            self.rt.Clear(None);
            self.rt.SetTransform(&Matrix3x2 { M11: scale, M12: 0., M21: 0., M22: scale, M31: 0., M32: 0. });
            self.rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        }
        self.fade = 1.;
        self.scale = scale;
        Ok(())
    }

    /// Moves all that is drawn next to the right and down.
    pub fn shift(&self, x: f32, y: f32) {
        unsafe { self.rt.SetTransform(&Matrix3x2 { M11: self.scale, M12: 0., M21: 0., M22: self.scale, M31: x * self.scale, M32: y * self.scale }) };
    }

    /// Puts the finished picture on the screen. Where it is empty, the mouse
    /// goes through to what is behind.
    pub fn end(&mut self, hwnd: HWND) -> Result<()> {
        unsafe {
            self.rt.EndDraw(None, None)?;
            let _ = GdiFlush();
            let sz = SIZE { cx: self.w, cy: self.h };
            let at = POINT::default();
            let bl = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            UpdateLayeredWindow(hwnd, None, None, Some(&sz), Some(self.dc), Some(&at), COLORREF(0), Some(&bl), ULW_ALPHA)
        }
    }

    #[cfg(feature = "demo")]
    pub fn dump(&self) -> Vec<u8> {
        unsafe { std::slice::from_raw_parts(self.bits, (self.w * self.h * 4) as usize) }.to_vec()
    }

    /// The colour as this panel needs it.
    fn seen(&self, c: C) -> C {
        let white = (c.0, c.1, c.2) == (C::WHITE.0, C::WHITE.1, C::WHITE.2);
        let c = if self.light && white { C(0.055, 0.096, 0.16, (c.3 * 1.15).min(1.)) } else { c };
        // What is dark on a coloured button is white there.
        let c = if self.light && (c.0, c.1, c.2) == (INK.0, INK.1, INK.2) { C(1., 1., 1., c.3) } else { c };
        c.a(self.fade)
    }
    fn brush(&self, c: C) -> Result<ID2D1SolidColorBrush> {
        let c = self.seen(c);
        unsafe { self.rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: c.0, g: c.1, b: c.2, a: c.3 }, None) }
    }
    fn stops(&self, v: &[(f32, C)]) -> Result<ID2D1GradientStopCollection> {
        let v: Vec<_> = v.iter().map(|(at, c)| D2D1_GRADIENT_STOP { position: *at, color: D2D1_COLOR_F { r: c.0, g: c.1, b: c.2, a: 1. } }).collect();
        unsafe { self.rt.CreateGradientStopCollection(&v, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) }
    }
    /// A shape in solid colours that run from one point to another.
    pub fn shape_run(&self, pts: &[(f32, f32)], a: (f32, f32), b: (f32, f32), v: &[(f32, C)], k: f32) {
        let p = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: a.0, Y: a.1 }, endPoint: Vector2 { X: b.0, Y: b.1 } };
        let m = D2D1_BRUSH_PROPERTIES { opacity: self.fade * k, transform: Matrix3x2 { M11: 1., M12: 0., M21: 0., M22: 1., M31: 0., M32: 0. } };
        let Ok(g) = self.geometry(pts, true) else { return };
        unsafe {
            if let Ok(b) = self.stops(v).and_then(|s| self.rt.CreateLinearGradientBrush(&p, Some(&m), &s)) {
                self.rt.FillGeometry(&g, &b, None);
            }
        }
    }
    /// A small picture of one colour that is there more or less, by place.
    /// The brushes made of it can be drawn with like any colour.
    fn veil(&mut self, kind: &str, c: C, at: R, f: impl Fn(f32, f32) -> f32) -> Option<ID2D1BitmapBrush> {
        let c = self.seen(c);
        let b = [c.2, c.1, c.0].map(|v| (v.clamp(0., 1.) * 255.).round() as u8);
        let name = format!("veil {kind} {b:?}");
        if !self.has(&name) {
            // Colours on their way to another leave many behind.
            if self.pics.keys().filter(|k| k.starts_with("veil ")).count() > 24 {
                self.retain(|k| !k.starts_with("veil "));
            }
            const N: u32 = 64;
            let px = (0..N * N).flat_map(|i| {
                let a = f(((i % N) as f32 + 0.5) / N as f32, ((i / N) as f32 + 0.5) / N as f32).clamp(0., 1.);
                let [x, y, z] = b.map(|v| (f32::from(v) * a).round() as u8);
                [x, y, z, (a * 255.).round() as u8]
            }).collect();
            self.keep(&name, &Pix { w: N, h: N, px });
        }
        let p = self.pics.get(&name)?;
        let bp = D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR };
        let m = D2D1_BRUSH_PROPERTIES { opacity: c.3, transform: Matrix3x2 { M11: at.w / 64., M12: 0., M21: 0., M22: at.h / 64., M31: at.x, M32: at.y } };
        unsafe { self.rt.CreateBitmapBrush(p, Some(&bp), Some(&m)).ok() }
    }
    /// A soft round light, strongest in the middle.
    pub fn glow(&mut self, x: f32, y: f32, rad: f32, c: C) {
        if c.3 <= 0. {
            return;
        }
        let q = r(x - rad, y - rad, rad * 2., rad * 2.);
        let soft = |x: f32, y: f32| { let d = ((x - 0.5).hypot(y - 0.5) * 2.).min(1.); (1. - d * d).powi(2) };
        if let Some(b) = self.veil("glow", c, q, soft) {
            unsafe { self.rt.FillRectangle(&q.d2d(), &b) };
        }
    }
    /// Draws something once and keeps it for as long as `key` stays the same.
    /// With no key it is drawn as always.
    pub fn once(&mut self, key: Option<Vec<i32>>, f: impl FnOnce(&mut Self)) {
        let Some(key) = key else {
            self.kept = None;
            return f(self);
        };
        unsafe {
            if self.kept.as_ref().is_none_or(|k| k.0 != key) {
                self.kept = None;
                let Ok(t) = self.rt.CreateCompatibleRenderTarget(None, Some(&D2D_SIZE_U { width: self.w as u32, height: self.h as u32 }), None, D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE) else { return f(self) };
                let Ok(to) = t.cast::<ID2D1RenderTarget>() else { return f(self) };
                let mut m = Matrix3x2::default();
                self.rt.GetTransform(&mut m);
                let was = std::mem::replace(&mut self.rt, to);
                self.rt.SetDpi(96., 96.);
                self.rt.BeginDraw();
                self.rt.Clear(None);
                self.rt.SetTransform(&m);
                f(self);
                let done = self.rt.EndDraw(None, None);
                self.rt = was;
                if let Ok(b) = done.and_then(|()| t.GetBitmap()) {
                    self.kept = Some((key, b));
                }
            }
            if let Some((_, b)) = &self.kept {
                let mut m = Matrix3x2::default();
                self.rt.GetTransform(&mut m);
                self.rt.SetTransform(&Matrix3x2 { M11: 1., M12: 0., M21: 0., M22: 1., M31: 0., M32: 0. });
                self.rt.DrawBitmap(b, None, self.fade, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None);
                self.rt.SetTransform(&m);
            }
        }
    }
    pub fn fill(&self, q: R, rad: f32, c: C) {
        if let Ok(b) = self.brush(c) {
            unsafe { self.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: q.d2d(), radiusX: rad, radiusY: rad }, &b) };
        }
    }
    pub fn ring(&self, q: R, rad: f32, c: C, t: f32) {
        if let Ok(b) = self.brush(c) {
            unsafe { self.rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: q.d2d(), radiusX: rad, radiusY: rad }, &b, t, None) };
        }
    }
    pub fn dot(&self, x: f32, y: f32, rad: f32, c: C) {
        self.fill(r(x - rad, y - rad, rad * 2., rad * 2.), rad, c);
    }

    fn geometry(&self, pts: &[(f32, f32)], close: bool) -> Result<ID2D1PathGeometry> {
        unsafe {
            let g = self.f.CreatePathGeometry()?;
            let s = g.Open()?;
            let v: Vec<Vector2> = pts.iter().map(|p| Vector2 { X: p.0, Y: p.1 }).collect();
            if let Some(a) = v.first() {
                s.BeginFigure(*a, if close { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
                s.AddLines(&v[1..]);
                s.EndFigure(if close { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
            }
            s.Close()?;
            Ok(g)
        }
    }

    fn round(&self) -> Option<ID2D1StrokeStyle> {
        let p = D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 10., ..Default::default() };
        unsafe { self.f.CreateStrokeStyle(&p, None).ok() }
    }

    pub fn line(&self, pts: &[(f32, f32)], c: C, t: f32) {
        if pts.len() < 2 {
            return;
        }
        if let (Ok(g), Ok(b)) = (self.geometry(pts, false), self.brush(c)) {
            unsafe { self.rt.DrawGeometry(&g, &b, t, self.round().as_ref()) };
        }
    }

    /// A closed line of short pieces.
    pub fn dashes(&self, pts: &[(f32, f32)], c: C) {
        let p = D2D1_STROKE_STYLE_PROPERTIES { dashStyle: D2D1_DASH_STYLE_CUSTOM, miterLimit: 10., ..Default::default() };
        if let (Ok(g), Ok(b)) = (self.geometry(pts, true), self.brush(c)) {
            unsafe { self.rt.DrawGeometry(&g, &b, 1., self.f.CreateStrokeStyle(&p, Some(&[4., 3.])).ok().as_ref()) };
        }
    }

    pub fn shape(&self, pts: &[(f32, f32)], c: C) {
        if let (Ok(g), Ok(b)) = (self.geometry(pts, true), self.brush(c)) {
            unsafe { self.rt.FillGeometry(&g, &b, None) };
        }
    }

    /// The panel: the glass made by `frost`, a little of an app's colour, and
    /// a grain that hides the steps between its shades.
    pub fn glass(&mut self, pts: &[(f32, f32)], at: R, base: C, own: Option<C>) {
        if !self.has("grain") {
            self.keep("grain", &grain());
        }
        let Ok(g) = self.geometry(pts, true) else { return };
        let fill = |name: &str, kx: f32, ky: f32, x: f32, y: f32, mode| {
            let Some(p) = self.pics.get(name) else { return false };
            let bp = D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: mode, extendModeY: mode, interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR };
            let (s, m) = (unsafe { p.GetSize() }, Matrix3x2 { M11: kx, M12: 0., M21: 0., M22: ky, M31: x, M32: y });
            let m = if kx > 0. && ky > 0. { m } else { Matrix3x2 { M11: at.w / s.width, M22: at.h / s.height, ..m } };
            unsafe {
                if let Ok(b) = self.rt.CreateBitmapBrush(p, Some(&bp), Some(&D2D1_BRUSH_PROPERTIES { opacity: self.fade, transform: m })) {
                    self.rt.FillGeometry(&g, &b, None);
                }
            }
            true
        };
        if !fill("glass", 0., 0., at.x, at.y, D2D1_EXTEND_MODE_CLAMP) {
            self.shape(pts, base.a(0.98));
        }
        if let Some(c) = own {
            self.shape(pts, c);
        }
        let k = 1. / self.scale;
        fill("grain", k, k, 0., 0., D2D1_EXTEND_MODE_WRAP);
    }
    /// Light on the edge of the glass: bright where it comes from, up on the
    /// left, and nearly gone on the other side.
    pub fn rim(&mut self, pts: &[(f32, f32)], at: R, c: C) {
        let Some(b) = self.veil("rim", c, at, |x, y| (1. - (x * 0.45 + y * 0.72)).max(0.).powf(1.3) * 0.5 + 0.5) else { return };
        let Ok(g) = self.geometry(pts, false) else { return };
        unsafe {
            b.SetOpacity(c.3 * self.fade * 0.2);
            self.rt.DrawGeometry(&g, &b, 3.4, self.round().as_ref());
            b.SetOpacity(c.3 * self.fade);
            self.rt.DrawGeometry(&g, &b, 1., self.round().as_ref());
        }
    }
    /// A wide, soft shadow around a rounded box. It is worked out small and
    /// stretched, which a shadow does not mind.
    pub fn shade(&mut self, q: R, rad: f32, k: f32) {
        const OUT: f32 = 30.;
        const STEP: f32 = 4.;
        let (w, h) = (((q.w + OUT * 2.) / STEP).ceil() as u32, ((q.h + OUT * 2.) / STEP).ceil() as u32);
        let name = format!("shade {w} {h} {rad}");
        if !self.has(&name) {
            if self.pics.keys().filter(|k| k.starts_with("shade ")).count() > 12 {
                self.retain(|k| !k.starts_with("shade "));
            }
            let (hw, hh) = (w as f32 * STEP / 2. - OUT, h as f32 * STEP / 2. - OUT);
            let px = (0..w * h).flat_map(|i| {
                let (x, y) = (((i % w) as f32 + 0.5) * STEP - OUT - hw, ((i / w) as f32 + 0.5) * STEP - OUT - hh);
                let (dx, dy) = (x.abs() - hw + rad, y.abs() - hh + rad);
                let d = dx.max(0.).hypot(dy.max(0.)) + dx.max(dy).min(0.) - rad;
                let a = (1. - (d + 4.) / OUT).clamp(0., 1.).powi(3) * 0.42;
                [0, 0, 0, (a * 255.).round() as u8]
            }).collect();
            self.keep(&name, &Pix { w, h, px });
        }
        let Some(p) = self.pics.get(&name) else { return };
        let to = r(q.x - OUT, q.y - OUT + 5., w as f32 * STEP, h as f32 * STEP);
        unsafe { self.rt.DrawBitmap(p, Some(&to.d2d()), self.fade * k, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None) };
    }

    pub fn has(&self, name: &str) -> bool {
        self.pics.contains_key(name)
    }
    pub fn retain(&mut self, f: impl Fn(&str) -> bool) {
        self.pics.retain(|k, _| f(k));
    }
    pub fn forget(&mut self, name: &str) {
        self.pics.remove(name);
    }
    /// Gives a kept picture another name.
    pub fn rename(&mut self, from: &str, to: &str) {
        if let Some(p) = self.pics.remove(from) {
            self.pics.insert(to.into(), p);
        }
    }
    pub fn keep(&mut self, name: &str, p: &Pix) {
        let bp = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96., dpiY: 96. };
        if let Ok(b) = unsafe { self.rt.CreateBitmap(D2D_SIZE_U { width: p.w, height: p.h }, Some(p.px.as_ptr().cast()), p.w * 4, &bp) } {
            self.pics.insert(name.into(), b);
        }
    }

    /// A kept picture, cropped to fill the rounded box.
    pub fn pic(&self, name: &str, q: R, rad: f32) -> bool {
        let Some(p) = self.pics.get(name) else { return false };
        unsafe {
            let s = p.GetSize();
            let k = (q.w / s.width).max(q.h / s.height);
            let bp = D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR };
            let m = D2D1_BRUSH_PROPERTIES { opacity: self.fade, transform: Matrix3x2 { M11: k, M12: 0., M21: 0., M22: k, M31: q.x + (q.w - s.width * k) / 2., M32: q.y + (q.h - s.height * k) / 2. } };
            if let Ok(b) = self.rt.CreateBitmapBrush(p, Some(&bp), Some(&m)) {
                self.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: q.d2d(), radiusX: rad, radiusY: rad }, &b);
            }
        }
        true
    }

    /// A kept picture as a round label, turned by some degrees.
    pub fn label(&self, name: &str, cx: f32, cy: f32, rad: f32, deg: f32) -> bool {
        self.disc(name, cx, cy, rad, deg, 1.)
    }
    /// The same, only partly there.
    pub fn disc(&self, name: &str, cx: f32, cy: f32, rad: f32, deg: f32, k0: f32) -> bool {
        let Some(p) = self.pics.get(name) else { return false };
        unsafe {
            let s = p.GetSize();
            let k = 2. * rad / s.width.min(s.height);
            let (sn, cs) = deg.to_radians().sin_cos();
            let (a, b) = (k * cs, k * sn);
            let (w, h) = (s.width / 2., s.height / 2.);
            let bp = D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR };
            let m = D2D1_BRUSH_PROPERTIES { opacity: self.fade * k0, transform: Matrix3x2 { M11: a, M12: b, M21: -b, M22: a, M31: cx - w * a + h * b, M32: cy - w * b - h * a } };
            if let Ok(b) = self.rt.CreateBitmapBrush(p, Some(&bp), Some(&m)) {
                self.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(cx - rad, cy - rad, rad * 2., rad * 2.).d2d(), radiusX: rad, radiusY: rad }, &b);
            }
        }
        true
    }

    pub fn clip(&self, q: R) {
        unsafe { self.rt.PushAxisAlignedClip(&q.d2d(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
    }
    pub fn unclip(&self) {
        unsafe { self.rt.PopAxisAlignedClip() };
    }

    fn font(&mut self, size: f32, bold: bool, al: Al, wrap: bool) -> Result<IDWriteTextFormat> {
        let k = ((size * 10.) as u32, bold, al, wrap);
        if let Some(f) = self.fonts.get(&k) {
            return Ok(f.clone());
        }
        unsafe {
            let wt = if bold { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
            // Falls back to the plain Segoe UI by itself where this one is missing.
            let mut have = BOOL_FALSE;
            let mut coll = None;
            self.dw.GetSystemFontCollection(&mut coll, false)?;
            if let Some(c) = &coll {
                let mut i = 0;
                c.FindFamilyName(w!("Segoe UI Variable Text"), &mut i, &mut have)?;
            }
            let fam: PCWSTR = if have.as_bool() { w!("Segoe UI Variable Text") } else { w!("Segoe UI") };
            let f = self.dw.CreateTextFormat(fam, None, wt, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("en-us"))?;
            f.SetTextAlignment(match al {
                Al::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Al::Mid => DWRITE_TEXT_ALIGNMENT_CENTER,
                Al::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            if wrap {
                f.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, size * 1.45, size * 1.12)?;
            } else {
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            }
            let sign = self.dw.CreateEllipsisTrimmingSign(&f)?;
            f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &sign)?;
            self.fonts.insert(k, f.clone());
            Ok(f)
        }
    }

    /// One line, centred in the height of the box and cut with dots.
    pub fn text(&mut self, s: &str, q: R, size: f32, bold: bool, al: Al, c: C) {
        self.write(s, q, size, bold, al, c, false);
    }
    pub fn para(&mut self, s: &str, q: R, size: f32, c: C) {
        self.write(s, q, size, false, Al::Left, c, true);
    }
    #[allow(clippy::too_many_arguments)]
    fn write(&mut self, s: &str, q: R, size: f32, bold: bool, al: Al, c: C, wrap: bool) {
        let s = short(s);
        let (Ok(f), Ok(b)) = (self.font(size, bold, al, wrap), self.brush(c)) else { return };
        let t: Vec<u16> = if wrap { s.encode_utf16().collect() } else { s.replace(['\n', '\r'], " ").encode_utf16().collect() };
        unsafe { self.rt.DrawText(&t, &f, &q.d2d(), &b, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL) };
    }
    /// Wrapped words. Those near the top and bottom of `view` are fainter, by
    /// how far the soft edges there reach.
    pub fn verse(&mut self, s: &str, q: R, size: f32, bold: bool, c: C, view: R, soft: (f32, f32)) {
        let mid = q.y + q.h / 2. - view.y;
        let k = |d: f32, soft: f32| if soft > 0. { (d / soft).clamp(0., 1.) } else { 1. };
        let k = k(mid, soft.0).min(k(view.h - mid, soft.1));
        self.write(s, q, size, bold, Al::Left, c.a(k * k * (3. - 2. * k)), true);
    }
    /// How wide words are on one line.
    pub fn across(&mut self, s: &str, size: f32) -> f32 {
        self.metrics(s, size, false, 4000.).widthIncludingTrailingWhitespace
    }
    /// How high the words are when they wrap.
    pub fn measure(&mut self, s: &str, size: f32, bold: bool, wide: f32) -> f32 {
        self.metrics(s, size, bold, wide).height
    }
    fn metrics(&mut self, s: &str, size: f32, bold: bool, wide: f32) -> DWRITE_TEXT_METRICS {
        let s = short(s);
        let Ok(f) = self.font(size, bold, Al::Left, true) else { return DWRITE_TEXT_METRICS::default() };
        let t: Vec<u16> = s.encode_utf16().collect();
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            if let Ok(l) = self.dw.CreateTextLayout(&t, &f, wide, 4000.) {
                let _ = l.GetMetrics(&mut m);
            }
        }
        m
    }

    /// A 24 px icon at any size; outlined, or filled when `solid`.
    pub fn icon(&mut self, d: &'static str, cx: f32, cy: f32, size: f32, c: C, solid: bool) {
        let k = d.as_ptr() as usize;
        if !self.icons.contains_key(&k) {
            if let Ok(g) = svg(&self.f, d) {
                self.icons.insert(k, g);
            }
        }
        let (Some(g), Ok(b)) = (self.icons.get(&k), self.brush(c)) else { return };
        unsafe {
            let mut was = Matrix3x2::default();
            self.rt.GetTransform(&mut was);
            let z = size / 24.;
            let (tx, ty) = (cx - size / 2., cy - size / 2.);
            let m = Matrix3x2 { M11: was.M11 * z, M12: 0., M21: 0., M22: was.M22 * z, M31: was.M31 + tx * was.M11, M32: was.M32 + ty * was.M22 };
            self.rt.SetTransform(&m);
            if solid {
                self.rt.FillGeometry(g, &b, None);
            } else {
                self.rt.DrawGeometry(g, &b, 1.5 / z, self.round().as_ref());
            }
            self.rt.SetTransform(&was);
        }
    }
}

const BOOL_FALSE: windows::core::BOOL = windows::core::BOOL(0);

/// No more than can ever be seen: text can come from anywhere, in any length.
fn short(s: &str) -> &str {
    s.char_indices().nth(1500).map_or(s, |(i, _)| &s[..i])
}
/// The part of SVG path data the icons use.
fn svg(f: &ID2D1Factory, d: &str) -> Result<ID2D1PathGeometry> {
    let (mut cmd, mut nums) = (' ', Vec::<f32>::new());
    let mut ops: Vec<(char, Vec<f32>)> = Vec::new();
    for (c, n) in tokens(d) {
        if let Some(c) = c {
            if cmd != ' ' {
                ops.push((cmd, std::mem::take(&mut nums)));
            }
            cmd = c;
        } else {
            nums.push(n);
        }
    }
    ops.push((cmd, nums));
    unsafe {
        let g = f.CreatePathGeometry()?;
        let s = g.Open()?;
        s.SetFillMode(D2D1_FILL_MODE_WINDING);
        let (mut x, mut y, mut sx, mut sy, mut open) = (0f32, 0f32, 0f32, 0f32, false);
        for (c, n) in ops {
            let rel = c.is_ascii_lowercase();
            let up = c.to_ascii_uppercase();
            let step = match up { 'M' | 'L' => 2, 'H' | 'V' => 1, 'C' => 6, 'A' => 7, _ => 0 };
            if up == 'Z' {
                if open {
                    s.EndFigure(D2D1_FIGURE_END_CLOSED);
                    open = false;
                }
                (x, y) = (sx, sy);
                continue;
            }
            if step == 0 {
                continue;
            }
            for (i, a) in n.chunks_exact(step).enumerate() {
                let (ox, oy) = if rel { (x, y) } else { (0., 0.) };
                let from = (x, y);
                if up == 'M' && i == 0 {
                    if open {
                        s.EndFigure(D2D1_FIGURE_END_OPEN);
                    }
                    (x, y) = (ox + a[0], oy + a[1]);
                    (sx, sy) = (x, y);
                    s.BeginFigure(Vector2 { X: x, Y: y }, D2D1_FIGURE_BEGIN_FILLED);
                    open = true;
                    continue;
                }
                if !open {
                    s.BeginFigure(Vector2 { X: x, Y: y }, D2D1_FIGURE_BEGIN_FILLED);
                    open = true;
                }
                match up {
                    'H' => x = ox + a[0],
                    'V' => y = oy + a[0],
                    _ => (x, y) = (ox + a[step - 2], oy + a[step - 1]),
                }
                let to = Vector2 { X: x, Y: y };
                match up {
                    'C' => s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: Vector2 { X: ox + a[0], Y: oy + a[1] }, point2: Vector2 { X: ox + a[2], Y: oy + a[3] }, point3: to }),
                    'A' => {
                        for q in arc((from.0, from.1), (x, y), a[0], a[1], a[2], a[3] > 0.5, a[4] > 0.5) {
                            s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: Vector2 { X: q[0], Y: q[1] }, point2: Vector2 { X: q[2], Y: q[3] }, point3: Vector2 { X: q[4], Y: q[5] } });
                        }
                    }
                    _ => s.AddLine(to),
                }
            }
        }
        if open {
            s.EndFigure(D2D1_FIGURE_END_OPEN);
        }
        s.Close()?;
        Ok(g)
    }
}

/// An SVG arc as curves of at most a quarter turn.
#[allow(clippy::many_single_char_names)]
fn arc(p: (f32, f32), q: (f32, f32), rx: f32, ry: f32, turn: f32, large: bool, sweep: bool) -> Vec<[f32; 6]> {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx < 1e-4 || ry < 1e-4 || p == q {
        return vec![[p.0, p.1, q.0, q.1, q.0, q.1]];
    }
    let (sn, cs) = turn.to_radians().sin_cos();
    let (dx, dy) = ((p.0 - q.0) / 2., (p.1 - q.1) / 2.);
    let (a, b) = (cs * dx + sn * dy, cs * dy - sn * dx);
    let k = (a / rx).powi(2) + (b / ry).powi(2);
    if k > 1. {
        (rx, ry) = (rx * k.sqrt(), ry * k.sqrt());
    }
    let d = (rx * b).powi(2) + (ry * a).powi(2);
    let m = (((rx * ry).powi(2) - d) / d).max(0.).sqrt() * if large == sweep { -1. } else { 1. };
    let (u, v) = (m * rx * b / ry, -m * ry * a / rx);
    let (cx, cy) = (cs * u - sn * v + (p.0 + q.0) / 2., sn * u + cs * v + (p.1 + q.1) / 2.);
    let t0 = ((b - v) / ry).atan2((a - u) / rx);
    let mut dt = ((-b - v) / ry).atan2((-a - u) / rx) - t0;
    if sweep && dt < 0. {
        dt += std::f32::consts::TAU;
    } else if !sweep && dt > 0. {
        dt -= std::f32::consts::TAU;
    }
    let n = (dt.abs() / 1.58).ceil().max(1.);
    let st = dt / n;
    let e = 4. / 3. * (st / 4.).tan();
    let at = |x: f32, y: f32| (cx + cs * rx * x - sn * ry * y, cy + sn * rx * x + cs * ry * y);
    (0..n as i32)
        .map(|i| {
            let (s1, c1) = (t0 + st * i as f32).sin_cos();
            let (s2, c2) = (t0 + st * (i + 1) as f32).sin_cos();
            let (a, b, c) = (at(c1 - e * s1, s1 + e * c1), at(c2 + e * s2, s2 - e * c2), at(c2, s2));
            [a.0, a.1, b.0, b.1, c.0, c.1]
        })
        .collect()
}

fn tokens(d: &str) -> Vec<(Option<char>, f32)> {
    let mut out = Vec::new();
    let mut n = String::new();
    let flush = |n: &mut String, out: &mut Vec<(Option<char>, f32)>| {
        if let Ok(v) = n.parse() {
            out.push((None, v));
        }
        n.clear();
    };
    for c in d.chars() {
        match c {
            '0'..='9' => n.push(c),
            '.' if !n.contains('.') => n.push(c),
            '-' if n.is_empty() => n.push(c),
            '.' | '-' => {
                flush(&mut n, &mut out);
                n.push(c);
            }
            c if c.is_ascii_alphabetic() => {
                flush(&mut n, &mut out);
                out.push((Some(c), 0.));
            }
            _ => flush(&mut n, &mut out),
        }
    }
    flush(&mut n, &mut out);
    out
}

/// Reads a picture, made small while reading so big ones cost little.
pub fn decode(b: &[u8], most: u32) -> Result<Pix> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let s = f.CreateStream()?;
        s.InitializeFromMemory(b)?;
        let dec = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        let fr = dec.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        fr.GetSize(&mut w, &mut h)?;
        let k = (f64::from(most) / f64::from(w.max(h).max(1))).min(1.);
        let (tw, th) = (((f64::from(w) * k) as u32).max(1), ((f64::from(h) * k) as u32).max(1));
        let sc = f.CreateBitmapScaler()?;
        sc.Initialize(&fr, tw, th, WICBitmapInterpolationModeFant)?;
        let cv = f.CreateFormatConverter()?;
        cv.Initialize(&sc.cast::<IWICBitmapSource>()?, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0., WICBitmapPaletteTypeCustom)?;
        let mut px = vec![0u8; (tw * th * 4) as usize];
        cv.CopyPixels(std::ptr::null(), tw * 4, &mut px)?;
        Ok(Pix { w: tw, h: th, px })
    }
}

/// A picture made small enough to keep, as a PNG file.
pub fn png(b: &[u8]) -> Result<Vec<u8>> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let s = f.CreateStream()?;
        s.InitializeFromMemory(b)?;
        let from = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        // Without the fourth byte, which many apps leave at nothing.
        let cv = f.CreateFormatConverter()?;
        cv.Initialize(&from, &GUID_WICPixelFormat24bppBGR, WICBitmapDitherTypeNone, None, 0., WICBitmapPaletteTypeCustom)?;
        let (mut w, mut h) = (0, 0);
        cv.GetSize(&mut w, &mut h)?;
        let out = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
        let enc = f.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        enc.Initialize(&out, WICBitmapEncoderNoCache)?;
        let mut to = None;
        enc.CreateNewFrame(&mut to, std::ptr::null_mut())?;
        let to = to.ok_or(E_FAIL)?;
        to.Initialize(None)?;
        to.SetSize(w, h)?;
        let mut kind = GUID_WICPixelFormat24bppBGR;
        to.SetPixelFormat(&mut kind)?;
        to.WriteSource(&cv, std::ptr::null())?;
        to.Commit()?;
        enc.Commit()?;
        let mut st = STATSTG::default();
        out.Stat(&mut st, STATFLAG_NONAME)?;
        out.Seek(0, STREAM_SEEK_SET, None)?;
        let mut v = vec![0u8; st.cbSize as usize];
        out.Read(v.as_mut_ptr().cast(), v.len() as u32, None).ok()?;
        Ok(v)
    }
}

/// What the glass is made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glass {
    pub base: C,
    /// How much of `base` lies over what is behind: 1 lets nothing through.
    pub cover: f32,
    /// How strong the colours behind come through.
    pub vivid: f32,
    /// How much light falls on it from above.
    pub sheen: f32,
    /// Two lights inside it, from the top left and the bottom right.
    pub lights: Option<(C, C)>,
    pub blur: i32,
}
/// Turns what is behind into glass, once, so drawing it is a single picture.
pub fn frost(p: &mut Pix, m: &Glass, light: bool) {
    blur(p, m.blur);
    let (w, h) = (p.w.max(1) as usize, p.h.max(1) as f32);
    for (i, px) in p.px.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / h);
        let c = C(f32::from(px[2]) / 255., f32::from(px[1]) / 255., f32::from(px[0]) / 255., 1.);
        let l = 0.3 * c.0 + 0.59 * c.1 + 0.11 * c.2;
        let grey = C(l, l, l, 1.);
        // Bright places behind are held back, so words stay readable on them.
        let k = if light { 1. } else { 1. - 0.42 * l };
        let c = grey.mix(c, m.vivid);
        let mut c = C(c.0 * k, c.1 * k, c.2 * k, 1.).mix(m.base, m.cover);
        if let Some((a, b)) = m.lights {
            c = c.mix(a, a.3 * (1. - x * 0.8 - y * 1.1).max(0.)).mix(b, b.3 * (x * 0.5 + y * 1.2 - 0.75).max(0.));
        }
        let c = c.mix(C(1., 1., 1., 1.), m.sheen * (1. - y * 1.5).max(0.).powi(2)).mix(C(0., 0., 0., 1.), m.sheen * 1.2 * (y - 0.5).max(0.));
        for (o, v) in px[..3].iter_mut().zip([c.2, c.1, c.0]) {
            *o = (v.clamp(0., 1.) * 255.).round() as u8;
        }
    }
}
/// Fine grey noise, the same every time.
pub fn noise(seed: &mut u32) -> f32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed as f32 / u32::MAX as f32
}
fn grain() -> Pix {
    let mut seed = 0x2545_F491;
    let px = (0..128 * 128).flat_map(|_| {
        let v = noise(&mut seed) - 0.5;
        let a = (v.abs() * 11.) as u8;
        [if v > 0. { a } else { 0 }; 3].into_iter().chain([a])
    }).collect();
    Pix { w: 128, h: 128, px }
}

pub fn blur(p: &mut Pix, rad: i32) {
    let (w, h) = (p.w as i32, p.h as i32);
    for _ in 0..3 {
        for (n, m, a, b) in [(w, h, 1, w), (h, w, w, 1)] {
            let src = p.px.clone();
            for j in 0..m {
                for i in 0..n {
                    for c in 0..4 {
                        let s: u32 = (-rad..=rad).map(|o| u32::from(src[(((i + o).clamp(0, n - 1) * a + j * b) * 4 + c) as usize])).sum();
                        p.px[((i * a + j * b) * 4 + c) as usize] = (s / (rad * 2 + 1) as u32) as u8;
                    }
                }
            }
        }
    }
}

/// The hue that fills most of a picture, and how strong it is. None for grey
/// ones. The method is PixelPerch's (MIT).
pub fn hue(p: &Pix) -> Option<(f32, f32)> {
    let mut b = [[0f32; 4]; 24];
    for q in p.px.chunks_exact(4) {
        let (bl, g, rd) = (f32::from(q[0]) / 255., f32::from(q[1]) / 255., f32::from(q[2]) / 255.);
        let v = rd.max(g).max(bl);
        let d = v - rd.min(g).min(bl);
        if d <= 0. {
            continue;
        }
        let h = 60. * if v == rd { ((g - bl) / d).rem_euclid(6.) } else if v == g { (bl - rd) / d + 2. } else { (rd - g) / d + 4. };
        let (s, a) = (d / v, h.to_radians());
        let w = s * v;
        let e = &mut b[(h / 15.) as usize % 24];
        for (e, x) in e.iter_mut().zip([w, a.sin() * w, a.cos() * w, s * w]) {
            *e += x;
        }
    }
    let best = (0..24).map(|i| (0..4).map(|k| b[(i + 23) % 24][k] + b[i][k] + b[(i + 1) % 24][k]).collect::<Vec<_>>()).max_by(|a, b| a[0].total_cmp(&b[0]))?;
    if best[0] / ((p.w * p.h) as f32) < 0.01 {
        return None;
    }
    Some((best[1].atan2(best[2]).to_degrees().rem_euclid(360.), best[3] / best[0]))
}

pub fn hsv(h: f32, s: f32, v: f32) -> C {
    let f = |n: f32| {
        let k = (n + h / 60.) % 6.;
        v - v * s * k.min(4. - k).clamp(0., 1.)
    };
    C(f(5.), f(3.), f(1.), 1.)
}
