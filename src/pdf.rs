//! PDF anzeigen: Seiten werden erst berechnet, wenn sie sichtbar sind.
//!
//! PDFs stammen aus fremden Quellen. Stürzt der Zeichner bei einer kaputten
//! Datei ab, wird das abgefangen und nur diese Seite bleibt leer.

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{render, PixmapSettings, RenderCache, RenderSettings};
use noryx::layout::{Item, Rect};
use noryx::{DisplayList, Image};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;

const GAP: f32 = 12.0;
/// So viele berechnete Seiten außerhalb des Fensters bleiben liegen.
const SPARE: usize = 2;

pub struct PdfView {
    pdf: Pdf,
    /// Seitengrößen in PDF-Punkten.
    sizes: Vec<(f32, f32)>,
    /// Zuletzt berechnete Seiten: Nummer, Breite in Pixeln, Bild.
    cache: Vec<(usize, u16, Arc<Image>)>,
    pub zoom: f32,
}

impl PdfView {
    pub fn open(data: Vec<u8>) -> Result<PdfView, String> {
        let broken = "Diese PDF-Datei ist beschädigt oder verschlüsselt.";
        catch_unwind(move || {
            let pdf = Pdf::new(data).map_err(|_| broken.to_string())?;
            let sizes: Vec<(f32, f32)> = pdf
                .pages()
                .iter()
                .map(|p| p.render_dimensions())
                .map(|(w, h)| (w.clamp(1.0, 14_400.0), h.clamp(1.0, 14_400.0)))
                .collect();
            if sizes.is_empty() {
                return Err(broken.to_string());
            }
            Ok(PdfView {
                pdf,
                sizes,
                cache: Vec::new(),
                zoom: 1.0,
            })
        })
        .unwrap_or_else(|_| Err(broken.to_string()))
    }

    /// Größe einer Seite auf dem Bildschirm.
    fn size(&self, page: usize, width: f32) -> (f32, f32) {
        let (w, h) = self.sizes[page];
        // Höchstens in natürlicher Größe (96 dpi), schmaler wenn nötig.
        let fit = (width - 2.0 * GAP).max(50.0).min(w * 4.0 / 3.0);
        let shown = (fit * self.zoom).min(2000.0).floor();
        (shown, (shown * h / w).min(8000.0).floor())
    }

    fn top(&self, page: usize, width: f32) -> f32 {
        GAP + (0..page).map(|i| self.size(i, width).1 + GAP).sum::<f32>()
    }

    /// „3 / 12“ für die Seite am oberen Rand.
    pub fn position(&self, width: f32, scroll: f32) -> String {
        let mut bottom = GAP;
        let current = (0..self.sizes.len())
            .find(|&i| {
                bottom += self.size(i, width).1 + GAP;
                bottom > scroll + 100.0
            })
            .unwrap_or(self.sizes.len() - 1);
        format!("{} / {}", current + 1, self.sizes.len())
    }

    /// Wohin gescrollt werden muss, um die Seite `number` (ab 1) zu sehen.
    pub fn scroll_to(&self, number: usize, width: f32) -> f32 {
        let page = number.clamp(1, self.sizes.len()) - 1;
        self.top(page, width) - GAP
    }

    /// Zeichenliste mit allen Seiten, die zwischen `from` und `to` liegen.
    pub fn layout(&mut self, width: f32, from: f32, to: f32) -> DisplayList {
        let mut items = Vec::new();
        let mut visible = Vec::new();
        let mut y = GAP;
        for page in 0..self.sizes.len() {
            let (w, h) = self.size(page, width);
            if y + h >= from && y <= to {
                let rect = Rect {
                    x: ((width - w) / 2.0).max(0.0).floor(),
                    y,
                    w,
                    h,
                };
                items.push(Item::Rect {
                    rect,
                    color: 0xffffff,
                });
                visible.push(page);
                if let Some(image) = self.render(page, w) {
                    items.push(Item::Image { rect, image });
                }
            }
            y += h + GAP;
        }
        // Alte Seiten verwerfen, damit der Speicher nicht wächst.
        let mut spare = SPARE;
        for i in (0..self.cache.len()).rev() {
            if !visible.contains(&self.cache[i].0) {
                if spare == 0 {
                    self.cache.remove(i);
                } else {
                    spare -= 1;
                }
            }
        }
        DisplayList {
            images: Vec::new(),
            items,
            links: Vec::new(),
            height: y,
            complete: true,
            background: 0x525659,
            pinned: Vec::new(),
        }
    }

