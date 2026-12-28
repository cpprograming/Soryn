//! Zustand und Darstellung des Browsers, unabhängig vom Fenstersystem.

use crate::filter::Blocker;
use crate::finder::Suggestion;
use crate::help;
use crate::load::{self, Loaded, Post};
use crate::pdf::PdfView;
use crate::tabs::{self, Tabs};
use crate::trail::Step;
use crate::wheel::Wheel;
use crate::worker::Remote;
use noryx::dom::NodeId;
use noryx::forms::Control;
use noryx::js::{Effects, Request, Response};
use noryx::layout::Image;
use noryx::layout::{Item, Rect};
use noryx::{Canvas, DisplayList, Fonts, Page};
use std::sync::Arc;
use url::Url;

/// Höhe der Adresszeile in logischen Pixeln.
pub const BAR: f32 = 40.0;
/// Breite für „Tabs“ und „+“ rechts in der Adresszeile.
pub const TAB_BUTTONS: f32 = 70.0;
/// Höhe einer Zeile der Tab-Liste.
const ROW: f32 = 36.0;

/// Etwas Anklickbares auf der Seite.
pub struct Hit {
    pub node: Option<NodeId>,
    /// Fehlt bei einem reinen Knopf.
    pub url: Option<Url>,
}

/// Eine Taste in einem Eingabefeld.
pub enum Edit<'a> {
    Type(&'a str),
    Backspace,
    Enter,
    /// Zum nächsten Feld, mit `true` zum vorigen.
    Tab(bool),
    Leave,
}

/// Wohin als Nächstes, samt Formulardaten.
pub type Goto = (Url, Option<Post>);

/// Länger wird ein Feld nicht.
const MAX_FIELD: usize = 100_000;

pub struct Browser {
    /// JavaScript der offenen Seite; verschwindet mit ihr.
    script: Option<Remote>,
    /// Zählt die Seiten, damit alte Antworten keine neue erreichen.
    page_number: u64,
    /// Was die Seite nachladen möchte.
    requests: Vec<Request>,
    /// Bilder, die unterwegs sind oder nicht zu bekommen waren.
    pending_images: std::collections::HashSet<String>,
    broken_images: std::collections::HashSet<String>,
    /// Nachgeladene Bilder; nur sie dürfen wieder verworfen werden.
    fetched_images: std::collections::HashSet<String>,
    /// Seit wann die Seite da ist.
    shown: std::time::Instant,
    /// Von der Seite gewünschtes Ziel.
    navigate: Option<Goto>,
    pub fonts: Fonts,
    pub url: Url,
    page: Page,
    list: Option<(f32, DisplayList)>,
    pub scroll: f32,
    pub tabs: Tabs,
    /// Offene Tab-Liste mit der ausgewählten Zeile.
    pub picker: Option<usize>,
    /// Vorschläge unter dem Feld und der gewählte.
    pub suggestions: Vec<Suggestion>,
    pub choice: Option<usize>,
    pub help: bool,
    /// Höhe des sichtbaren Teils; ohne Fenster wie bei einem üblichen.
    view_height: f32,
    /// Das offene Rad der rechten Maustaste.
    pub wheel: Option<Wheel>,
    /// Eingabe im Feld, solange es offen ist („Eine Taste“).
    pub input: Option<String>,
    /// Frage im Feld (z. B. nach dem Master-Passwort).
    pub prompt: Option<&'static str>,
    /// Eingabe verdecken.
    pub secret: bool,
    /// Kurze Meldung, bis zur nächsten Eingabe.
    pub message: Option<String>,
    /// Eigene Übersichtsseite (Passwörter); die Adresse bleibt dahinter.
    pub internal: bool,
    pub pdf: Option<PdfView>,
    pub loading: bool,
    /// Vom Blocker nicht geladene Dateien dieser Seite.
    pub blocked: usize,
    pub blocking: bool,
}

impl Browser {
    pub fn new() -> Browser {
        Browser {
            script: None,
            navigate: None,
            pending_images: Default::default(),
            broken_images: Default::default(),
            fetched_images: Default::default(),
            page_number: 0,
            requests: Vec::new(),
            shown: std::time::Instant::now(),
            fonts: Fonts::new(),
            url: Url::parse("about:start").expect("feste Adresse"),
            page: Page::parse(""),
            list: None,
            scroll: 0.0,
            tabs: Tabs::default(),
            picker: None,
            suggestions: Vec::new(),
            choice: None,
            help: false,
            view_height: 720.0,
            wheel: None,
            input: None,
            prompt: None,
            secret: false,
            message: None,
            internal: false,
            pdf: None,
            loading: false,
            blocked: 0,
            blocking: true,
        }
    }

    pub fn show(&mut self, loaded: Loaded) {
        self.drop_scripts();
        self.shown = std::time::Instant::now();
        self.url = loaded.url;
        self.page = loaded.page;
        self.pdf = None;
        if let Some(data) = loaded.pdf {
            match PdfView::open(data) {
                Ok(view) => self.pdf = Some(view),
                Err(message) => self.page = Page::parse(&load::error_page(&message)),
            }
        }
        self.internal = false;
        self.message = None;
        self.blocked = loaded.blocked;
        self.list = None;
        self.scroll = 0.0;
        self.loading = false;
        if loaded.scripted && loaded.later.is_empty() {
            self.run_scripts(&loaded.scripts);
        }
    }

