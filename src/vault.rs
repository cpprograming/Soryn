//! Der verschlüsselte Passwort-Tresor.
//!
//! Dateiformat: Kennung, Art, Argon2id-Werte, Salz, Nonce, dann die mit
//! XChaCha20-Poly1305 verschlüsselten Einträge. Alles vor den Einträgen ist
//! mit beglaubigt, Änderungen daran fallen beim Öffnen auf. Es wird nur das
//! Passwort (und wahlweise eine Schlüsseldatei) gebraucht, kein Geheimnis im
//! Programm.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use std::io::Write;
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

const MAGIC: &[u8; 8] = b"SORYNPW1";
/// Kennung, Art, drei Zahlen, Salz, Nonce.
const HEADER: usize = 8 + 1 + 12 + 16 + 24;

/// Aufwand für Argon2id: Speicher in KiB, Durchläufe, Spuren.
#[derive(Clone, Copy)]
pub struct Cost {
    pub memory: u32,
    pub passes: u32,
    pub lanes: u32,
}

impl Default for Cost {
    fn default() -> Self {
        // 64 MiB machen massenhaftes Raten teuer.
        Cost {
            memory: 64 * 1024,
            passes: 3,
            lanes: 1,
        }
    }
}

pub struct Entry {
    pub site: String,
    pub user: String,
    pub password: Zeroizing<String>,
}

/// Ein geöffneter Tresor. Das Master-Passwort wird nicht aufbewahrt, nur der
/// daraus abgeleitete Schlüssel.
pub struct Vault {
    path: PathBuf,
    key: Zeroizing<[u8; 32]>,
    salt: [u8; 16],
    cost: Cost,
    with_key_file: bool,
    pub entries: Vec<Entry>,
}

fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|e| format!("kein Zufall verfügbar: {e}"))?;
    Ok(bytes)
}

fn derive(
    password: &str,
    key_file: Option<&[u8]>,
    salt: &[u8],
    cost: Cost,
) -> Result<Zeroizing<[u8; 32]>, String> {
    let params =
        Params::new(cost.memory, cost.passes, cost.lanes, Some(32)).map_err(|e| e.to_string())?;
    let argon = match key_file {
        Some(secret) => {
            Argon2::new_with_secret(secret, Algorithm::Argon2id, Version::V0x13, params)
                .map_err(|e| e.to_string())?
        }
        None => Argon2::new(Algorithm::Argon2id, Version::V0x13, params),
    };
    let mut key = Zeroizing::new([0; 32]);
    argon
        .hash_password_into(password.as_bytes(), salt, key.as_mut())
        .map_err(|e| e.to_string())?;
    Ok(key)
}

/// Ein zufälliges Passwort ohne leicht verwechselbare Zeichen.
pub fn generate() -> Result<Zeroizing<String>, String> {
    const CHARS: &[u8] = b"abcdefghijkmnopqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789!#$%+-=?@_";
    // Werte oberhalb der Grenze verwerfen, damit jedes Zeichen gleich oft kommt.
    let limit = 256 - 256 % CHARS.len();
    let mut out = Zeroizing::new(String::new());
    while out.len() < 20 {
        for byte in random::<32>()? {
            if out.len() < 20 && usize::from(byte) < limit {
                out.push(char::from(CHARS[usize::from(byte) % CHARS.len()]));
            }
        }
    }
    Ok(out)
}

/// Liest die Schlüsseldatei oder legt eine neue an.
pub fn key_file(path: &Path, create: bool) -> Result<Zeroizing<Vec<u8>>, String> {
    if create && !path.exists() {
        write_private(path, &random::<32>()?)?;
    }
    let bytes =
        std::fs::read(path).map_err(|e| format!("Schlüsseldatei {} fehlt: {e}", path.display()))?;
    Ok(Zeroizing::new(bytes))
}

/// Schreibt zuerst daneben und benennt dann um, damit nie eine halbe Datei
/// entsteht. Unter Unix darf nur der Benutzer selbst lesen.
pub fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(fail)?;
    }
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".neu");
    let temporary = PathBuf::from(temporary);
    let _ = std::fs::remove_file(&temporary);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&temporary).map_err(fail)?;
    file.write_all(bytes).map_err(fail)?;
    file.sync_all().map_err(fail)?;
    drop(file);
    std::fs::rename(&temporary, path).map_err(fail)
}

