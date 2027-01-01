//! Camada fina sobre Direct2D e DirectWrite. As medidas são em pixels lógicos (96 DPI).
//! O Direct2D usa a placa de vídeo e cai sozinho para a CPU quando não há uma.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use windows::core::{w, Interface, Result, HSTRING};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

/// Retângulo: x, y, largura, altura.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ret(pub f32, pub f32, pub f32, pub f32);

impl Ret {
    pub fn contem(&self, x: f32, y: f32) -> bool {
        x >= self.0 && x < self.0 + self.2 && y >= self.1 && y < self.1 + self.3
    }
    pub fn crescer(&self, d: f32) -> Ret {
        Ret(self.0 - d, self.1 - d, self.2 + 2.0 * d, self.3 + 2.0 * d)
    }
    fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.0, top: self.1, right: self.0 + self.2, bottom: self.1 + self.3 }
    }
}

/// Cor 0xRRGGBB com opacidade.
#[derive(Clone, Copy)]
pub struct Cor(pub u32, pub f32);

impl Cor {
    pub fn misturar(self, outra: Cor, t: f32) -> Cor {
        let canal = |d: u32| {
            let (a, b) = ((self.0 >> d & 255) as f32, (outra.0 >> d & 255) as f32);
            ((a + (b - a) * t).round() as u32) << d
        };
        Cor(canal(16) | canal(8) | canal(0), self.1 + (outra.1 - self.1) * t)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lado {
    Esquerda,
    Centro,
    Direita,
}

struct Recursos {
    alvo: ID2D1HwndRenderTarget,
    pincel: ID2D1SolidColorBrush,
    logo: ID2D1Bitmap,
}

pub struct Pintor {
    janela: HWND,
    fabrica: ID2D1Factory,
    escrita: IDWriteFactory,
    formatos: RefCell<HashMap<(u32, i32, Lado, bool), IDWriteTextFormat>>,
    recursos: RefCell<Option<Recursos>>,
    /// Multiplica a opacidade de tudo; usado para aparecer e sumir em bloco.
    pub opacidade: Cell<f32>,
}

const LOGO: &[u8; 64 * 64 * 4] = include_bytes!("../recursos/logo.bgra");

impl Pintor {
    pub fn novo(janela: HWND) -> Result<Pintor> {
        unsafe {
            Ok(Pintor {
                janela,
                fabrica: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                escrita: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                formatos: RefCell::default(),
                recursos: RefCell::default(),
                opacidade: Cell::new(1.0),
            })
        }
    }

    fn tamanho(&self) -> D2D_SIZE_U {
        let mut r = RECT::default();
        let _ = unsafe { GetClientRect(self.janela, &mut r) };
        D2D_SIZE_U { width: r.right.max(1) as u32, height: r.bottom.max(1) as u32 }
    }

    fn criar(&self, dpi: f32) -> Result<Recursos> {
        unsafe {
            let alvo = self.fabrica.CreateHwndRenderTarget(
                &D2D1_RENDER_TARGET_PROPERTIES { dpiX: dpi, dpiY: dpi, ..Default::default() },
                &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                    hwnd: self.janela,
                    pixelSize: self.tamanho(),
                    presentOptions: D2D1_PRESENT_OPTIONS_NONE,
                },
            )?;
            alvo.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let pincel = alvo.CreateSolidColorBrush(&cor(Cor(0, 1.0), 1.0), None)?;
            let logo = alvo.CreateBitmap(
                D2D_SIZE_U { width: 64, height: 64 },
                Some(LOGO.as_ptr() as _),
                64 * 4,
                &D2D1_BITMAP_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                },
            )?;
            Ok(Recursos { alvo, pincel, logo })
        }
    }

    /// Desenha um quadro. Se a placa de vídeo reiniciar, o próximo quadro recria tudo.
    pub fn quadro(&self, dpi: f32, desenhar: impl FnOnce()) -> Result<()> {
        if self.recursos.borrow().is_none() {
            let r = self.criar(dpi)?;
            *self.recursos.borrow_mut() = Some(r);
        }
        let alvo = self.recursos.borrow().as_ref().unwrap().alvo.clone();
        unsafe {
            let (quer, tem) = (self.tamanho(), alvo.GetPixelSize());
            if (quer.width, quer.height) != (tem.width, tem.height) {
                let _ = alvo.Resize(&quer);
            }
            alvo.SetDpi(dpi, dpi);
            alvo.BeginDraw();
            self.opacidade.set(1.0);
            desenhar();
            if alvo.EndDraw(None, None).is_err() {
                *self.recursos.borrow_mut() = None;
            }
        }
        Ok(())
    }