    /// Startet die Skripte der gezeigten Seite.
    pub fn run_scripts(&mut self, scripts: &[String]) {
        match Remote::new(self.url.as_str()) {
            Ok(mut script) => {
                let effects = script.run(&mut self.page, scripts);
                self.script = Some(script);
                self.apply(effects);
            }
            Err(message) => self.message = Some(message),
        }
    }

    /// Die Seite ist weg und mit ihr Skripte und offene Anfragen.
    fn drop_scripts(&mut self) {
        self.script = None;
        self.navigate = None;
        self.requests.clear();
        self.pending_images.clear();
        self.broken_images.clear();
        self.fetched_images.clear();
        self.page_number += 1;
    }

    pub fn page_number(&self) -> u64 {
        self.page_number
    }

    pub fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }

    pub fn respond(&mut self, page_number: u64, id: u32, answer: Result<Response, String>) {
        if page_number != self.page_number {
            return;
        }
        if let Some(script) = &mut self.script {
            let effects = script.respond(&mut self.page, id, answer);
            self.apply(effects);
        }
    }

    /// Welche Bilder jetzt geholt werden sollen (höchstens `most`). Was weit
    /// aus dem Blick ist, wird dabei aus dem Speicher geworfen.
    pub fn wanted_images(&mut self, width: f32, height: f32, most: usize) -> Vec<String> {
        if self.pdf.is_some() || self.internal {
            return Vec::new();
        }
        let top = self.scroll;
        self.layout(width, top + 3.0 * height);
        let (_, list) = self.list.as_ref().expect("gerade berechnet");
        // Geholt wird ab einer halben Fensterhöhe davor bis eine danach,
        // behalten etwas weiter, damit kurzes Zurückblättern nichts neu lädt.
        let near = |slot: &noryx::layout::Slot, before: f32, after: f32| {
            slot.rect.y + slot.rect.h >= top - before * height
                && slot.rect.y <= top + after * height
        };
        let keep: std::collections::HashSet<&str> = list
            .images
            .iter()
            .filter(|s| near(s, 2.0, 3.0))
            .map(|s| &*s.src)
            .collect();
        let gone: Vec<String> = self
            .fetched_images
            .iter()
            .filter(|src| !keep.contains(src.as_str()))
            .cloned()
            .collect();
        let used: usize = self
            .page
            .images
            .iter()
            .filter(|(src, _)| !gone.contains(src))
            .map(|(_, image)| image.pixels.len())
            .sum();
        let mut wanted = Vec::new();
        for slot in list.images.iter().filter(|s| near(s, 0.5, 2.0)) {
            let src = &*slot.src;
            if wanted.len() >= most || used >= load::MAX_PIXELS {
                break;
            }
            if !self.page.images.contains_key(src)
                && !self.broken_images.contains(src)
                && self.pending_images.insert(src.to_string())
            {
                wanted.push(src.to_string());
            }
        }
        if !gone.is_empty() {
            for src in &gone {
                self.page.images.remove(src);
                self.fetched_images.remove(src);
            }
            // Die Zeichenliste hält die Bilder sonst fest.
            self.list = None;
        }
        wanted
    }

    pub fn image_arrived(&mut self, page_number: u64, src: String, image: Option<Image>) {
        if page_number != self.page_number {
            return;
        }
        self.pending_images.remove(&src);
        match image {
            Some(image) => {
                let size = (image.width, image.height);
                self.page.image_sizes.insert(src.clone(), size);
                self.page.images.insert(src.clone(), Arc::new(image));
                self.fetched_images.insert(src);
                self.list = None;
            }
            None => {
                self.broken_images.insert(src);
            }
        }
    }

    /// Ohne Warten auf das Fenster: alles bis `height` unter der Lesestelle.
    pub fn load_images_now(&mut self, width: f32, height: f32, blocker: Option<&Blocker>) {
        for _ in 0..4 {
            let wanted = self.wanted_images(width, height, 64);
            if wanted.is_empty() {
                break;
            }
            for src in wanted {
                let image = load::image(&self.url, &src, blocker);
                self.image_arrived(self.page_number, src, image);
            }
        }
    }

    fn apply(&mut self, effects: Effects) {
        self.requests.extend(effects.requests);
        if effects.changed {
            self.list = None;
        }
        if let Some(alert) = effects.alert {
            self.message = Some(format!("Seite meldet: {alert}"));
        }
        if let Some(to) = effects.navigate {
            // Keine Seite darf sich in einer Schleife selbst neu laden.
            let again = |target: &Url| {
                *target == self.url && self.shown.elapsed() < std::time::Duration::from_secs(3)
            };
            self.navigate = self
                .resolve(&to)
                .filter(|target| !again(target))
                .map(|url| (url, None));
        }
        if let Some(form) = effects.submit {
            self.submit_form(form, None, false);
        }
    }

    /// Wohin die Seite selbst wechseln will.
    pub fn take_navigation(&mut self) -> Option<Goto> {
        self.navigate.take()
    }

    pub fn script_deadline(&self) -> Option<std::time::Instant> {
        self.script.as_ref()?.deadline()
    }

    /// Führt fällige Timer der Seite aus.
    pub fn tick(&mut self) {
        if let Some(script) = &mut self.script {
            let effects = script.tick(&mut self.page);
            self.apply(effects);
        }
    }

    /// Ein Klick: erst darf die Seite reagieren, dann wirkt das Element.
    pub fn activate(&mut self, hit: Hit) -> Option<Url> {
        if hit.node != self.page.dom.focused {
            self.blur();
        }
        let control = hit.node.and_then(|n| self.page.dom.control(n));
        let mut follow = true;
        if let (Some(script), Some(node)) = (&mut self.script, hit.node) {
            let (wanted, effects) = script.click(&mut self.page, node);
            follow = wanted;
            self.apply(effects);
        }
        if let (true, Some(node), Some(kind)) = (follow, hit.node, control) {
            match kind {
                Control::Text | Control::Password | Control::Area => self.focus(node),
                Control::Checkbox | Control::Radio | Control::Select => {
                    if self.page.dom.toggle(node) {
                        self.list = None;
                        self.fire(node, "input", "");
                        self.fire(node, "change", "");
                    }
                }
                Control::Submit => {
                    if let Some(form) = self.page.dom.form_of(node) {
                        self.submit_form(form, Some(node), true);
                    }
                }
                Control::Button => {}
            }
        }
        let url = hit.url.filter(|_| follow)?;
        // Ein Sprung innerhalb der Seite darf sie nicht neu laden.
        let same_page = self.script.is_some()
            && url.fragment().is_some()
            && url.as_str().split('#').next() == self.url.as_str().split('#').next();
        (!same_page).then_some(url)
    }

    /// Meldet der Seite ein Ereignis. `false`: sie will das Übliche nicht.
    fn fire(&mut self, node: NodeId, kind: &str, key: &str) -> bool {
        let Some(script) = &mut self.script else {
            return true;
        };
        let (follow, effects) = script.event(&mut self.page, node, kind, key);
        self.apply(effects);
        follow
    }

    /// Das Feld, in das gerade getippt wird.
    pub fn focused(&self) -> Option<NodeId> {
        let id = self.page.dom.focused?;
        self.page.dom.attached(id).then_some(id)
    }

    fn focus(&mut self, node: NodeId) {
        self.page.dom.focused = Some(node);
        self.list = None;
        self.message = Some("Ins Feld tippen · Enter sendet · Esc verlässt es".into());
    }

    pub fn blur(&mut self) {
        if let Some(node) = self.page.dom.focused.take() {
            self.list = None;
            self.message = None;
            self.fire(node, "change", "");
        }
    }

    pub fn edit(&mut self, edit: Edit) {
        let Some(node) = self.focused() else {
            return;
        };
        let area = self.page.dom.control(node) == Some(Control::Area);
        match edit {
            Edit::Leave => self.blur(),
            Edit::Tab(back) => {
                let fields: Vec<NodeId> = self
                    .page
                    .dom
                    .controls()
                    .into_iter()
                    .filter(|&c| self.page.dom.control(c).is_some_and(Control::typed))
                    .collect();
                let at = fields.iter().position(|&f| f == node).unwrap_or(0);
                let step = if back { fields.len() - 1 } else { 1 };
                if let Some(&next) = fields.get((at + step) % fields.len().max(1)) {
                    self.blur();
                    self.focus(next);
                }
            }
            Edit::Type(text) => {
                let text: String = text.chars().filter(|c| !c.is_control()).collect();
                if !text.is_empty() && self.fire(node, "keydown", &text) {
                    self.change_value(node, |value| {
                        if value.len() + text.len() <= MAX_FIELD {
                            value.push_str(&text);
                        }
                    });
                }
            }
            Edit::Backspace => {
                if self.fire(node, "keydown", "Backspace") {
                    self.change_value(node, |value| {
                        value.pop();
                    });
                }
            }
            Edit::Enter => {
                if !self.fire(node, "keydown", "Enter") {
                    return;
                }
                if area {
                    self.change_value(node, |value| value.push('\n'));
                    return;
                }
                self.fire(node, "change", "");
                let Some(form) = self.page.dom.form_of(node) else {
                    return;
                };
                // Wie ein Druck auf den ersten Absende-Knopf.
                let button = self
                    .page
                    .dom
                    .descendants(form)
                    .into_iter()
                    .find(|&i| self.page.dom.control(i) == Some(Control::Submit));
                self.submit_form(form, button, true);
            }
        }
    }

    fn change_value(&mut self, node: NodeId, change: impl FnOnce(&mut String)) {
        let mut value = self.page.dom.value(node);
        change(&mut value);
        self.page.dom.set_attr(node, "value", Some(&value));
        self.list = None;
        self.message = None;
        self.fire(node, "input", "");
    }

    /// Baut aus einem Formular das nächste Ziel.
    fn submit_form(&mut self, form: NodeId, button: Option<NodeId>, ask: bool) {
        if ask && !self.fire(form, "submit", "") {
            return;
        }
        let dom = &self.page.dom;
        let Some(element) = dom.get(form).and_then(|_| dom.element(form)) else {
            return;
        };
        let posts = element
            .attr("method")
            .is_some_and(|m| m.eq_ignore_ascii_case("post"));
        let action = element.attr("action").unwrap_or("");
        let target = if action.is_empty() {
            Some(self.url.clone())
        } else {
            self.resolve(action)
        };
        let Some(mut target) = target else {
            return;
        };
        let secret = dom
            .descendants(form)
            .into_iter()
            .any(|i| dom.control(i) == Some(Control::Password) && !dom.value(i).is_empty());
        if secret && !posts {
            // Sonst stünde das Passwort in Adresse, Verlauf und Tab-Liste.
            self.message = Some("Nicht gesendet: Passwort stünde in der Adresse.".into());
            return;
        }
        if self.url.scheme() == "https" && target.scheme() != "https" {
            self.message = Some("Nicht gesendet: das Ziel ist unverschlüsselt.".into());
            return;
        }
        let data = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(dom.form_data(form, button))
            .finish();
        let post = if posts {
            Some(Post {
                body: data,
                cross_site: !same_site(&target, &self.url),
            })
        } else {
            target.set_query(Some(&data));
            None
        };
        // Keine Seite darf sich in einer Schleife selbst absenden.
        let again = !ask && target == self.url && self.shown.elapsed().as_secs() < 3;
        if !again {
            self.navigate = Some((target, post));
        }
    }

    /// Zeigt eine eigene Übersicht, ohne sie in die Spur aufzunehmen.
    pub fn show_internal(&mut self, html: &str) {
        self.remember_scroll();
        // Skripte dürfen eigene Seiten nie sehen.
        self.drop_scripts();
        self.page = Page::parse(html);
        self.internal = true;
        self.pdf = None;
        self.list = None;
        self.scroll = 0.0;
        self.blocked = 0;
    }

    pub fn show_error(&mut self, url: Url, message: &str) {
        self.show(Loaded {
            url,
            page: Page::parse(&load::error_page(message)),
            pdf: None,
            blocked: 0,
            scripts: Vec::new(),
            later: Vec::new(),
            scripted: false,
        });
    }

    /// Merkt sich die Lesestelle, bevor die Seite verlassen wird.
    pub fn remember_scroll(&mut self) {
        if !self.internal && !self.loading {
            let scroll = self.scroll;
            self.tabs.trail_mut().set_scroll(scroll);
            let line = self.top_line();
            self.tabs.set_line(line);
        }
    }

    /// Die erste Textzeile unterhalb der Lesestelle.
    fn top_line(&self) -> String {
        let Some((_, list)) = &self.list else {
            return String::new();
        };
        let texts = || {
            list.items.iter().filter_map(|item| match item {
                Item::Text {
                    baseline,
                    text,
                    x,
                    size,
                    ..
                } if *baseline - *size >= self.scroll - 4.0 => Some((*baseline, *x, text)),
                _ => None,
            })
        };
        let Some(first) = texts().map(|t| t.0).reduce(f32::min) else {
            return String::new();
        };
        let mut words: Vec<_> = texts().filter(|t| (t.0 - first).abs() < 1.0).collect();
        words.sort_by(|a, b| a.1.total_cmp(&b.1));
        let line: Vec<&str> = words.iter().map(|w| w.2.trim()).collect();
        line.join(" ").chars().take(100).collect()
    }

    /// Der Text der Seite, zum späteren Wiederfinden.
    pub fn page_text(&self, max: usize) -> String {
        self.page.dom.text(max)
    }

    /// Verwirft die Seite, solange eine andere lädt.
    pub fn clear(&mut self, url: Url) {
        self.url = url;
        self.drop_scripts();
        self.page = Page::parse("");
        self.pdf = None;
        self.list = None;
        self.scroll = 0.0;
        self.internal = false;
        self.blocked = 0;
        self.message = None;
    }

    /// Die ganze Seite in der angegebenen Breite.
    pub fn layout_for(&self, width: f32) -> DisplayList {
        self.page.layout(width, &self.fonts)
    }

    /// Bildpunkte der ganzen Seite ohne Adresszeile, samt Höhe.
    pub fn full_page(&self, width: usize, max: f32) -> Result<(Vec<u32>, usize), String> {
        if self.pdf.is_some() {
            return Err("Bei PDF-Dateien geht nur „foto“.".into());
        }
        let list = self.layout_for(width as f32);
        let height = list.height.min(max).max(1.0) as usize;
        let mut pixels = vec![0; width * height];
        let mut canvas = Canvas {
            pixels: &mut pixels,
            width,
            height,
        };
        canvas.page(&list, &self.fonts, 0.0, 0.0);
        Ok((pixels, height))
    }

    pub fn page_title(&self) -> Option<String> {
        if self.pdf.is_some() {
            let name = self.url.path_segments()?.next_back()?;
            return Some(name.to_string());
        }
        self.page.title()
    }

    pub fn title(&self) -> String {
        match self.page_title() {
            Some(title) => format!("{title} – Soryn"),
            None => "Soryn".into(),
        }
    }

    /// Berechnet sofort die ganze Seite (für faire Vergleichsmessungen).
    pub fn layout_all(&mut self, width: f32) {
        if self.pdf.is_none() {
            self.fit_window();
            self.list = Some((width, self.page.layout(width, &self.fonts)));
        }
    }

    /// Vergrößert oder verkleinert ein PDF.
    pub fn zoom(&mut self, factor: f32) {
        if let Some(pdf) = &mut self.pdf {
            let zoom = (pdf.zoom * factor).clamp(0.4, 3.0);
            self.scroll *= zoom / pdf.zoom;
            pdf.zoom = zoom;
            self.list = None;
        }
    }

    /// Die Seite rechnet `vh` mit der Höhe, die gerade zu sehen ist.
    fn fit_window(&mut self) {
        if self.page.view_height != self.view_height {
            self.page.view_height = self.view_height;
            self.list = None;
        }
    }

    /// Stellt sicher, dass die Seite mindestens bis `bottom` berechnet ist.
    fn layout(&mut self, width: f32, bottom: f32) -> &DisplayList {
        if let Some(pdf) = &mut self.pdf {
            // Nur die Seiten am Bildschirm berechnen.
            let list = pdf.layout(width, self.scroll, bottom);
            self.list = Some((width, list));
        } else {
            self.fit_window();
        }
        let enough = self
            .list
            .as_ref()
            .is_some_and(|(w, l)| *w == width && (l.complete || l.height >= bottom));
        if !enough {
            // Auf Vorrat rechnen, damit nicht jeder Scrollschritt neu rechnet.
            let limit = (bottom * 2.0).max(2000.0);
            self.list = None;
            self.list = Some((width, self.page.layout_until(width, limit, &self.fonts)));
        }
        &self.list.as_ref().expect("gerade berechnet").1
    }

    pub fn scroll_by(&mut self, delta: f32, width: f32, view_height: f32) {
        let view = view_height - BAR;
        let target = (self.scroll + delta).max(0.0);
        let height = self.layout(width, target + view).height;
        self.scroll = target.min((height - view).max(0.0));
    }

    /// Was an einer Fensterposition anklickbar ist.
    pub fn link_at(&mut self, x: f32, y: f32, width: f32) -> Option<Hit> {
        if y < BAR {
            return None;
        }
        let page_y = y - BAR + self.scroll;
        let list = self.layout(width, page_y);
        // Der spätere liegt obenauf.
        let link = list.links.iter().rfind(|l| {
            let r = &l.rect;
            x >= r.x && x < r.x + r.w && page_y >= r.y && page_y < r.y + r.h
        })?;
        let (href, node) = (link.href.clone(), link.node);
        self.hit(&href, node)
    }

    fn hit(&self, href: &str, node: NodeId) -> Option<Hit> {
        let url = if href.is_empty() {
            None
        } else {
            self.resolve(href)
        };
        let wanted = self.script.is_some() || self.page.dom.control(node).is_some();
        (url.is_some() || wanted).then(|| Hit {
            node: wanted.then_some(node),
            url,
        })
    }

    fn resolve(&self, href: &str) -> Option<Url> {
        let target = self.url.join(href).ok()?;
        load::may_follow(&self.url, &target).then_some(target)
    }

    /// Die sichtbaren Links in Lesereihenfolge; Platz 0 hat die Nummer 1.
    fn hints(&mut self, width: f32, height: f32) -> Vec<(Rect, Hit)> {
        let (top, bottom) = (self.scroll, self.scroll + height - BAR);
        self.layout(width, bottom);
        let (_, list) = self.list.as_ref().expect("gerade berechnet");
        let mut found = Vec::new();
        let mut previous = None;
        for link in &list.links {
            if link.rect.y + link.rect.h <= top || link.rect.y >= bottom {
                continue;
            }
            // Ein umgebrochener Link bekommt nur eine Nummer.
            let this = Some((link.node, link.href.clone()));
            if this == previous {
                continue;
            }
            previous = this;
            found.push((link.rect, link.href.clone(), link.node));
        }
        found
            .into_iter()
            .filter_map(|(rect, href, node)| Some((rect, self.hit(&href, node)?)))
            .collect()
    }

    /// Schließt das Feld und sagt, wohin die Eingabe führt.
    pub fn submit(&mut self, width: f32, height: f32) -> Option<Result<Hit, String>> {
        let input = self.input.take()?;
        let input = input.trim();
        if input.is_empty() {
            return None;
        }
        // In einem PDF springt eine Zahl zur Seite.
        if let (Ok(number), Some(pdf)) = (input.parse::<usize>(), &self.pdf) {
            self.scroll = pdf.scroll_to(number, width);
            return None;
        }
        if let Ok(number) = input.parse::<usize>() {
            let mut hints = self.hints(width, height);
            if (1..=hints.len()).contains(&number) {
                return Some(Ok(hints.swap_remove(number - 1).1));
            }
        }
        Some(load::parse_input(input).map(|url| Hit {
            node: None,
            url: Some(url),
        }))
    }

    /// Zeichnet in logischer Größe; `canvas` ist `width` x `height` groß.
    pub fn draw(&mut self, canvas: &mut Canvas) {
        let width = canvas.width as f32;
        let height = canvas.height as f32;
        self.view_height = (height - BAR).max(1.0);
        self.layout(width, self.scroll + height);
        let (_, list) = self.list.as_ref().expect("gerade berechnet");
        canvas.page(list, &self.fonts, self.scroll, BAR);

        let rect = |x, y, w, h| Rect { x, y, w, h };
        canvas.fill(rect(0.0, 0.0, width, BAR), 0xe6e6ea);
        canvas.fill(rect(0.0, BAR - 1.0, width, 1.0), 0xbbbbbb);
        let back = if !self.tabs.trail().can(Step::Back) {
            0xaaaaaa
        } else {
            0x222222
        };
        canvas.text(&self.fonts, "←", 12.0, 26.0, 20.0, false, back);
        let note = match (self.blocking, self.blocked) {
            _ if self.pdf.is_some() => self
                .pdf
                .as_ref()
                .map_or_else(String::new, |p| p.position(width, self.scroll)),
            (false, _) => "Blocker aus".to_string(),
            (true, 0) => String::new(),
            (true, n) => format!("{n} blockiert"),
        };
        let note_width = if note.is_empty() {
            0.0
        } else {
            self.fonts.width(&note, 13.0, false) + 10.0
        };
        let x = width - note_width - TAB_BUTTONS;
        canvas.text(&self.fonts, &note, x, 25.0, 13.0, false, 0x555555);
        let count = self.tabs.len().to_string();
        let left = width - TAB_BUTTONS;
        canvas.fill(rect(left + 2.0, 9.0, 36.0, 22.0), 0x555555);
        canvas.fill(rect(left + 4.0, 11.0, 32.0, 18.0), 0xffffff);
        let middle = left + 20.0 - self.fonts.width(&count, 13.0, true) / 2.0;
        canvas.text(&self.fonts, &count, middle, 25.0, 13.0, true, 0x222222);
        canvas.text(&self.fonts, "+", left + 49.0, 27.0, 22.0, false, 0x222222);
        let field = rect(44.0, 6.0, width - 52.0 - note_width - TAB_BUTTONS, 27.0);
        canvas.fill(field, 0xffffff);
        let text = match &self.input {
            Some(input) if input.is_empty() && self.prompt.is_some() => {
                format!("| {}", self.prompt.unwrap_or(""))
            }
            Some(input) if self.secret => "•".repeat(input.chars().count()) + "|",
            Some(input) => format!("{input}|"),
            None if self.message.is_some() => self.message.clone().unwrap_or_default(),
            None if self.loading => "Lädt …".into(),
            None if self.internal => self.page.title().unwrap_or_default(),
            None => self.url.to_string(),
        };
        // Beim Tippen das Ende zeigen, falls die Adresse zu lang ist.
        let mut shown = text.as_str();
        while self.fonts.width(shown, 15.0, false) > field.w - 16.0 && !shown.is_empty() {
            let mut chars = shown.chars();
            if self.input.is_some() {
                chars.next();
            } else {
                chars.next_back();
            }
            shown = chars.as_str();
        }
        canvas.text(&self.fonts, shown, 52.0, 25.0, 15.0, false, 0x222222);
        if self.help {
            self.draw_help(canvas);
        } else if self.picker.is_some() {
            self.draw_picker(canvas);
        } else if self.input.is_some() && !self.suggestions.is_empty() {
            self.draw_suggestions(canvas);
        } else if self.input.is_some() && !self.secret {
            self.draw_overlay(canvas);
        }
        if let Some(wheel) = &self.wheel {
            wheel.draw(canvas, &self.fonts);
        }
    }

    fn draw_help(&self, canvas: &mut Canvas) {
        let (width, height) = (canvas.width as f32, canvas.height as f32);
        let area = Rect {
            x: 0.0,
            y: BAR,
            w: width,
            h: height - BAR,
        };
        canvas.fill(area, 0x26262c);
        for (row, (key, what)) in help::LINES.iter().enumerate() {
            let y = BAR + 34.0 + row as f32 * 28.0;
            canvas.text(&self.fonts, key, 40.0, y, 15.0, true, 0xffe14d);
            canvas.text(&self.fonts, what, 210.0, y, 15.0, false, 0xffffff);
        }
    }

    fn draw_suggestions(&self, canvas: &mut Canvas) {
        let width = canvas.width as f32;
        let rect = |x, y, w, h| Rect { x, y, w, h };
        for (row, suggestion) in self.suggestions.iter().enumerate() {
            let y = BAR + row as f32 * ROW;
            let color = if self.choice == Some(row) {
                0x4b4b8f
            } else {
                0x26262c
            };
            canvas.fill(rect(0.0, y, width, ROW), color);
            let kind = suggestion.kind;
            canvas.text(&self.fonts, kind, 14.0, y + 23.0, 12.0, true, 0xffe14d);
            let title = &suggestion.title;
            canvas.text(&self.fonts, title, 110.0, y + 17.0, 14.0, false, 0xffffff);
            let detail = &suggestion.detail;
            canvas.text(&self.fonts, detail, 110.0, y + 31.0, 11.0, false, 0xa0a0b0);
        }
    }

    /// Welcher Vorschlag an dieser Stelle steht.
    pub fn suggestion_at(&self, y: f32) -> Option<usize> {
        if self.input.is_none() || y < BAR {
            return None;
        }
        let row = ((y - BAR) / ROW) as usize;
        (row < self.suggestions.len()).then_some(row)
    }

    /// Die Zeilen der Tab-Liste: erste sichtbare und alle Treffer.
    fn picker_rows(&self, height: f32) -> (usize, Vec<usize>) {
        let found = self.tabs.matches(self.input.as_deref().unwrap_or(""));
        let fits = (((height - BAR) / ROW) as usize).max(1);
        let selected = self.picker.unwrap_or(0);
        let first = selected
            .saturating_sub(fits / 2)
            .min(found.len().saturating_sub(fits));
        (first, found)
    }

    /// Der ausgewählte Tab der offenen Liste.
    pub fn picked(&self) -> Option<usize> {
        let found = self.tabs.matches(self.input.as_deref().unwrap_or(""));
        let selected = self.picker?.min(found.len().checked_sub(1)?);
        Some(found[selected])
    }

    /// Klick in die Tab-Liste: welcher Tab, und ob auf sein ×.
    pub fn picker_hit(&self, x: f32, y: f32, width: f32, height: f32) -> Option<(usize, bool)> {
        let (first, found) = self.picker_rows(height);
        if y < BAR {
            return None;
        }
        let tab = *found.get(first + ((y - BAR) / ROW) as usize)?;
        Some((tab, x > width - 44.0))
    }

    fn draw_picker(&mut self, canvas: &mut Canvas) {
        let (width, height) = (canvas.width as f32, canvas.height as f32);
        let rect = |x, y, w, h| Rect { x, y, w, h };
        canvas.fill(rect(0.0, BAR, width, height - BAR), 0x26262c);
        let (first, found) = self.picker_rows(height);
        let selected = self.picked();
        for (row, &tab) in found.iter().skip(first).enumerate() {
            let y = BAR + row as f32 * ROW;
            if y >= height {
                break;
            }
            let Some(info) = self.tabs.get(tab) else {
                continue;
            };
            let trail = &info.trail;
            if selected == Some(tab) {
                canvas.fill(rect(0.0, y, width, ROW), 0x4b4b8f);
            }
            if tab == self.tabs.active() {
                canvas.fill(rect(0.0, y, 5.0, ROW), 0xffe14d);
            }
            // Gruppen: farbiger Strich, alle nach dem ersten eingerückt.
            let mut left = 64.0;
            if info.group != 0 {
                const COLORS: [u32; 5] = [0x4db6ff, 0x6fd97a, 0xff8f6b, 0xd68cff, 0xffd24d];
                let color = COLORS[info.group as usize % COLORS.len()];
                canvas.fill(rect(52.0, y, 4.0, ROW), color);
                let previous = tab.checked_sub(1).and_then(|i| self.tabs.get(i));
                if previous.is_some_and(|p| p.group == info.group) {
                    left += 22.0;
                }
            }
            let number = (tab + 1).to_string();
            canvas.text(&self.fonts, &number, 14.0, y + 24.0, 14.0, true, 0xffe14d);
            let title = tabs::label(trail);
            canvas.text(&self.fonts, title, left, y + 17.0, 14.0, false, 0xffffff);
            let address = trail.current_url().map_or("", tabs::address);
            let below = if info.line.is_empty() {
                address.to_string()
            } else {
                let short: String = address.chars().take(40).collect();
                format!("{short}  ·  „{}“", info.line)
            };
            canvas.text(&self.fonts, &below, left, y + 31.0, 11.0, false, 0xa0a0b0);
            // Langes abschneiden, damit das × frei bleibt.
            canvas.fill(rect(width - 44.0, y, 44.0, ROW), 0x33333c);
            canvas.text(
                &self.fonts,
                "×",
                width - 28.0,
                y + 25.0,
                20.0,
                false,
                0xffffff,
            );
        }
    }

    /// Nummern an den Links und rechts die Spur.
    fn draw_overlay(&mut self, canvas: &mut Canvas) {
        let (width, height) = (canvas.width as f32, canvas.height as f32);
        let typed = self.input.as_deref().unwrap_or("").to_string();
        for (i, (link, _)) in self.hints(width, height).iter().enumerate() {
            let label = (i + 1).to_string();
            let y = (BAR + link.y - self.scroll).max(BAR);
            let w = self.fonts.width(&label, 12.0, true) + 6.0;
            let color = if label == typed { 0xff8c00 } else { 0xffe14d };
            // Ohne Platz links kommt die Nummer hinter den Link.
            let x = if link.x >= w {
                link.x - w
            } else {
                link.x + link.w + 2.0
            };
            canvas.fill(Rect { x, y, w, h: 15.0 }, color);
            let x = x + 3.0;
            canvas.text(&self.fonts, &label, x, y + 12.0, 12.0, true, 0x000000);
        }

        let lines = self.tabs.trail().lines();
        if lines.len() < 2 {
            return;
        }
        let panel = (width * 0.35).min(360.0);
        let left = width - panel;
        canvas.fill(
            Rect {
                x: left,
                y: BAR,
                w: panel,
                h: height - BAR,
            },
            0x26262c,
        );
        // Die aktuelle Station soll immer sichtbar sein.
        let fits = (((height - BAR) / 24.0) as usize).max(1);
        let current = lines.iter().position(|l| l.current).unwrap_or(0);
        let first = current
            .saturating_sub(fits / 2)
            .min(lines.len().saturating_sub(fits));
        for (row, line) in lines.iter().skip(first).take(fits).enumerate() {
            let y = BAR + row as f32 * 24.0;
            if line.current {
                canvas.fill(
                    Rect {
                        x: left,
                        y,
                        w: panel,
                        h: 24.0,
                    },
                    0x4b4b8f,
                );
            }
            let x = left + 10.0 + (line.depth.min(8) as f32) * 14.0;
            let address = line.url.as_str();
            let text = line
                .title
                .unwrap_or_else(|| address.strip_prefix("https://").unwrap_or(address));
            canvas.text(&self.fonts, text, x, y + 17.0, 13.0, false, 0xf0f0f0);
        }
    }
}

