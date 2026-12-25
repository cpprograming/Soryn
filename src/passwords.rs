//! Bedienung des Tresors über das eine Feld. Unabhängig vom Fenster.
//!
//! Befehle kommen nur aus dem Feld, nie aus einer Webseite oder Adresse.

use crate::csv;
use crate::files::{self, escape};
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
        then: String,
    },
    CreateAgain {
        first: Zeroizing<String>,
        key_file: bool,
        then: String,
    },
    /// Nach dem Entsperren wird der Befehl ausgeführt.
    Unlock {
        then: String,
    },
    ConfirmExport {
        target: PathBuf,
    },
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
    /// Kurze Meldung im Feld.
    pub message: Option<String>,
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
            Ask::Unlock { .. } => "Master-Passwort",
            Ask::ConfirmExport { .. } => {
                "Datei wird UNVERSCHLÜSSELT. Zum Bestätigen: Master-Passwort"
            }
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
            Ask::Create { key_file, then } => {
                if input.chars().count() < 10 {
                    self.ask = Ask::Create { key_file, then };
                    return Err("Das Passwort ist zu kurz.".into());
                }
                let first = Zeroizing::new(input.to_string());
                self.ask = Ask::CreateAgain {
                    first,
                    key_file,
                    then,
                };
                Ok(Outcome::default())
            }
            Ask::CreateAgain {
                first,
                key_file,
                then,
            } => {
                if *first != input {
                    return Err("Die Passwörter sind verschieden. Nochmal: pw".into());
                }
                let key = key_file
                    .then(|| vault::key_file(&self.key_path, true))
                    .transpose()?;
                let key = key.as_deref().map(Vec::as_slice);
                self.vault = Some(Vault::create(&self.path, input, key, self.cost)?);
                self.command(&then)
            }
            Ask::Unlock { then } => {
                self.vault = Some(self.open_with(input)?);
                self.command(&then)
            }
            Ask::ConfirmExport { target } => {
                // Wer am entsperrten Rechner sitzt, soll nicht alles mitnehmen.
                self.open_with(input)?;
                let vault = self.vault.as_ref().ok_or("Der Tresor ist gesperrt.")?;
                files::write_new(&target, csv::write(&vault.entries).as_bytes())?;
                let mut outcome = self.overview(None);
                outcome.message = Some("Gespeichert, unverschlüsselt. Danach löschen!".into());
                Ok(outcome)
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

    fn open_with(&self, password: &str) -> Result<Vault, String> {
        let key = Vault::needs_key_file(&self.path)
            .then(|| vault::key_file(&self.key_path, false))
            .transpose()?;
        Vault::open(&self.path, password, key.as_deref().map(Vec::as_slice))
    }

    /// Übernimmt die Einträge einer CSV-Datei, ohne Doppelte.
    fn import(&mut self, source: &Path) -> Result<Outcome, String> {
        let text = Zeroizing::new(files::read_text(source)?);
        let found = csv::parse(&text)?;
        let vault = self.vault.as_mut().ok_or("Der Tresor ist gesperrt.")?;
        let before = vault.entries.len();
        let mut known = 0;
        for entry in found {
            let same = vault.entries.iter().any(|e| {
                e.site == entry.site && e.user == entry.user && e.password == entry.password
            });
            if same {
                known += 1;
            } else {
                vault.entries.push(entry);
            }
        }
        let new = vault.entries.len() - before;
        if let Err(e) = vault.save() {
            vault.entries.truncate(before);
            return Err(e);
        }
        let mut outcome = self.overview(None);
        outcome.message = Some(format!(
            "{new} übernommen, {known} schon da. Jetzt die CSV-Datei löschen!"
        ));
        Ok(outcome)
    }

    fn command(&mut self, input: &str) -> Result<Outcome, String> {
        let whole = input.trim().to_string();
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
                Ask::Unlock { then: whole }
            } else {
                Ask::Create {
                    key_file: verb == "mit-schlüsseldatei",
                    then: whole,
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
            "import" if !rest.is_empty() => self.import(&files::user_path(rest)),
            "export" if !rest.is_empty() => {
                let target = files::user_path(rest);
                if target.exists() {
                    return Err("Dort liegt schon eine Datei.".into());
                }
                self.ask = Ask::ConfirmExport { target };
                Ok(Outcome::default())
            }
            "" | "mit-schlüsseldatei" => Ok(self.overview(None)),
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
                vault.export(&files::user_path(rest))?;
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
             <li><code>pw speichern /pfad/kopie.vault</code> (verschlüsselt)</li>\
             <li><code>pw import /pfad/passwörter.csv</code> (aus Chrome, Brave, Edge, Firefox)</li>\
             <li><code>pw export /pfad/passwörter.csv</code> (UNVERSCHLÜSSELT)</li>\
             <li><code>pw sperren</code> (sonst nach 5 Minuten)</li></ul>",
        );
        Outcome {
            page: Some(html),
            ..Outcome::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_command_runs_after_creating_the_vault() {
        let dir = std::env::temp_dir().join(format!("soryn-neu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("a.csv");
        std::fs::write(&source, "url,username,password\nhttps://x.test/,du,abc\n").unwrap();
        let mut pw = Passwords::new(&dir.join("tresor"), vault::TEST_COST);
        pw.submit(&format!("pw import {}", source.display()))
            .unwrap();
        pw.submit("ein langes passwort").unwrap();
        let outcome = pw.submit("ein langes passwort").unwrap();
        assert!(outcome.page.unwrap().contains("x.test"));
        std::fs::remove_dir_all(dir).unwrap();
    }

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
        assert!(page.contains("&lt;b&gt;.de") && !page.contains("sehr geheim"));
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

        // Import und unverschlüsselter Export.
        let source = dir.join("chrome.csv");
        std::fs::write(
            &source,
            "name,url,username,password\nx,https://x.test/,du,abc\n",
        )
        .unwrap();
        let import = format!("pw import {}", source.display());
        let message = pw.submit(&import).unwrap().message.unwrap();
        assert!(message.starts_with("1 übernommen, 0"), "{message}");
        let message = pw.submit(&import).unwrap().message.unwrap();
        assert!(message.starts_with("0 übernommen, 1"), "{message}");
        let target = dir.join("raus.csv");
        let export = format!("pw export {}", target.display());
        pw.submit(&export).unwrap();
        assert!(pw.secret());
        assert!(pw.submit("falsch").is_err());
        assert!(!target.exists());
        pw.submit(&export).unwrap();
        pw.submit("ein langes passwort").unwrap();
        assert!(std::fs::read_to_string(&target)
            .unwrap()
            .contains("\"abc\""));

        pw.submit("pw sperren").unwrap();
        pw.submit("pw").unwrap();
        assert!(pw.submit("falsch").is_err());
        assert!(!pw.secret());
        pw.submit("pw").unwrap();
        assert!(pw.submit("ein langes passwort").unwrap().page.is_some());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