impl Vault {
    pub fn create(
        path: &Path,
        password: &str,
        key_file: Option<&[u8]>,
        cost: Cost,
    ) -> Result<Vault, String> {
        if path.exists() {
            return Err("Es gibt schon einen Tresor.".into());
        }
        let salt = random()?;
        let vault = Vault {
            path: path.to_path_buf(),
            key: derive(password, key_file, &salt, cost)?,
            salt,
            cost,
            with_key_file: key_file.is_some(),
            entries: Vec::new(),
        };
        vault.save()?;
        Ok(vault)
    }

    /// Braucht diese Datei eine Schlüsseldatei?
    pub fn needs_key_file(path: &Path) -> bool {
        std::fs::read(path).is_ok_and(|d| d.len() > HEADER && d[8] == 1)
    }

    pub fn open(path: &Path, password: &str, key_file: Option<&[u8]>) -> Result<Vault, String> {
        let data = std::fs::read(path).map_err(|e| format!("Tresor nicht lesbar: {e}"))?;
        if data.len() < HEADER || &data[..8] != MAGIC || data[8] > 1 {
            return Err("Das ist keine Soryn-Passwortdatei.".into());
        }
        let number =
            |at: usize| u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]);
        let cost = Cost {
            memory: number(9),
            passes: number(13),
            lanes: number(17),
        };
        // Eine manipulierte Datei darf den Rechner nicht lahmlegen.
        if cost.memory > 1024 * 1024 || cost.passes > 20 || cost.lanes > 16 {
            return Err("Die Datei verlangt unsinnig viel Rechenaufwand.".into());
        }
        let salt: [u8; 16] = data[21..37].try_into().map_err(|_| "Datei beschädigt")?;
        let with_key_file = data[8] == 1;
        if with_key_file && key_file.is_none() {
            return Err("Für diesen Tresor fehlt die Schlüsseldatei.".into());
        }
        let key_file = key_file.filter(|_| with_key_file);
        let key = derive(password, key_file, &salt, cost)?;
        let plain = XChaCha20Poly1305::new(key.as_ref().into())
            .decrypt(
                XNonce::from_slice(&data[37..HEADER]),
                Payload {
                    msg: &data[HEADER..],
                    aad: &data[..HEADER],
                },
            )
            .map(Zeroizing::new)
            .map_err(|_| "Falsches Passwort oder beschädigte Datei.")?;
        Ok(Vault {
            path: path.to_path_buf(),
            key,
            salt,
            cost,
            with_key_file,
            entries: decode(&plain).ok_or("Die Einträge sind beschädigt.")?,
        })
    }

    /// Verschlüsselt alle Einträge neu, jedes Mal mit frischer Nonce.
    fn seal(&self) -> Result<Vec<u8>, String> {
        let nonce = random::<24>()?;
        let mut data = Vec::with_capacity(HEADER);
        data.extend_from_slice(MAGIC);
        data.push(u8::from(self.with_key_file));
        for n in [self.cost.memory, self.cost.passes, self.cost.lanes] {
            data.extend_from_slice(&n.to_le_bytes());
        }
        data.extend_from_slice(&self.salt);
        data.extend_from_slice(&nonce);
        let plain = encode(&self.entries);
        let sealed = XChaCha20Poly1305::new(self.key.as_ref().into())
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: &plain,
                    aad: &data,
                },
            )
            .map_err(|_| "Verschlüsseln fehlgeschlagen")?;
        data.extend_from_slice(&sealed);
        Ok(data)
    }

    pub fn save(&self) -> Result<(), String> {
        write_private(&self.path, &self.seal()?)
    }

    /// Eine verschlüsselte Kopie an einen selbst gewählten Ort.
    pub fn export(&self, target: &Path) -> Result<(), String> {
        if target.exists() {
            return Err("Dort liegt schon eine Datei.".into());
        }
        write_private(target, &self.seal()?)
    }

    pub fn change_password(&mut self, new: &str, key_file: Option<&[u8]>) -> Result<(), String> {
        let salt = random()?;
        let key_file = key_file.filter(|_| self.with_key_file);
        if self.with_key_file && key_file.is_none() {
            return Err("Für diesen Tresor fehlt die Schlüsseldatei.".into());
        }
        let key = derive(new, key_file, &salt, self.cost)?;
        let old = (std::mem::replace(&mut self.key, key), self.salt);
        self.salt = salt;
        // Schlägt das Speichern fehl, gilt weiter das alte Passwort.
        self.save().inspect_err(|_| {
            (self.key, self.salt) = old;
        })
    }
}

