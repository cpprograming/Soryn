//! Die Spur: ersetzt Tabs und Verlauf. Jede besuchte Seite ist eine Station in
//! einem Baum; gespeichert wird nur die Adresse.

use url::Url;

struct Station {
    url: Url,
    title: Option<String>,
    /// Wo zuletzt gelesen wurde.
    scroll: f32,
    parent: Option<usize>,
    children: Vec<usize>,
    /// Zuletzt benutzter Abzweig, für „vorwärts“.
    last: Option<usize>,
}

#[derive(Default)]
pub struct Trail {
    stations: Vec<Station>,
    current: usize,
}

pub struct Line<'a> {
    pub id: usize,
    pub parent: Option<usize>,
    pub url: &'a Url,
    pub title: Option<&'a str>,
    pub depth: usize,
    pub current: bool,
}

#[derive(Clone, Copy)]
pub enum Step {
    Back,
    Forward,
    PreviousBranch,
    NextBranch,
}

impl Trail {
    /// Eine neue Seite wurde von der aktuellen Station aus geöffnet.
    pub fn visit(&mut self, url: Url) {
        if self.stations.is_empty() {
            self.stations.push(Station {
                url,
                title: None,
                scroll: 0.0,
                parent: None,
                children: Vec::new(),
                last: None,
            });
            return;
        }
        let here = &self.stations[self.current];
        if here.url == url {
            return;
        }
        let known = here
            .children
            .iter()
            .copied()
            .find(|&c| self.stations[c].url == url);
        let next = known.unwrap_or_else(|| {
            let id = self.stations.len();
            self.stations.push(Station {
                url,
                title: None,
                scroll: 0.0,
                parent: Some(self.current),
                children: Vec::new(),
                last: None,
            });
            self.stations[self.current].children.push(id);
            id
        });
        self.stations[self.current].last = Some(next);
        self.current = next;
    }

    /// Merkt sich den Titel der geladenen Seite.
    pub fn set_title(&mut self, title: Option<String>) {
        if let Some(station) = self.stations.get_mut(self.current) {
            station.title = title;
        }
    }

    pub fn current_url(&self) -> Option<&Url> {
        self.stations.get(self.current).map(|s| &s.url)
    }

    pub fn scroll(&self) -> f32 {
        self.stations.get(self.current).map_or(0.0, |s| s.scroll)
    }

    pub fn set_scroll(&mut self, scroll: f32) {
        if let Some(station) = self.stations.get_mut(self.current) {
            station.scroll = scroll;
        }
    }

    pub fn current_title(&self) -> Option<&str> {
        self.stations.get(self.current)?.title.as_deref()
    }

    fn target(&self, step: Step) -> Option<usize> {
        let here = self.stations.get(self.current)?;
        match step {
            Step::Back => here.parent,
            Step::Forward => here.last,
            Step::PreviousBranch | Step::NextBranch => {
                let siblings = &self.stations[here.parent?].children;
                let i = siblings.iter().position(|&s| s == self.current)?;
                let j = match step {
                    Step::PreviousBranch => i.checked_sub(1)?,
                    _ => i + 1,
                };
                siblings.get(j).copied()
            }
        }
    }

    pub fn can(&self, step: Step) -> bool {
        self.target(step).is_some()
    }

    /// Geht einen Schritt und liefert die Adresse der neuen Station.
    pub fn step(&mut self, step: Step) -> Option<Url> {
        self.current = self.target(step)?;
        if let Some(parent) = self.stations[self.current].parent {
            self.stations[parent].last = Some(self.current);
        }
        Some(self.stations[self.current].url.clone())
    }

    /// Der Baum als Zeilen. Eingerückt wird nur bei Abzweigungen.
    pub fn lines(&self) -> Vec<Line<'_>> {
        let mut lines = Vec::with_capacity(self.stations.len());
        let mut todo = if self.stations.is_empty() {
            Vec::new()
        } else {
            vec![(0, 0)]
        };
        while let Some((id, depth)) = todo.pop() {
            let station = &self.stations[id];
            lines.push(Line {
                id,
                parent: station.parent,
                url: &station.url,
                title: station.title.as_deref(),
                depth,
                current: id == self.current,
            });
            let indent = usize::from(station.children.len() > 1);
            todo.extend(station.children.iter().rev().map(|&c| (c, depth + indent)));
        }
        lines
    }

    pub fn jump(&mut self, id: usize) -> bool {
        if id >= self.stations.len() || id == self.current {
            return false;
        }
        self.current = id;
        if let Some(parent) = self.stations[id].parent {
            self.stations[parent].last = Some(id);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(path: &str) -> Url {
        Url::parse("https://a.test/").unwrap().join(path).unwrap()
    }

    #[test]
    fn branches_are_kept_and_reachable() {
        let mut trail = Trail::default();
        trail.visit(url("/"));
        trail.visit(url("/eins"));
        assert_eq!(trail.step(Step::Back), Some(url("/")));
        trail.visit(url("/zwei"));
        assert_eq!(trail.step(Step::PreviousBranch), Some(url("/eins")));
        assert_eq!(trail.step(Step::NextBranch), Some(url("/zwei")));
        trail.step(Step::Back);
        assert_eq!(trail.step(Step::Forward), Some(url("/zwei")));
        assert_eq!(trail.lines().len(), 3);
    }
}
