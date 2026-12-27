//! Das Rad der rechten Maustaste: halten, in eine Richtung ziehen, loslassen.
//! Wer nicht ziehen mag, lässt los und klickt. „Zurück“ liegt immer links.

use noryx::layout::Rect;
use noryx::{Canvas, Fonts};
use url::Url;

/// So weit muss man ziehen, damit die Richtung zählt.
const DRAG: f32 = 40.0;
const SIZE: (f32, f32) = (150.0, 44.0);
/// Abstand der vier Knöpfe von der Mitte.
const OUT: (f32, f32) = (115.0, 66.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Left,
    Up,
    Right,
    Down,
}

const WAYS: [Way; 4] = [Way::Left, Way::Up, Way::Right, Way::Down];

pub struct Wheel {
    /// Wo gedrückt wurde; von hier aus zählt das Ziehen.
    press: (f32, f32),
    /// Mitte der Knöpfe, so gelegt, dass alle ins Fenster passen.
    center: (f32, f32),
    /// Der Link unter dem Zeiger, falls es einer war.
    pub link: Option<Url>,
    /// Losgelassen, ohne zu ziehen: nun wird geklickt.
    pub stays: bool,
    pub hover: Option<Way>,
}

impl Wheel {
    /// `area` ist links, oben, rechts, unten.
    pub fn new(press: (f32, f32), link: Option<Url>, area: (f32, f32, f32, f32)) -> Wheel {
        let fit = |v: f32, low: f32, high: f32| v.min(high).max(low);
        let reach = (OUT.0 + SIZE.0 / 2.0, OUT.1 + SIZE.1 / 2.0);
        let center = (
            fit(press.0, area.0 + reach.0, area.2 - reach.0),
            fit(press.1, area.1 + reach.1, area.3 - reach.1),
        );
        Wheel {
            press,
            center,
            link,
            stays: false,
            hover: None,
        }
    }

    fn button(&self, way: Way) -> Rect {
        let (dx, dy) = match way {
            Way::Left => (-OUT.0, 0.0),
            Way::Up => (0.0, -OUT.1),
            Way::Right => (OUT.0, 0.0),
            Way::Down => (0.0, OUT.1),
        };
        Rect {
            x: self.center.0 + dx - SIZE.0 / 2.0,
            y: self.center.1 + dy - SIZE.1 / 2.0,
            w: SIZE.0,
            h: SIZE.1,
        }
    }

    /// Die gezogene Richtung.
    pub fn dragged(&self, x: f32, y: f32) -> Option<Way> {
        let (dx, dy) = (x - self.press.0, y - self.press.1);
        (dx.hypot(dy) >= DRAG).then(|| match (dx.abs() > dy.abs(), dx < 0.0, dy < 0.0) {
            (true, true, _) => Way::Left,
            (true, false, _) => Way::Right,
            (false, _, true) => Way::Up,
            (false, _, false) => Way::Down,
        })
    }

    /// Der Knopf unter dem Zeiger.
    pub fn at(&self, x: f32, y: f32) -> Option<Way> {
        WAYS.into_iter().find(|&way| {
            let r = self.button(way);
            x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
        })
    }

    /// Der Zeiger hat sich bewegt. `true`: neu zeichnen.
    pub fn moved(&mut self, x: f32, y: f32) -> bool {
        let hover = if self.stays {
            self.at(x, y)
        } else {
            self.dragged(x, y)
        };
        std::mem::replace(&mut self.hover, hover) != hover
    }

    pub fn label(&self, way: Way) -> &'static str {
        match (way, self.link.is_some()) {
            (Way::Left, _) => "Zurück",
            (Way::Up, false) => "Alle Tabs",
            (Way::Right, false) => "Vor",
            (Way::Down, false) => "Suchen",
            (Way::Up, true) => "Neuer Tab",
            (Way::Right, true) => "Für später",
            (Way::Down, true) => "Link kopieren",
        }
    }

    pub fn draw(&self, canvas: &mut Canvas, fonts: &Fonts) {
        const DARK: u32 = 0x1b1745;
        const LIGHT: u32 = 0x4dffd2;
        const RIM: u32 = 0x7b5cff;
        let (cx, cy) = self.center;
        pill(canvas, square(cx, cy, 18.0), LIGHT);
        pill(canvas, square(cx, cy, 10.0), DARK);
        for way in WAYS {
            let r = self.button(way);
            let chosen = self.hover == Some(way);
            pill(canvas, r, if chosen { LIGHT } else { RIM });
            let inner = Rect {
                x: r.x + 2.0,
                y: r.y + 2.0,
                w: r.w - 4.0,
                h: r.h - 4.0,
            };
            pill(canvas, inner, if chosen { LIGHT } else { DARK });
            let text = self.label(way);
            let x = r.x + (r.w - fonts.width(text, 15.0, true)) / 2.0;
            let color = if chosen { DARK } else { 0xffffff };
            canvas.text(fonts, text, x, r.y + 28.0, 15.0, true, color);
        }
    }
}

fn square(x: f32, y: f32, side: f32) -> Rect {
    Rect {
        x: x - side / 2.0,
        y: y - side / 2.0,
        w: side,
        h: side,
    }
}

/// Eine Fläche mit ganz runden Enden.
fn pill(canvas: &mut Canvas, area: Rect, color: u32) {
    let radius = area.h / 2.0;
    for row in 0..area.h as usize {
        let off = row as f32 + 0.5 - radius;
        let inset = radius - (radius * radius - off * off).max(0.0).sqrt();
        let line = Rect {
            x: area.x + inset,
            y: area.y + row as f32,
            w: area.w - 2.0 * inset,
            h: 1.0,
        };
        canvas.fill(line, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragging_names_a_direction_and_every_button_fits() {
        let area = (0.0, 40.0, 800.0, 600.0);
        let wheel = Wheel::new((5.0, 599.0), None, area);
        assert_eq!(wheel.dragged(5.0, 580.0), None);
        assert_eq!(wheel.dragged(-60.0, 590.0), Some(Way::Left));
        assert_eq!(wheel.dragged(90.0, 610.0), Some(Way::Right));
        assert_eq!(wheel.dragged(20.0, 500.0), Some(Way::Up));
        assert_eq!(wheel.dragged(0.0, 700.0), Some(Way::Down));
        for way in WAYS {
            let r = wheel.button(way);
            assert!(r.x >= 0.0 && r.y >= 40.0 && r.x + r.w <= 800.0 && r.y + r.h <= 600.0);
            assert_eq!(wheel.at(r.x + 1.0, r.y + r.h / 2.0), Some(way));
        }
        // Ein winziges Fenster darf nichts zum Absturz bringen.
        Wheel::new((1.0, 1.0), None, (0.0, 40.0, 100.0, 60.0));
    }
}