fn encode(entries: &[Entry]) -> Zeroizing<Vec<u8>> {
    let size = entries
        .iter()
        .map(|e| 12 + e.site.len() + e.user.len() + e.password.len())
        .sum();
    // Gleich in voller Größe, damit keine Kopien im Speicher liegen bleiben.
    let mut out = Zeroizing::new(Vec::with_capacity(size));
    for entry in entries {
        for field in [&entry.site, &entry.user, &*entry.password] {
            out.extend_from_slice(&(field.len() as u32).to_le_bytes());
            out.extend_from_slice(field.as_bytes());
        }
    }
    out
}

fn decode(mut data: &[u8]) -> Option<Vec<Entry>> {
    let field = |data: &mut &[u8]| -> Option<String> {
        let length = u32::from_le_bytes(data.get(..4)?.try_into().ok()?) as usize;
        let bytes = data.get(4..4usize.checked_add(length)?)?;
        *data = &data[4 + length..];
        String::from_utf8(bytes.to_vec()).ok()
    };
    let mut entries = Vec::new();
    while !data.is_empty() {
        entries.push(Entry {
            site: field(&mut data)?,
            user: field(&mut data)?,
            password: Zeroizing::new(field(&mut data)?),
        });
    }
    Some(entries)
}

#[cfg(test)]
pub const TEST_COST: Cost = Cost {
    memory: 64,
    passes: 1,
    lanes: 1,
};

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("soryn-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn entry() -> Entry {
        Entry {
            site: "beispiel.de".into(),
            user: "änne".into(),
            password: Zeroizing::new("streng-geheim-123".into()),
        }
    }

    #[test]
    fn save_open_change_export() {
        let dir = folder("tresor");
        let path = dir.join("p.vault");
        let mut vault = Vault::create(&path, "eins", None, TEST_COST).unwrap();
        vault.entries.push(entry());
        vault.save().unwrap();

        let data = std::fs::read(&path).unwrap();
        for secret in ["beispiel.de", "änne", "streng-geheim", "eins"] {
            assert!(!data.windows(secret.len()).any(|w| w == secret.as_bytes()));
        }
        assert!(Vault::open(&path, "falsch", None).is_err());
        let mut vault = Vault::open(&path, "eins", None).unwrap();
        assert_eq!(&*vault.entries[0].password, "streng-geheim-123");

        vault.change_password("zwei", None).unwrap();
        assert!(Vault::open(&path, "eins", None).is_err());
        let copy = dir.join("kopie.vault");
        vault.export(&copy).unwrap();
        assert!(vault.export(&copy).is_err());
        assert_eq!(Vault::open(&copy, "zwei", None).unwrap().entries.len(), 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn tampering_and_missing_key_file_are_detected() {
        let dir = folder("schluessel");
        let path = dir.join("p.vault");
        let key = key_file(&dir.join("s.key"), true).unwrap();
        Vault::create(&path, "pw", Some(&key), TEST_COST).unwrap();
        assert!(Vault::needs_key_file(&path));
        assert!(Vault::open(&path, "pw", Some(&key)).is_ok());
        assert!(Vault::open(&path, "pw", None).is_err());
        assert!(Vault::open(&path, "pw", Some(&[0; 32])).is_err());

        let good = std::fs::read(&path).unwrap();
        // Jedes Byte zählt: Kopf wie Inhalt.
        for at in [8, 13, 21, 40, good.len() - 1] {
            let mut bad = good.clone();
            bad[at] ^= 1;
            std::fs::write(&path, bad).unwrap();
            assert!(Vault::open(&path, "pw", Some(&key)).is_err(), "Byte {at}");
        }
        std::fs::write(&path, &good[..20]).unwrap();
        assert!(Vault::open(&path, "pw", Some(&key)).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn generated_passwords_differ() {
        let (a, b) = (generate().unwrap(), generate().unwrap());
        assert_eq!(a.len(), 20);
        assert_ne!(*a, *b);
    }
}