/// Gehören zwei Adressen zusammen? Absichtlich streng: ohne die Liste aller
/// öffentlichen Endungen zählt nur derselbe Name oder eine Unterdomain davon.
fn same_site(a: &Url, b: &Url) -> bool {
    let name = |u: &Url| {
        let host = u.host_str().unwrap_or("");
        host.strip_prefix("www.").unwrap_or(host).to_string()
    };
    let (a, b) = (name(a), name(b));
    let under = |child: &str, parent: &str| {
        child
            .strip_suffix(parent)
            .is_some_and(|rest| rest.ends_with('.'))
    };
    a == b || under(&a, &b) || under(&b, &a)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(html: &str, script: &str) -> Browser {
        let mut page = Page::parse(html);
        page.dom.scripting = true;
        let mut browser = Browser::new();
        browser.show(Loaded {
            url: Url::parse("https://a.test/seite").unwrap(),
            page,
            pdf: None,
            blocked: 0,
            scripts: vec![script.to_string()],
            later: Vec::new(),
            scripted: true,
        });
        browser
    }

    #[test]
    fn only_images_in_view_are_kept() {
        let html: String = (0..40)
            .map(|i| format!("<div><img src={i}.png width=100 height=300></div>"))
            .collect();
        let mut browser = open(&html, "");
        let first = browser.wanted_images(800.0, 600.0, 100);
        assert_eq!(first[0], "0.png");
        assert!(first.len() < 8, "{first:?}");
        assert!(
            browser.wanted_images(800.0, 600.0, 100).is_empty(),
            "unterwegs"
        );
        let picture = || Image {
            width: 100,
            height: 300,
            pixels: vec![0; 30_000],
        };
        for src in first {
            browser.image_arrived(browser.page_number(), src, Some(picture()));
        }
        browser.scroll_by(9000.0, 800.0, 600.0);
        let later = browser.wanted_images(800.0, 600.0, 100);
        assert!(browser.page.images.is_empty(), "weit weg: verworfen");
        assert!(later.iter().any(|s| s == "31.png"), "{later:?}");
    }

    #[test]
    fn a_page_cannot_reload_itself_in_a_loop() {
        let mut browser = open("<p>x</p>", "location.reload();");
        assert!(browser.take_navigation().is_none());
    }

    #[test]
    fn buttons_work_by_number_and_scripts_end_with_the_page() {
        let mut browser = open(
            "<button id=k>Los</button> <a href='#oben'>oben</a> <a href='/weiter'>weiter</a>",
            "document.getElementById('k').onclick = () => alert('gedrückt');
             setTimeout(() => { location.href = '/von-selbst'; }, 0);",
        );
        assert_eq!(
            browser.take_navigation().unwrap().0.as_str(),
            "https://a.test/von-selbst"
        );
        let mut number = |n: &str| {
            browser.input = Some(n.to_string());
            let hit = browser.submit(800.0, 600.0).unwrap().unwrap();
            let url = browser.activate(hit);
            (url.map(|u| u.path().to_string()), browser.message.take())
        };
        assert_eq!(number("1"), (None, Some("Seite meldet: gedrückt".into())));
        assert_eq!(number("2").0, None, "Sprung in der Seite lädt nicht neu");
        assert_eq!(number("3").0.as_deref(), Some("/weiter"));
        browser.show_internal("<p>Passwörter</p>");
        assert!(browser.script.is_none() && browser.script_deadline().is_none());
    }

    fn form(html: &str, script: &str) -> Browser {
        let mut browser = open(html, script);
        let first = browser.page.dom.controls()[0];
        browser.activate(Hit {
            node: Some(first),
            url: None,
        });
        browser
    }

    #[test]
    fn only_related_hosts_get_cookies() {
        let same = |a: &str, b: &str| same_site(&Url::parse(a).unwrap(), &Url::parse(b).unwrap());
        assert!(same("https://www.a.test/", "https://login.a.test/"));
        assert!(!same("https://boese.github.io/", "https://bank.github.io/"));
        assert!(!same("https://boese.co.uk/", "https://bank.co.uk/"));
        assert!(!same("https://xa.test/", "https://a.test/"));
    }

    #[test]
    fn typing_and_sending_forms() {
        let mut browser = form(
            "<form action=/suche><input name=q><input type=hidden name=s value=1></form>",
            "",
        );
        browser.edit(Edit::Type("äpfel & birnenx"));
        browser.edit(Edit::Backspace);
        browser.edit(Edit::Enter);
        let (url, post) = browser.take_navigation().unwrap();
        assert_eq!(
            url.as_str(),
            "https://a.test/suche?q=%C3%A4pfel+%26+birnen&s=1"
        );
        assert!(post.is_none());

        let login = "<form method=post><input name=u><input type=password name=p></form>";
        let mut browser = form(login, "");
        browser.edit(Edit::Type("du"));
        browser.edit(Edit::Tab(false));
        browser.edit(Edit::Type("geheim"));
        browser.edit(Edit::Enter);
        let (url, post) = browser.take_navigation().unwrap();
        assert_eq!(url.as_str(), "https://a.test/seite");
        let post = post.unwrap();
        assert_eq!(
            (post.body.as_str(), post.cross_site),
            ("u=du&p=geheim", false)
        );

        for (html, why) in [
            (
                "<form><input type=password name=p></form>",
                "in der Adresse",
            ),
            (
                "<form method=post action=http://a.test/><input type=password name=p></form>",
                "unverschlüsselt",
            ),
        ] {
            let mut browser = form(html, "");
            browser.edit(Edit::Type("x"));
            browser.edit(Edit::Enter);
            assert!(browser.take_navigation().is_none());
            assert!(browser.message.as_deref().unwrap().contains(why));
        }
        let mut browser = form(
            "<form method=post action=https://fremd.test/><input name=a></form>",
            "",
        );
        browser.edit(Edit::Enter);
        assert!(browser.take_navigation().unwrap().1.unwrap().cross_site);
    }

    #[test]
    fn scripts_see_typing_and_may_stop_the_sending() {
        let mut browser = form(
            "<form id=f><input id=i name=q></form><p id=o></p>",
            "const i = document.getElementById('i');
             i.addEventListener('input', () => document.getElementById('o').textContent = 'du tippst ' + i.value);
             document.getElementById('f').addEventListener('submit', (e) => { e.preventDefault(); alert(i.value); });",
        );
        browser.edit(Edit::Type("hallo"));
        assert!(browser.page_text(100).contains("du tippst hallo"));
        browser.edit(Edit::Enter);
        assert!(browser.take_navigation().is_none());
        assert_eq!(browser.message.as_deref(), Some("Seite meldet: hallo"));
    }
}
