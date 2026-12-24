//! Zustand und Darstellung des Browsers, unabhängig vom Fenstersystem.

use crate::load::{self, Loaded};
use noryx::layout::Rect;
use noryx::{Canvas, DisplayList, Fonts, Page};
use url::Url;

/// Höhe der Adresszeile in logischen Pixeln.
pub const BAR: f32 = 40.0;

pub struct Browser {
    pub fonts: Fonts,
    pub url: Url,
    page: Page,
    list: Option<(f32, DisplayList)>,
    pub scroll: f32,
    pub history: Vec<Url>,
    /// Text der Adresszeile, solange sie bearbeitet wird.
    pub editing: Option<String>,
    pub loading: bool,
}

impl Browser {
    pub fn new() -> Browser {
        Browser {
            fonts: Fonts::new(),
            url: Url::parse("about:start").expect("feste Adresse"),
            page: Page::parse(""),
            list: None,
            scroll: 0.0,
            history: Vec::new(),
            editing: None,
            loading: false,
        }
    }

    pub fn show(&mut self, loaded: Loaded) {
        self.url = loaded.url;
        self.page = Page::parse(&loaded.source);
        self.list = None;
        self.scroll = 0.0;
        self.editing = None;
        self.loading = false;
    }

    pub fn show_error(&mut self, url: Url, message: &str) {
        self.show(Loaded {
            url,
            source: load::error_page(message),
        });
    }

    pub fn title(&self) -> String {
        match self.page.title() {
            Some(title) => format!("{title} – Soryn"),
            None => "Soryn".into(),
        }
    }

    fn layout(&mut self, width: f32) -> &DisplayList {
        if self.list.as_ref().is_none_or(|(w, _)| *w != width) {
            self.list = Some((width, self.page.layout(width, &self.fonts)));
        }
        &self.list.as_ref().expect("gerade berechnet").1
    }

    pub fn scroll_by(&mut self, delta: f32, width: f32, view_height: f32) {
        let height = self.layout(width).height;
        let max = (height - (view_height - BAR)).max(0.0);
        self.scroll = (self.scroll + delta).clamp(0.0, max);
    }

    /// Das Linkziel an einer Fensterposition.
    pub fn link_at(&mut self, x: f32, y: f32, width: f32) -> Option<Url> {
        if y < BAR {
            return None;
        }
        let page_y = y - BAR + self.scroll;
        let href = self.layout(width).link_at(x, page_y)?.to_string();
        let target = self.url.join(&href).ok()?;
        load::may_follow(&self.url, &target).then_some(target)
    }

    /// Zeichnet in logischer Größe; `canvas` ist `width` x `height` groß.
    pub fn draw(&mut self, canvas: &mut Canvas) {
        let width = canvas.width as f32;
        self.layout(width);
        let (_, list) = self.list.as_ref().expect("gerade berechnet");
        canvas.page(list, &self.fonts, self.scroll, BAR);

        let rect = |x, y, w, h| Rect { x, y, w, h };
        canvas.fill(rect(0.0, 0.0, width, BAR), 0xe6e6ea);
        canvas.fill(rect(0.0, BAR - 1.0, width, 1.0), 0xbbbbbb);
        let back = if self.history.is_empty() {
            0xaaaaaa
        } else {
            0x222222
        };
        canvas.text(&self.fonts, "←", 12.0, 26.0, 20.0, false, back);
        let field = rect(44.0, 6.0, width - 52.0, 27.0);
        canvas.fill(field, 0xffffff);
        let text = match &self.editing {
            Some(input) => format!("{input}|"),
            None if self.loading => "Lädt …".into(),
            None => self.url.to_string(),
        };
        // Beim Tippen das Ende zeigen, falls die Adresse zu lang ist.
        let mut shown = text.as_str();
        while self.fonts.width(shown, 15.0, false) > field.w - 16.0 && !shown.is_empty() {
            let mut chars = shown.chars();
            if self.editing.is_some() {
                chars.next();
            } else {
                chars.next_back();
            }
            shown = chars.as_str();
        }
        canvas.text(&self.fonts, shown, 52.0, 25.0, 15.0, false, 0x222222);
    }
}