    pub fn page_count(&self) -> usize {
        self.sizes.len()
    }

    pub fn render(&mut self, page: usize, width: f32) -> Option<Arc<Image>> {
        let width = width as u16;
        if let Some((.., image)) = self.cache.iter().find(|c| c.0 == page && c.1 == width) {
            return Some(image.clone());
        }
        let (pw, ph) = self.sizes[page];
        let scale = f32::from(width) / pw;
        if ph * scale > 8000.0 {
            return None;
        }
        let pdf = &self.pdf;
        let pixmap = catch_unwind(AssertUnwindSafe(|| {
            render(
                &pdf.pages()[page],
                &RenderCache::new(),
                &InterpreterSettings::default(),
                &RenderSettings::default(),
                &PixmapSettings {
                    x_scale: scale,
                    y_scale: scale,
                    bg_color: WHITE,
                },
            )
        }))
        .ok()?;
        // Weißer Hintergrund: alle Punkte sind deckend.
        let pixels = pixmap
            .data_as_u8_slice()
            .chunks_exact(4)
            .map(|p| u32::from_be_bytes([0xff, p[0], p[1], p[2]]))
            .collect();
        let image = Arc::new(Image {
            width: u32::from(pixmap.width()),
            height: u32::from(pixmap.height()),
            pixels,
        });
        self.cache.retain(|c| c.0 != page);
        self.cache.push((page, width, image.clone()));
        Some(image)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fünf Seiten mit je einem schwarzen Quadrat.
    fn sample() -> Vec<u8> {
        let mut pdf = String::from(
            "%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
             2 0 obj<</Type/Pages/Count 5/Kids[4 0 R 5 0 R 6 0 R 7 0 R 8 0 R]>>endobj\n",
        );
        let content = "0 0 0 rg 0 0 100 100 re f";
        pdf.push_str(&format!(
            "3 0 obj<</Length {}>>stream\n{content}\nendstream endobj\n",
            content.len()
        ));
        for number in 4..9 {
            pdf.push_str(&format!(
                "{number} 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]\
                 /Contents 3 0 R>>endobj\n"
            ));
        }
        pdf.push_str("trailer<</Root 1 0 R>>\n%%EOF");
        pdf.into_bytes()
    }

    #[test]
    fn renders_only_what_is_visible() {
        let mut view = PdfView::open(sample()).unwrap();
        let list = view.layout(800.0, 0.0, 200.0);
        let images: Vec<_> = list
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Image { image, .. } => Some(image),
                _ => None,
            })
            .collect();
        assert_eq!(images.len(), 1);
        assert!(images[0].pixels.contains(&0xff000000));
        assert!(images[0].pixels.contains(&0xffffffff));
        for i in 0..5 {
            let top = view.scroll_to(i + 1, 800.0);
            view.layout(800.0, top, top + 200.0);
        }
        assert!(view.cache.len() <= 2 + SPARE);
        assert_eq!(view.position(800.0, view.scroll_to(3, 800.0)), "3 / 5");
    }

    #[test]
    fn broken_files_are_rejected() {
        for data in [&b""[..], b"%PDF-1.7", b"%PDF-1.4\n\xff\xff\xff"] {
            assert!(PdfView::open(data.to_vec()).is_err());
        }
    }
}