    fn com(&self, c: Cor, f: impl FnOnce(&ID2D1HwndRenderTarget, &ID2D1SolidColorBrush)) {
        if let Some(r) = self.recursos.borrow().as_ref() {
            unsafe { r.pincel.SetColor(&cor(c, self.opacidade.get())) };
            f(&r.alvo, &r.pincel);
        }
    }

    pub fn caixa(&self, r: Ret, raio: f32, c: Cor) {
        let rr = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: raio, radiusY: raio };
        self.com(c, |a, p| unsafe { a.FillRoundedRectangle(&rr, p) });
    }

    pub fn borda(&self, r: Ret, raio: f32, largura: f32, c: Cor) {
        let rr = D2D1_ROUNDED_RECT { rect: r.crescer(-largura / 2.0).d2d(), radiusX: raio, radiusY: raio };
        self.com(c, |a, p| unsafe { a.DrawRoundedRectangle(&rr, p, largura, None) });
    }

    pub fn circulo(&self, x: f32, y: f32, raio: f32, c: Cor) {
        let e = D2D1_ELLIPSE { point: ponto(x, y), radiusX: raio, radiusY: raio };
        self.com(c, |a, p| unsafe { a.FillEllipse(&e, p) });
    }

    pub fn linhas(&self, pontos: &[(f32, f32)], largura: f32, c: Cor) {
        self.com(c, |a, p| {
            for d in pontos.windows(2) {
                unsafe { a.DrawLine(ponto(d[0].0, d[0].1), ponto(d[1].0, d[1].1), p, largura, None) };
            }
        });
    }

    pub fn poligono(&self, pontos: &[(f32, f32)], c: Cor) {
        let forma = || -> Result<ID2D1PathGeometry> {
            unsafe {
                let g = self.fabrica.CreatePathGeometry()?;
                let s = g.Open()?;
                s.BeginFigure(ponto(pontos[0].0, pontos[0].1), D2D1_FIGURE_BEGIN_FILLED);
                for p in &pontos[1..] {
                    s.AddLine(ponto(p.0, p.1));
                }
                s.EndFigure(D2D1_FIGURE_END_CLOSED);
                s.Close()?;
                Ok(g)
            }
        };
        if let Ok(g) = forma() {
            self.com(c, |a, p| unsafe { a.FillGeometry(&g, p, None) });
        }
    }

    fn paradas(&self, a: &ID2D1HwndRenderTarget, cores: &[(f32, Cor)]) -> Result<ID2D1GradientStopCollection> {
        let v: Vec<_> = cores
            .iter()
            .map(|(p, c)| D2D1_GRADIENT_STOP { position: *p, color: cor(*c, self.opacidade.get()) })
            .collect();
        unsafe { a.CreateGradientStopCollection(&v, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) }
    }

    /// Caixa com degradê de `de` (ponto inicial) até `ate` (ponto final).
    pub fn degrade(&self, r: Ret, raio: f32, de: (f32, f32), ate: (f32, f32), cores: &[(f32, Cor)]) {
        let rr = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: raio, radiusY: raio };
        self.com(Cor(0, 0.0), |a, _| unsafe {
            let Ok(paradas) = self.paradas(a, cores) else { return };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: ponto(de.0, de.1),
                endPoint: ponto(ate.0, ate.1),
            };
            if let Ok(b) = a.CreateLinearGradientBrush(&props, None, &paradas) {
                a.FillRoundedRectangle(&rr, &b);
            }
        });
    }

    /// Mancha de luz redonda que some nas bordas.
    pub fn brilho(&self, x: f32, y: f32, raio: f32, c: Cor) {
        self.com(Cor(0, 0.0), |a, _| unsafe {
            let Ok(paradas) = self.paradas(a, &[(0.0, c), (1.0, Cor(c.0, 0.0))]) else { return };
            let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: ponto(x, y),
                gradientOriginOffset: ponto(0.0, 0.0),
                radiusX: raio,
                radiusY: raio,
            };
            if let Ok(b) = a.CreateRadialGradientBrush(&props, None, &paradas) {
                a.FillEllipse(&D2D1_ELLIPSE { point: ponto(x, y), radiusX: raio, radiusY: raio }, &b);
            }
        });
    }

    pub fn logo(&self, r: Ret, raio: f32) {
        if let Some(rec) = self.recursos.borrow().as_ref() {
            unsafe {
                let props = D2D1_BRUSH_PROPERTIES {
                    opacity: self.opacidade.get(),
                    transform: Matrix3x2 { M11: r.2 / 64.0, M12: 0.0, M21: 0.0, M22: r.3 / 64.0, M31: r.0, M32: r.1 },
                };
                if let Ok(b) = rec.alvo.CreateBitmapBrush(&rec.logo, None, Some(&props)) {
                    let rr = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: raio, radiusY: raio };
                    rec.alvo.FillRoundedRectangle(&rr, &b);
                }
            }
        }
    }

    /// Escala em torno de um ponto até a próxima chamada. `1.0` volta ao normal.
    pub fn escala(&self, x: f32, y: f32, e: f32) {
        let m = Matrix3x2 { M11: e, M12: 0.0, M21: 0.0, M22: e, M31: x - x * e, M32: y - y * e };
        self.com(Cor(0, 0.0), |a, _| unsafe { a.SetTransform(&m) });
    }

    /// `varias` permite quebrar linhas; sem isso, o que não couber vira reticências.
    fn formato(&self, tam: f32, peso: i32, lado: Lado, varias: bool) -> Result<IDWriteTextFormat> {
        let chave = ((tam * 10.0) as u32, peso, lado, varias);
        if let Some(f) = self.formatos.borrow().get(&chave) {
            return Ok(f.clone());
        }
        let f = unsafe {
            let f = self.escrita.CreateTextFormat(
                w!("Segoe UI"),
                None,
                DWRITE_FONT_WEIGHT(peso),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                tam,
                w!("pt-br"),
            )?;
            f.SetTextAlignment(match lado {
                Lado::Esquerda => DWRITE_TEXT_ALIGNMENT_LEADING,
                Lado::Centro => DWRITE_TEXT_ALIGNMENT_CENTER,
                Lado::Direita => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            if !varias {
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                let corte = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
                let sinal = self.escrita.CreateEllipsisTrimmingSign(&f)?;
                f.SetTrimming(&corte, &sinal)?;
            }
            f
        };
        self.formatos.borrow_mut().insert(chave, f.clone());
        Ok(f)
    }

    fn escrever(&self, s: &str, r: Ret, f: Result<IDWriteTextFormat>, c: Cor) {
        let Ok(f) = f else { return };
        let s: Vec<u16> = s.encode_utf16().collect();
        self.com(c, |a, p| unsafe {
            a.DrawText(&s, &f, &r.d2d(), p, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL)
        });
    }

    /// Uma linha, centrada na altura da caixa.
    pub fn texto(&self, s: &str, r: Ret, tam: f32, peso: i32, lado: Lado, c: Cor) {
        self.escrever(s, r, self.formato(tam, peso, lado, false), c);
    }

    pub fn paragrafo(&self, s: &str, r: Ret, tam: f32, c: Cor) {
        self.escrever(s, r, self.formato(tam, 400, Lado::Esquerda, true), c);
    }

    /// Largura e altura que o texto ocupa.
    pub fn medir(&self, s: &str, tam: f32, peso: i32, largura: Option<f32>) -> (f32, f32) {
        let medida = || -> Result<(f32, f32)> {
            unsafe {
                let f = self.formato(tam, peso, Lado::Esquerda, largura.is_some())?;
                let l = self.escrita.CreateTextLayout(HSTRING::from(s).as_wide(), &f, largura.unwrap_or(4000.0), 4000.0)?;
                let mut m = DWRITE_TEXT_METRICS::default();
                l.cast::<IDWriteTextLayout>()?.GetMetrics(&mut m)?;
                Ok((m.widthIncludingTrailingWhitespace, m.height))
            }
        };
        medida().unwrap_or((0.0, 0.0))
    }
}

fn ponto(x: f32, y: f32) -> D2D_POINT_2F {
    D2D_POINT_2F { x, y }
}

fn cor(c: Cor, opacidade: f32) -> D2D1_COLOR_F {
    let canal = |d: u32| (c.0 >> d & 255) as f32 / 255.0;
    D2D1_COLOR_F { r: canal(16), g: canal(8), b: canal(0), a: c.1 * opacidade }
}
