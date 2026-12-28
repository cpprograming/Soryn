//! Bildschirmfotos und Drucken.

use crate::browser::{Browser, BAR};
use noryx::layout::{Item, Rect};
use noryx::{Canvas, DisplayList};
use std::io::Write;
use std::path::{Path, PathBuf};

/// A4 bei 96 dpi; gedruckt wird in doppelter Auflösung.
const PAGE: (f32, f32) = (794.0, 1123.0);
const MARGIN: f32 = 40.0;
const SHARP: f32 = 2.0;
const MAX_PAGES: usize = 100;
/// Höhere Ganzseiten-Fotos werden abgeschnitten.
pub const MAX_HEIGHT: f32 = 16_000.0;

pub fn save_png(path: &Path, pixels: &[u32], width: usize, height: usize) -> Result<(), String> {
    let out = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(out), width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder
        .write_header()
        .and_then(|mut w| w.write_image_data(&rgb(pixels)))
        .map_err(|e| e.to_string())
}

fn rgb(pixels: &[u32]) -> Vec<u8> {
    pixels
        .iter()
        .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
        .collect()
}

/// Ein freier Dateiname im ersten vorhandenen Ordner aus `folders`.
pub fn free_name(folders: &[&str], stem: &str, ending: &str) -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .ok_or("Kein Benutzerordner gefunden.")?;
    let folder = folders
        .iter()
        .map(|f| home.join(f))
        .find(|f| f.is_dir())
        .unwrap_or(home);
    (1..10_000)
        .map(|n| folder.join(format!("{stem}-{n}.{ending}")))
        .find(|p| !p.exists())
        .ok_or_else(|| "Kein freier Dateiname.".into())
}

/// Foto der offenen Seite, sichtbarer Teil oder ganz.
pub fn screenshot(
    browser: &mut Browser,
    width: usize,
    height: usize,
    all: bool,
) -> Result<PathBuf, String> {
    let (pixels, height) = if all {
        browser.full_page(width, MAX_HEIGHT)?
    } else {
        let mut pixels = vec![0; width * height];
        browser.draw(&mut Canvas {
            scale: 1.0,
            pixels: &mut pixels,
            width,
            height,
        });
        let bar = (BAR as usize).min(height);
        (pixels.split_off(width * bar), height - bar)
    };
    let path = free_name(&["Bilder", "Pictures"], "Soryn-Foto", "png")?;
    save_png(&path, &pixels, width, height)?;
    Ok(path)
}

fn scaled(list: &DisplayList, factor: f32, shift: f32) -> DisplayList {
    let place = |r: &Rect| Rect {
        x: (r.x + shift) * factor,
        y: (r.y + shift) * factor,
        w: r.w * factor,
        h: r.h * factor,
    };
    // Gedruckt wird ohne Scrollen: Festgehaltenes steht, wo es anfangs steht.
    let held = list.pinned.iter().flat_map(|p| &p.items);
    let items = list
        .items
        .iter()
        .chain(held)
        .map(|item| match item {
            Item::Rect { rect, color } => Item::Rect {
                rect: place(rect),
                color: *color,
            },
            Item::Text {
                x,
                baseline,
                text,
                size,
                bold,
                color,
            } => Item::Text {
                x: (x + shift) * factor,
                baseline: (baseline + shift) * factor,
                text: text.clone(),
                size: size * factor,
                bold: *bold,
                color: *color,
            },
            Item::Image { rect, image } => Item::Image {
                rect: place(rect),
                image: image.clone(),
            },
        })
        .collect();
    DisplayList {
        images: Vec::new(),
        items,
        links: Vec::new(),
        height: (list.height + 2.0 * shift) * factor,
        complete: true,
        background: list.background,
        pinned: Vec::new(),
    }
}

/// Wo die nächste Druckseite beginnt: möglichst nicht mitten in einer Zeile.
fn page_end(list: &DisplayList, start: f32, height: f32) -> f32 {
    let mut end = start + height;
    loop {
        let cut = list.items.iter().find_map(|item| match item {
            Item::Text { baseline, size, .. } => {
                let (top, bottom) = (baseline - size, baseline + size * 0.3);
                (top < end && bottom > end && top > start).then_some(top)
            }
            _ => None,
        });
        match cut {
            Some(top) => end = top,
            None => return end,
        }
    }
}

/// Die offene Seite als PDF mit A4-Seiten.
pub fn print_document(browser: &mut Browser) -> Result<Vec<u8>, String> {
    let mut pages = Vec::new();
    let (width, height) = ((PAGE.0 * SHARP) as usize, (PAGE.1 * SHARP) as usize);
    if let Some(pdf) = &mut browser.pdf {
        for number in 0..pdf.page_count().min(MAX_PAGES) {
            if let Some(image) = pdf.render(number, width as f32) {
                let size = (image.width as usize, image.height as usize);
                pages.push(compress(&image.pixels, size.0, size.1)?);
            }
        }
    } else {
        let list = browser.layout_for(PAGE.0 - 2.0 * MARGIN);
        let list = scaled(&list, SHARP, MARGIN);
        let (margin, body) = (MARGIN * SHARP, (PAGE.1 - 2.0 * MARGIN) * SHARP);
        let mut start = margin;
        while start < list.height - margin && pages.len() < MAX_PAGES {
            let end = page_end(&list, start, body);
            let mut pixels = vec![0; width * height];
            let mut canvas = Canvas {
                scale: 1.0,
                pixels: &mut pixels,
                width,
                height,
            };
            canvas.page(&list, &browser.fonts, start - margin, 0.0);
            // Ränder und angeschnittene Zeilen abdecken.
            let white = |y: f32, h: f32| Rect {
                x: 0.0,
                y,
                w: width as f32,
                h,
            };
            canvas.fill(white(0.0, margin), 0xffffff);
            let bottom = end - start + margin;
            canvas.fill(white(bottom, height as f32 - bottom), 0xffffff);
            pages.push(compress(&pixels, width, height)?);
            start = end;
        }
    }
    if pages.is_empty() {
        return Err("Nichts zu drucken.".into());
    }
    Ok(pdf_file(&pages))
}

