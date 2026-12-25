//! Tabs. Nur der sichtbare hat eine geladene Seite; alle anderen bestehen aus
//! Adressen, Titeln und Scrollpositionen und kosten deshalb fast nichts.

use crate::trail::Trail;
use url::Url;

pub struct Tabs {
    list: Vec<Trail>,
    active: usize,
}

impl Default for Tabs {
    fn default() -> Tabs {
        Tabs {
            list: vec![Trail::default()],
            active: 0,
        }
    }
}

/// Was in der Liste steht: Titel, sonst die Adresse.
pub fn label(trail: &Trail) -> &str {
    trail
        .current_title()
        .or_else(|| trail.current_url().map(address))
        .unwrap_or("Neuer Tab")
}

pub fn address(url: &Url) -> &str {
    url.as_str()
        .strip_prefix("https://")
        .unwrap_or(url.as_str())
}

impl Tabs {
    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn active(&self) -> usize {
        self.active
    }

    pub fn get(&self, index: usize) -> Option<&Trail> {
        self.list.get(index)
    }

    pub fn trail(&self) -> &Trail {
        &self.list[self.active]
    }

    pub fn trail_mut(&mut self) -> &mut Trail {
        &mut self.list[self.active]
    }

    /// Fügt neben dem aktiven Tab ein oder, im Hintergrund, am Ende an.
    pub fn add(&mut self, trail: Trail, activate: bool) {
        if activate {
            self.active += 1;
            self.list.insert(self.active, trail);
        } else {
            self.list.push(trail);
        }
    }

    pub fn switch(&mut self, index: usize) -> bool {
        let changed = index < self.list.len() && index != self.active;
        if changed {
            self.active = index;
        }
        changed
    }

    /// Schließt einen Tab; einer bleibt immer, notfalls ein leerer.
    /// `true`, wenn jetzt ein anderer Tab zu sehen ist.
    pub fn close(&mut self, index: usize) -> bool {
        if index >= self.list.len() {
            return false;
        }
        let was_active = index == self.active;
        self.list.remove(index);
        if self.list.is_empty() {
            self.list.push(Trail::default());
        }
        if index < self.active {
            self.active -= 1;
        }
        self.active = self.active.min(self.list.len() - 1);
        was_active
    }

    /// Passende Tabs: eine Zahl meint die Nummer, sonst müssen alle Wörter im
    /// Titel oder in der Adresse vorkommen.
    pub fn matches(&self, query: &str) -> Vec<usize> {
        let query = query.trim().to_lowercase();
        if let Ok(number) = query.parse::<usize>() {
            if (1..=self.list.len()).contains(&number) {
                return vec![number - 1];
            }
        }
        (0..self.list.len())
            .filter(|&i| {
                let trail = &self.list[i];
                let url = trail.current_url().map_or("", Url::as_str);
                let text = format!("{} {url}", label(trail)).to_lowercase();
                query.split_whitespace().all(|word| text.contains(word))
            })
            .collect()
    }

    /// Zum Merken über einen Neustart: erste Zeile der aktive Tab, dann je Tab
    /// Scrollposition, Adresse, Titel.
    pub fn save(&self) -> String {
        let mut out = format!("{}\n", self.active);
        for trail in &self.list {
            let url = trail.current_url().map_or("about:start", Url::as_str);
            let title = trail.current_title().unwrap_or("");
            let title = title.replace(['\t', '\n', '\r'], " ");
            out.push_str(&format!("{}\t{url}\t{title}\n", trail.scroll()));
        }
        out
    }

    pub fn restore(text: &str) -> Option<Tabs> {
        let mut lines = text.lines();
        let active: usize = lines.next()?.parse().ok()?;
        let list: Vec<Trail> = lines
            .filter_map(|line| {
                let mut parts = line.splitn(3, '\t');
                let scroll: f32 = parts.next()?.parse().ok()?;
                let url = Url::parse(parts.next()?).ok()?;
                let title = parts.next().filter(|t| !t.is_empty());
                let mut trail = Trail::default();
                trail.visit(url);
                trail.set_title(title.map(str::to_string));
                trail.set_scroll(scroll.max(0.0));
                Some(trail)
            })
            .collect();
        (!list.is_empty()).then(|| Tabs {
            active: active.min(list.len() - 1),
            list,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(path: &str, title: &str) -> Trail {
        let mut trail = Trail::default();
        trail.visit(Url::parse("https://a.test/").unwrap().join(path).unwrap());
        trail.set_title(Some(title.into()));
        trail
    }

    #[test]
    fn many_tabs_are_searched_closed_and_restored() {
        let mut tabs = Tabs::default();
        tabs.close(0);
        for i in 0..500 {
            tabs.add(tab(&format!("/{i}"), &format!("Seite {i}")), false);
        }
        assert_eq!(tabs.len(), 501);
        assert_eq!(tabs.matches("seite 499"), [500]);
        assert_eq!(tabs.matches("3"), [2]);
        assert!(tabs.switch(7));
        tabs.trail_mut().set_scroll(120.0);

        let again = Tabs::restore(&tabs.save()).unwrap();
        assert_eq!((again.len(), again.active()), (501, 7));
        assert_eq!(again.trail().scroll(), 120.0);
        assert_eq!(label(again.trail()), "Seite 6");

        assert!(!tabs.close(0) && tabs.active() == 6);
        assert!(tabs.close(6) && tabs.len() == 499);
        while tabs.len() > 1 {
            tabs.close(0);
        }
        tabs.close(0);
        assert_eq!(tabs.len(), 1);
        assert!(Tabs::restore("Unsinn").is_none());
    }
}
