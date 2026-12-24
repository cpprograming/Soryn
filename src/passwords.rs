//! Bedienung des Tresors über das eine Feld. Unabhängig vom Fenster.
//!
//! Befehle kommen nur aus dem Feld, nie aus einer Webseite oder Adresse.

use crate::vault::{self, Cost, Entry, Vault};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// Nach so langer Untätigkeit sperrt sich der Tresor.
const LOCK_AFTER: Duration = Duration::from_secs(5 * 60);

/// Worauf das Feld gerade wartet.
enum Ask {
    Command,
    Create {
        key_file: bool,
    },
    CreateAgain {
        first: Zeroizing<String>,
        key_file: bool,
    },
    Unlock,
    EntryPassword {
        site: String,
        user: String,
    },
    Change,
    ChangeAgain {
        first: Zeroizing<String>,
    },
}

/// Was der Browser nach einer Eingabe tun soll.
#[derive(Default)]
pub struct Outcome {
    /// Diese Übersicht anzeigen.
    pub page: Option<String>,
    /// Das in die Zwischenablage legen.
    pub copy: Option<Zeroizing<String>>,
    /// Die angezeigte Übersicht schließen.
    pub close: bool,
}

pub struct Passwords {
    path: PathBuf,
    key_path: PathBuf,
    cost: Cost,
    vault: Option<Vault>,
    ask: Ask,
    used: Instant,
}

impl Passwords {
    pub fn new(folder: &Path, cost: Cost) -> Passwords {
        Passwords {
            path: folder.join("passwoerter.vault"),
            key_path: folder.join("schluessel.key"),
            cost,
            vault: None,
            ask: Ask::Command,
            used: Instant::now(),
        }
    }