struct Sheet {
    width: usize,
    height: usize,
    data: Vec<u8>,
}

fn compress(pixels: &[u32], width: usize, height: usize) -> Result<Sheet, String> {
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(&rgb(pixels)).map_err(|e| e.to_string())?;
    let data = encoder.finish().map_err(|e| e.to_string())?;
    Ok(Sheet {
        width,
        height,
        data,
    })
}

/// Ein schlichtes PDF: jede Seite ist ein Bild in A4-Breite.
fn pdf_file(sheets: &[Sheet]) -> Vec<u8> {
    let mut out = b"%PDF-1.5\n".to_vec();
    let mut offsets = Vec::new();
    let object = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, body: &[u8]| {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    };
    // 1 Katalog, 2 Seitenbaum, dann je Seite: Seite, Inhalt, Bild.
    object(&mut out, &mut offsets, b"<</Type/Catalog/Pages 2 0 R>>");
    let kids: String = (0..sheets.len())
        .map(|i| format!("{} 0 R ", 3 + 3 * i))
        .collect();
    let tree = format!("<</Type/Pages/Count {}/Kids[{kids}]>>", sheets.len());
    object(&mut out, &mut offsets, tree.as_bytes());
    for (i, sheet) in sheets.iter().enumerate() {
        let id = 3 + 3 * i;
        // A4 ist 595 Punkt breit.
        let (w, h) = (595.0, 595.0 * sheet.height as f32 / sheet.width as f32);
        let page = format!(
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 {w} {h:.0}]/Contents {} 0 R\
             /Resources<</XObject<</B {} 0 R>>>>>>",
            id + 1,
            id + 2
        );
        object(&mut out, &mut offsets, page.as_bytes());
        let draw = format!("q {w} 0 0 {h:.0} 0 0 cm /B Do Q");
        let content = format!("<</Length {}>>stream\n{draw}\nendstream", draw.len());
        object(&mut out, &mut offsets, content.as_bytes());
        let mut image = format!(
            "<</Type/XObject/Subtype/Image/Width {}/Height {}/ColorSpace/DeviceRGB\
             /BitsPerComponent 8/Filter/FlateDecode/Length {}>>stream\n",
            sheet.width,
            sheet.height,
            sheet.data.len()
        )
        .into_bytes();
        image.extend_from_slice(&sheet.data);
        image.extend_from_slice(b"\nendstream");
        object(&mut out, &mut offsets, &image);
    }
    let table = out.len();
    let count = offsets.len() + 1;
    out.extend_from_slice(format!("xref\n0 {count}\n0000000000 65535 f \n").as_bytes());
    for offset in offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<</Size {count}/Root 1 0 R>>\nstartxref\n{table}\n%%EOF\n").as_bytes(),
    );
    out
}

/// Schickt das PDF an den Drucker; klappt das nicht, wird es gespeichert.
pub fn send_to_printer(pdf: &[u8], folder: &Path) -> Result<String, String> {
    let path = folder.join("druck.pdf");
    crate::vault::write_private(&path, pdf)?;
    #[cfg(windows)]
    let (program, arguments, done) = (
        "cmd",
        vec!["/c", "start", ""],
        "Im PDF-Programm geöffnet – dort drucken.",
    );
    #[cfg(not(windows))]
    let (program, arguments, done) = ("lp", Vec::<&str>::new(), "An den Drucker geschickt.");
    let sent = std::process::Command::new(program)
        .args(arguments)
        .arg(&path)
        .output()
        .is_ok_and(|o| o.status.success());
    if sent {
        return Ok(done.into());
    }
    let target = free_name(&["Dokumente", "Documents"], "Soryn-Druck", "pdf")?;
    crate::vault::write_private(&target, pdf)?;
    Ok(format!("Kein Drucker. Gespeichert: {}", target.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::load::Loaded;
    use noryx::Page;

    #[test]
    fn long_pages_become_several_readable_pdf_pages() {
        let html = format!("<body>{}", "<p>Eine Zeile Text</p>".repeat(120));
        let mut browser = Browser::new();
        browser.show(Loaded {
            url: url::Url::parse("https://a.test/").unwrap(),
            page: Page::parse(&html),
            pdf: None,
            blocked: 0,
            scripts: Vec::new(),
            later: Vec::new(),
            scripted: false,
        });
        let pdf = print_document(&mut browser).unwrap();
        // Unser eigener PDF-Anzeiger muss das lesen können.
        let mut view = crate::pdf::PdfView::open(pdf).unwrap();
        assert!(view.page_count() >= 3);
        let first = view.render(0, 400.0).unwrap();
        assert!(first.pixels.contains(&0xffffffff));
        assert!(first.pixels.iter().any(|&p| p & 0xff < 0x80), "Schrift");

        let (pixels, height) = browser.full_page(500, 16_000.0).unwrap();
        assert!(height > 2000 && pixels.len() == 500 * height);
    }
}
