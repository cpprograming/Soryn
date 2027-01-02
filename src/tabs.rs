//! Tabs. Nur der sichtbare hat eine geladene Seite; alle anderen bestehen aus
//! Adressen, Titeln und Scrollpositionen und kosten deshalb fast nichts.

use crate::trail::Trail;
use std::collections::BTreeMap;
use url::Url;

pub struct Tab {
    pub trail: Trail,
    /// Wann zuletzt angesehen (Sekunden seit 1970).
    pub seen: u64,
    /// Zusammengehörige Tabs haben dieselbe Zahl, `0` heißt allein.
    pub group: u32,
    /// Die Zeile, die zuletzt oben stand.
    pub line: String,
}

impl Tab {
    fn new(trail: Trail) -> Tab {
        Tab {
            trail,
            seen: now(),
            group: 0,
            line: String::new(),
        }
    }
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub struct Tabs {
    list: Vec<Tab>,
    active: usize,
    closed: Vec<(usize, Tab, bool)>,
    group_names: BTreeMap<u32, String>,
}

impl Default for Tabs {
    fn default() -> Tabs {
        Tabs {
            list: vec![Tab::new(Trail::default())],
            active: 0,
            closed: Vec::new(),
            group_names: BTreeMap::new(),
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

    pub fn get(&self, index: usize) -> Option<&Tab> {
        self.list.get(index)
    }

    pub fn trail(&self) -> &Trail {
        &self.list[self.active].trail
    }

    pub fn trail_mut(&mut self) -> &mut Trail {
        &mut self.list[self.active].trail
    }

    pub fn set_line(&mut self, line: String) {
        self.list[self.active].line = line;
    }

    /// Hinter dem letzten Tab der Gruppe des aktiven.
    fn group_end(&self) -> usize {
        let group = self.list[self.active].group;
        let same = |t: &Tab| group != 0 && t.group == group;
        let after = self.list[self.active + 1..].iter();
        self.active + 1 + after.take_while(|t| same(t)).count()
    }

    pub fn add(&mut self, trail: Trail) {
        let at = self.group_end();
        self.list.insert(at, Tab::new(trail));
        self.active = at;
    }

    /// Im Hintergrund, in derselben Gruppe wie die Seite, von der er stammt.
    pub fn add_behind(&mut self, trail: Trail) {
        if self.list[self.active].group == 0 {
            self.list[self.active].group = self.next_group();
        }
        let at = self.group_end();
        let mut tab = Tab::new(trail);
        tab.group = self.list[self.active].group;
        self.list.insert(at, tab);
    }

    fn next_group(&self) -> u32 {
        (1..=u32::MAX)
            .find(|group| {
                !self.group_names.contains_key(group)
                    && !self.list.iter().any(|tab| tab.group == *group)
                    && !self.closed.iter().any(|(_, tab, _)| tab.group == *group)
            })
            .expect("available tab group")
    }

    pub fn rename_active_group(&mut self, name: String) {
        if self.list[self.active].group == 0 {
            self.list[self.active].group = self.next_group();
        }
        self.group_names.insert(self.list[self.active].group, name);
    }

    pub fn group_names(&self) -> &BTreeMap<u32, String> {
        &self.group_names
    }

    pub fn switch(&mut self, index: usize) -> bool {
        let changed = index < self.list.len() && index != self.active;
        if changed {
            self.list[self.active].seen = now();
            self.active = index;
            self.list[index].seen = now();
        }
        changed
    }

    /// Entfernt, was länger als `age` Sekunden nicht angesehen wurde, und
    /// liefert Adresse und Titel zum Aufbewahren.
    pub fn tidy(&mut self, age: u64) -> Vec<(String, String)> {
        let limit = now().saturating_sub(age);
        let mut removed = Vec::new();
        for i in (0..self.list.len()).rev() {
            if i == self.active || self.list[i].seen >= limit {
                continue;
            }
            let tab = self.list.remove(i);
            if i < self.active {
                self.active -= 1;
            }
            if let Some(url) = tab.trail.current_url() {
                if url.scheme() != "about" {
                    let title = tab.trail.current_title().unwrap_or("");
                    removed.push((url.to_string(), title.to_string()));
                }
            }
        }
        removed.reverse();
        removed
    }

    /// Schließt einen Tab; einer bleibt immer, notfalls ein leerer.
    /// `true`, wenn jetzt ein anderer Tab zu sehen ist.
    pub fn close(&mut self, index: usize) -> bool {
        if index >= self.list.len() {
            return false;
        }
        let was_active = index == self.active;
        let last = self.list.len() == 1;
        let tab = self.list.remove(index);
        if self.closed.len() == 20 {
            self.closed.remove(0);
        }
        self.closed.push((index, tab, last));
        if self.list.is_empty() {
            self.list.push(Tab::new(Trail::default()));
        }
        if index < self.active {
            self.active -= 1;
        }
        self.active = self.active.min(self.list.len() - 1);
        was_active
    }

    pub fn can_reopen(&self) -> bool {
        !self.closed.is_empty()
    }

    pub fn reopen(&mut self) -> bool {
        let Some((index, tab, last)) = self.closed.pop() else {
            return false;
        };
        if last && self.list.len() == 1 && self.list[0].trail.current_url().is_none() {
            self.list.clear();
        }
        let index = index.min(self.list.len());
        self.list.insert(index, tab);
        self.active = index;
        true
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
                let trail = &self.list[i].trail;
                let url = trail.current_url().map_or("", Url::as_str);
                let text = format!("{} {url}", label(trail)).to_lowercase();
                query.split_whitespace().all(|word| text.contains(word))
            })
            .collect()
    }