    /// Frage, die im leeren Feld steht.
    pub fn prompt(&self) -> Option<&'static str> {
        Some(match self.ask {
            Ask::Command => return None,
            Ask::Create { .. } => "Neues Master-Passwort (mindestens 10 Zeichen)",
            Ask::CreateAgain { .. } | Ask::ChangeAgain { .. } => "Passwort wiederholen",
            Ask::Unlock => "Master-Passwort",
            Ask::EntryPassword { .. } => "Passwort für den Eintrag (leer = erzeugen)",
            Ask::Change => "Neues Master-Passwort",
        })
    }

    /// Soll die Eingabe verdeckt werden?
    pub fn secret(&self) -> bool {
        !matches!(self.ask, Ask::Command)
    }

    pub fn cancel(&mut self) {
        self.ask = Ask::Command;
    }

    pub fn lock(&mut self) {
        self.vault = None;
        self.ask = Ask::Command;
    }

    /// Wann sich der Tresor von selbst sperrt.
    pub fn deadline(&self) -> Option<Instant> {
        self.vault.as_ref().map(|_| self.used + LOCK_AFTER)
    }

    /// Ist `input` ein Befehl für den Passwort-Manager?
    pub fn wants(&self, input: &str) -> bool {
        self.secret() || input.split_whitespace().next() == Some("pw")
    }

    pub fn submit(&mut self, input: &str) -> Result<Outcome, String> {
        self.used = Instant::now();
        match std::mem::replace(&mut self.ask, Ask::Command) {
            Ask::Command => self.command(input),
            Ask::Create { key_file } => {
                if input.chars().count() < 10 {
                    self.ask = Ask::Create { key_file };
                    return Err("Das Passwort ist zu kurz.".into());
                }
                let first = Zeroizing::new(input.to_string());
                self.ask = Ask::CreateAgain { first, key_file };
                Ok(Outcome::default())
            }
            Ask::CreateAgain { first, key_file } => {
                if *first != input {
                    return Err("Die Passwörter sind verschieden. Nochmal: pw".into());
                }
                let key = key_file
                    .then(|| vault::key_file(&self.key_path, true))
                    .transpose()?;
                let key = key.as_deref().map(Vec::as_slice);
                self.vault = Some(Vault::create(&self.path, input, key, self.cost)?);
                Ok(self.overview(None))
            }
            Ask::Unlock => {
                let key = Vault::needs_key_file(&self.path)
                    .then(|| vault::key_file(&self.key_path, false))
                    .transpose()?;
                let key = key.as_deref().map(Vec::as_slice);
                self.vault = Some(Vault::open(&self.path, input, key)?);
                Ok(self.overview(None))
            }
            Ask::EntryPassword { site, user } => {
                let password = if input.is_empty() {
                    vault::generate()?
                } else {
                    Zeroizing::new(input.to_string())
                };
                let vault = self.vault.as_mut().ok_or("Der Tresor ist gesperrt.")?;
                vault.entries.push(Entry {
                    site,
                    user,
                    password,
                });
                if let Err(e) = vault.save() {
                    vault.entries.pop();
                    return Err(e);
                }
                Ok(self.overview(None))
            }
            Ask::Change => {
                if input.chars().count() < 10 {
                    self.ask = Ask::Change;
                    return Err("Das Passwort ist zu kurz.".into());
                }
                let first = Zeroizing::new(input.to_string());
                self.ask = Ask::ChangeAgain { first };
                Ok(Outcome::default())
            }
            Ask::ChangeAgain { first } => {
                if *first != input {
                    return Err("Die Passwörter sind verschieden, nichts geändert.".into());
                }
                let vault = self.vault.as_mut().ok_or("Der Tresor ist gesperrt.")?;
                let key = Vault::needs_key_file(&self.path)
                    .then(|| vault::key_file(&self.key_path, false))
                    .transpose()?;
                vault.change_password(input, key.as_deref().map(Vec::as_slice))?;
                Ok(self.overview(None))
            }
        }
    }

    fn command(&mut self, input: &str) -> Result<Outcome, String> {
        let input = input.trim().strip_prefix("pw").unwrap_or("").trim();
        let (verb, rest) = input.split_once(' ').unwrap_or((input, ""));
        let rest = rest.trim();
        if verb == "sperren" {
            self.lock();
            return Ok(Outcome {
                close: true,
                ..Outcome::default()
            });
        }
        if self.vault.is_none() {
            self.ask = if self.path.exists() {
                Ask::Unlock
            } else {
                Ask::Create {
                    key_file: verb == "mit-schlüsseldatei",
                }
            };
            return Ok(Outcome::default());
        }
        let vault = self.vault.as_mut().ok_or("Der Tresor ist gesperrt.")?;
        let index = || {
            rest.parse::<usize>()
                .ok()
                .and_then(|n| n.checked_sub(1))
                .filter(|&i| i < vault.entries.len())
                .ok_or("Diese Nummer gibt es nicht.")
        };
        match verb {
            "" => Ok(self.overview(None)),
            "neu" => {
                let (site, user) = rest.split_once(' ').ok_or("So: pw neu seite benutzer")?;
                self.ask = Ask::EntryPassword {
                    site: site.to_string(),
                    user: user.trim().to_string(),
                };
                Ok(Outcome::default())
            }
            "kopieren" => {
                let i = index()?;
                Ok(Outcome {
                    copy: Some(vault.entries[i].password.clone()),
                    ..Outcome::default()
                })
            }
            "zeigen" => {
                let i = index()?;
                Ok(self.overview(Some(i)))
            }
            "löschen" => {
                let i = index()?;
                let entry = vault.entries.remove(i);
                if let Err(e) = vault.save() {
                    vault.entries.insert(i, entry);
                    return Err(e);
                }
                Ok(self.overview(None))
            }
            "ändern" => {
                self.ask = Ask::Change;
                Ok(Outcome::default())
            }
            "speichern" if !rest.is_empty() => {
                vault.export(Path::new(rest))?;
                Ok(self.overview(None))
            }
            _ => Err("Unbekannter Befehl.".into()),
        }
    }

    /// Die Übersicht als Seite. `shown` zeigt ein Passwort im Klartext.
    fn overview(&self, shown: Option<usize>) -> Outcome {
        let mut html = String::from(
            "<title>Passwörter</title><style>body{max-width:760px;margin:24px auto}\
             td,th{padding:4px 14px 4px 0;text-align:left}code{color:#555}</style>\
             <h1>Passwörter</h1><table><tr><th>Nr.</th><th>Seite</th><th>Benutzer</th>\
             <th>Passwort</th></tr>",
        );
        let entries = self.vault.as_ref().map_or(&[][..], |v| &v.entries);
        for (i, entry) in entries.iter().enumerate() {
            let password = if shown == Some(i) {
                escape(&entry.password)
            } else {
                "••••••••".to_string()
            };
            html.push_str(&format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{password}</td></tr>",
                i + 1,
                escape(&entry.site),
                escape(&entry.user),
            ));
        }
        html.push_str(
            "</table><p>Leertaste, dann:</p><ul>\
             <li><code>pw neu seite benutzer</code></li>\
             <li><code>pw kopieren 1</code> (Zwischenablage, nach 30 s geleert)</li>\
             <li><code>pw zeigen 1</code> · <code>pw löschen 1</code></li>\
             <li><code>pw ändern</code> (Master-Passwort)</li>\
             <li><code>pw speichern /pfad/kopie.vault</code></li>\
             <li><code>pw sperren</code> (sonst nach 5 Minuten)</li></ul>",
        );
        Outcome {
            page: Some(html),
            ..Outcome::default()
        }
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_flow_through_the_field() {
        let dir = std::env::temp_dir().join(format!("soryn-feld-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut pw = Passwords::new(&dir, vault::TEST_COST);
        assert!(pw.wants("pw") && !pw.wants("pwgen online"));

        pw.submit("pw").unwrap();
        assert!(pw.secret());
        assert!(pw.submit("kurz").is_err());
        pw.submit("ein langes passwort").unwrap();
        assert!(pw.submit("ein langes passwort").unwrap().page.is_some());

        pw.submit("pw neu <b>.de ich").unwrap();
        let page = pw.submit("sehr geheim").unwrap().page.unwrap();
        assert!(page.contains("&lt;b>.de") && !page.contains("sehr geheim"));
        assert!(pw
            .submit("pw zeigen 1")
            .unwrap()
            .page
            .unwrap()
            .contains("sehr geheim"));
        assert_eq!(
            &*pw.submit("pw kopieren 1").unwrap().copy.unwrap(),
            "sehr geheim"
        );
        assert!(pw.submit("pw kopieren 2").is_err());

        pw.submit("pw sperren").unwrap();
        pw.submit("pw").unwrap();
        assert!(pw.submit("falsch").is_err());
        assert!(!pw.secret());
        pw.submit("pw").unwrap();
        assert!(pw.submit("ein langes passwort").unwrap().page.is_some());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