    /// Zum Merken über einen Neustart: erste Zeile der aktive Tab, dann je Tab
    /// Scrollposition, Adresse, Titel, zuletzt gesehen, Gruppe, Lesezeile.
    pub fn save(&self) -> String {
        let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
        let mut out = format!("{}\n", self.active);
        for tab in &self.list {
            let url = tab.trail.current_url().map_or("about:start", Url::as_str);
            let title = clean(tab.trail.current_title().unwrap_or(""));
            out.push_str(&format!(
                "{}\t{url}\t{title}\t{}\t{}\t{}\n",
                tab.trail.scroll(),
                tab.seen,
                tab.group,
                clean(&tab.line)
            ));
        }
        for (group, name) in &self.group_names {
            if self.list.iter().any(|tab| tab.group == *group) {
                out.push_str(&format!("group\t{group}\t{}\n", clean(name)));
            }
        }
        out
    }

    pub fn restore(text: &str) -> Option<Tabs> {
        let mut lines = text.lines();
        let active: usize = lines.next()?.parse().ok()?;
        let group_names = lines
            .clone()
            .filter_map(|line| {
                let (id, name) = line.strip_prefix("group\t")?.split_once('\t')?;
                let id = id.parse::<u32>().ok()?;
                (id != 0 && !name.is_empty()).then(|| (id, name.to_owned()))
            })
            .collect();
        let list: Vec<Tab> = lines
            .filter_map(|line| {
                let mut parts = line.split('\t');
                let scroll: f32 = parts.next()?.parse().ok()?;
                let url = Url::parse(parts.next()?).ok()?;
                let title = parts.next().filter(|t| !t.is_empty());
                let mut trail = Trail::default();
                trail.visit(url);
                trail.set_title(title.map(str::to_string));
                trail.set_scroll(scroll.max(0.0));
                let mut tab = Tab::new(trail);
                // Ältere Dateien haben diese Angaben noch nicht.
                if let Some(seen) = parts.next().and_then(|p| p.parse().ok()) {
                    tab.seen = seen;
                }
                tab.group = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
                tab.line = parts.next().unwrap_or("").to_string();
                Some(tab)
            })
            .collect();
        (!list.is_empty()).then(|| Tabs {
            active: active.min(list.len() - 1),
            list,
            closed: Vec::new(),
            group_names,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_group_name_survives_session_restore() {
        let mut tabs = Tabs::default();
        tabs.rename_active_group("Recherche".into());
        tabs.add_behind(tab("/quelle", "Quelle"));
        let group = tabs.get(0).unwrap().group;
        let restored = Tabs::restore(&tabs.save()).unwrap();
        assert_eq!(restored.get(1).unwrap().group, group);
        assert_eq!(restored.group_names().get(&group).unwrap(), "Recherche");
    }

    fn tab(path: &str, title: &str) -> Trail {
        let mut trail = Trail::default();
        trail.visit(Url::parse("https://a.test/").unwrap().join(path).unwrap());
        trail.set_title(Some(title.into()));
        trail
    }

    #[test]
    fn many_tabs_are_searched_closed_and_restored() {
        let mut tabs = Tabs::default();
        for i in 0..500 {
            tabs.add(tab(&format!("/{i}"), &format!("Seite {i}")));
        }
        tabs.close(0);
        tabs.add(tab("/500", "Seite 500"));
        assert_eq!(tabs.len(), 501);
        tabs.switch(0);
        assert_eq!(tabs.matches("seite 499"), [499]);
        assert_eq!(tabs.matches("3"), [2]);
        assert!(tabs.switch(7));
        tabs.trail_mut().set_scroll(120.0);

        let again = Tabs::restore(&tabs.save()).unwrap();
        assert_eq!((again.len(), again.active()), (501, 7));
        assert_eq!(again.trail().scroll(), 120.0);
        assert_eq!(label(again.trail()), "Seite 7");

        assert!(!tabs.close(0) && tabs.active() == 6);
        assert!(tabs.close(6) && tabs.len() == 499);
        while tabs.len() > 1 {
            tabs.close(0);
        }
        tabs.close(0);
        assert_eq!(tabs.len(), 1);
        assert!(Tabs::restore("Unsinn").is_none());
    }

    #[test]
    fn links_form_a_group_and_old_tabs_are_put_away() {
        let mut tabs = Tabs::default();
        tabs.trail_mut()
            .visit(Url::parse("https://suche.test/").unwrap());
        tabs.add(tab("/anderes", "Anderes"));
        tabs.switch(0);
        tabs.add_behind(tab("/1", "Eins"));
        tabs.add_behind(tab("/2", "Zwei"));
        let titles: Vec<_> = (0..4).map(|i| label(&tabs.get(i).unwrap().trail)).collect();
        assert_eq!(titles[1..], ["Eins", "Zwei", "Anderes"]);
        assert!((0..3).all(|i| tabs.get(i).unwrap().group == 1));
        assert_eq!(tabs.get(3).unwrap().group, 0);

        assert!(tabs.tidy(60).is_empty());
        tabs.list[1].seen = 0;
        tabs.list[3].seen = 0;
        let removed = tabs.tidy(60);
        assert_eq!(removed.len(), 2);
        assert_eq!(removed[0].1, "Eins");
        assert_eq!((tabs.len(), tabs.active()), (2, 0));
    }
}
