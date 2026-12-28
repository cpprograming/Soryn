//! Skripte laufen in einem eigenen Prozess. Er bekommt eine Kopie des
//! Dokumentbaums, führt aus und schickt die Änderungen zurück. Er hat weder
//! den Passwort-Tresor noch Cookies im Speicher, und unter Linux auch keinen
//! Zugriff auf Dateien oder Netz. Weil er fremden Code ausführt, traut der
//! Browser seinen Antworten nicht.

use noryx::dom::{Dom, NodeId};
use noryx::js::{Effects, Request, Response, Script};
use noryx::wire::{Reader, Writer};
use noryx::Page;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::{Read, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Größer wird keine Nachricht.
const MAX_FRAME: usize = 128 * 1024 * 1024;
/// So lange darf der Skript-Prozess für eine Antwort brauchen.
const PATIENCE: Duration = Duration::from_secs(20);
/// Mehr Anfragen nimmt der Browser auf einmal nicht an.
const MAX_REQUESTS: usize = 300;

const RUN: u8 = 1;
const CLICK: u8 = 2;
const EVENT: u8 = 3;
const ANSWER: u8 = 4;
const TICK: u8 = 5;

fn send(out: &mut impl Write, frame: &[u8]) -> std::io::Result<()> {
    out.write_all(&(frame.len() as u32).to_le_bytes())?;
    out.write_all(frame)?;
    out.flush()
}

fn receive(input: &mut impl Read) -> Option<Vec<u8>> {
    let mut length = [0; 4];
    input.read_exact(&mut length).ok()?;
    let length = u32::from_le_bytes(length) as usize;
    if length > MAX_FRAME {
        return None;
    }
    let mut frame = Vec::new();
    input.take(length as u64).read_to_end(&mut frame).ok()?;
    (frame.len() == length).then_some(frame)
}

fn hash(data: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    data.hash(&mut hasher);
    hasher.finish()
}

fn pairs(out: &mut Writer, list: &[(String, String)]) {
    out.number(list.len() as u32);
    for (name, value) in list {
        out.text(name);
        out.text(value);
    }
}

fn read_pairs(read: &mut Reader) -> Option<Vec<(String, String)>> {
    (0..read.count()?)
        .map(|_| Some((read.text()?.to_string(), read.text()?.to_string())))
        .collect()
}

fn optional(out: &mut Writer, value: Option<&str>) {
    out.byte(u8::from(value.is_some()));
    out.text(value.unwrap_or(""));
}

fn read_optional(read: &mut Reader) -> Option<Option<String>> {
    let present = read.byte()? != 0;
    let value = read.text()?;
    Some(present.then(|| value.to_string()))
}

/// Der Skript-Prozess: Auftrag lesen, ausführen, antworten.
pub fn serve(mut input: impl Read, mut output: impl Write) {
    let Some(start) = receive(&mut input) else {
        return;
    };
    let Some(url) = Reader(&start).text() else {
        return;
    };
    let Ok(mut script) = Script::new(url) else {
        return;
    };
    let mut page = Page::parse("");
    let mut known = 0;
    while let Some(frame) = receive(&mut input) {
        let Some(reply) = handle(&mut script, &mut page, &mut known, &frame) else {
            return;
        };
        if send(&mut output, &reply).is_err() {
            return;
        }
    }
}

fn handle(script: &mut Script, page: &mut Page, known: &mut u64, frame: &[u8]) -> Option<Vec<u8>> {
    let mut read = Reader(frame);
    if read.byte()? != 0 {
        let data = read.bytes()?;
        page.dom = Dom::decode(data)?;
        *known = hash(data);
    }
    let mut follow = true;
    let effects = match read.byte()? {
        RUN => {
            let scripts = (0..read.count()?)
                .map(|_| read.text().map(str::to_string))
                .collect::<Option<Vec<_>>>()?;
            script.run(page, &scripts)
        }
        CLICK => {
            let (wanted, effects) = script.click(page, read.number()?);
            follow = wanted;
            effects
        }
        EVENT => {
            let node = read.number()?;
            let (wanted, effects) = script.event(page, node, read.text()?, read.text()?);
            follow = wanted;
            effects
        }
        ANSWER => {
            let id = read.number()?;
            let answer = if read.byte()? != 0 {
                Ok(Response {
                    status: read.number()? as u16,
                    url: read.text()?.to_string(),
                    headers: read_pairs(&mut read)?,
                    body: read.text()?.to_string(),
                })
            } else {
                Err(read.text()?.to_string())
            };
            script.respond(page, id, answer)
        }
        TICK => script.tick(page),
        _ => return None,
    };

    let mut out = Writer::default();
    out.byte(u8::from(follow));
    out.byte(u8::from(effects.changed));
    optional(&mut out, effects.alert.as_deref());
    optional(&mut out, effects.navigate.as_deref());
    out.number(effects.submit.unwrap_or(NodeId::MAX));
    out.number(effects.requests.len() as u32);
    for request in &effects.requests {
        out.number(request.id);
        out.text(&request.url);
        out.text(&request.method);
        pairs(&mut out, &request.headers);
        out.text(&request.body);
    }
    let wait = script.deadline().map_or(u32::MAX, |t| {
        t.saturating_duration_since(Instant::now())
            .as_millis()
            .min(3_600_000) as u32
    });
    out.number(wait);
    let data = page.dom.encode();
    let now = hash(&data);
    out.byte(u8::from(now != *known));
    if now != *known {
        out.bytes(&data);
        *known = now;
    }
    Some(out.0)
}

struct Reply {
    follow: bool,
    effects: Effects,
    wait: Option<Duration>,
    dom: Option<Dom>,
    dom_hash: u64,
}

fn read_reply(frame: &[u8]) -> Option<Reply> {
    let mut read = Reader(frame);
    let follow = read.byte()? != 0;
    let changed = read.byte()? != 0;
    let alert = read_optional(&mut read)?;
    let navigate = read_optional(&mut read)?;
    let submit = Some(read.number()?).filter(|&n| n != NodeId::MAX);
    let count = read.count()?;
    if count > MAX_REQUESTS {
        return None;
    }
    let requests = (0..count)
        .map(|_| {
            Some(Request {
                id: read.number()?,
                url: read.text()?.to_string(),
                method: read.text()?.to_string(),
                headers: read_pairs(&mut read)?,
                body: read.text()?.to_string(),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let wait = read.number()?;
    let wait = (wait != u32::MAX).then(|| Duration::from_millis(u64::from(wait.min(3_600_000))));
    let (dom, dom_hash) = if read.byte()? != 0 {
        let data = read.bytes()?;
        (Some(Dom::decode(data)?), hash(data))
    } else {
        (None, 0)
    };
    Some(Reply {
        follow,
        effects: Effects {
            changed,
            alert,
            navigate,
            submit,
            requests,
        },
        wait,
        dom,
        dom_hash,
    })
}

/// Ein Faden schreibt, einer liest. Gelesen wird nur so viel, wie auch
/// abgeholt wird: Höchstens zwei Antworten liegen im Speicher.
fn connect(
    mut input: impl Write + Send + 'static,
    mut output: impl Read + Send + 'static,
) -> (mpsc::Sender<Vec<u8>>, mpsc::Receiver<Vec<u8>>) {
    let (orders, waiting) = mpsc::channel::<Vec<u8>>();
    std::thread::spawn(move || {
        for frame in waiting {
            if send(&mut input, &frame).is_err() {
                break;
            }
        }
    });
    let (sender, replies) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        while let Some(frame) = receive(&mut output) {
            if sender.send(frame).is_err() {
                break;
            }
        }
    });
    (orders, replies)
}

/// Die Skripte einer Seite, vom Browser aus gesehen.
pub struct Remote {
    /// Aufträge an den Faden, der sie schreibt: ein Prozess, der nicht liest,
    /// darf den Browser nicht festhalten.
    orders: mpsc::Sender<Vec<u8>>,
    replies: mpsc::Receiver<Vec<u8>>,
    patience: Duration,
    /// Stand des Baums, den der Skript-Prozess kennt.
    known: u64,
    next: Option<Instant>,
    /// Nach einem Fehler läuft nichts mehr.
    dead: bool,
    #[cfg(not(test))]
    process: soryn_sandbox::Process,
}

impl Remote {
    pub fn new(url: &str) -> Result<Remote, String> {
        let fail = |e: std::io::Error| format!("JavaScript startet nicht: {e}");
        // Im Test läuft die Gegenseite in einem Faden, über dieselben Leitungen.
        #[cfg(test)]
        let (input, output) = {
            let (from_browser, input) = std::io::pipe().map_err(fail)?;
            let (output, to_browser) = std::io::pipe().map_err(fail)?;
            std::thread::spawn(move || serve(from_browser, to_browser));
            (input, output)
        };
        #[cfg(not(test))]
        let (process, input, output) = {
            let program = std::env::current_exe().map_err(fail)?;
            let child = soryn_sandbox::spawn(&program, &["--skript-prozess"]).map_err(fail)?;
            (child.process, child.input, child.output)
        };
        let (orders, replies) = connect(input, output);
        let remote = Remote {
            orders,
            replies,
            patience: PATIENCE,
            known: 0,
            next: None,
            dead: false,
            #[cfg(not(test))]
            process,
        };
        let mut start = Writer::default();
        start.text(url);
        remote
            .orders
            .send(start.0)
            .map_err(|_| fail(std::io::ErrorKind::BrokenPipe.into()))?;
        Ok(remote)
    }

    fn call(&mut self, page: &mut Page, kind: u8, arguments: Writer) -> (bool, Effects) {
        if self.dead {
            return (true, Effects::default());
        }
        let mut frame = Writer::default();
        let data = page.dom.encode();
        let now = hash(&data);
        frame.byte(u8::from(now != self.known));
        if now != self.known {
            frame.bytes(&data);
        }
        drop(data);
        frame.byte(kind);
        frame.0.extend(arguments.0);
        // Liegt schon etwas da, hat der Prozess ungefragt geschickt.
        let quiet = self.replies.try_recv().is_err();
        let reply = quiet
            .then(|| self.orders.send(frame.0).ok())
            .flatten()
            // Die Geduld gilt für Senden und Antworten zusammen.
            .and_then(|()| self.replies.recv_timeout(self.patience).ok())
            .and_then(|frame| read_reply(&frame));
        let Some(mut reply) = reply else {
            self.stop();
            let effects = Effects {
                alert: Some("Die Skripte dieser Seite wurden beendet.".into()),
                ..Effects::default()
            };
            return (true, effects);
        };
        self.known = now;
        self.next = reply.wait.map(|w| Instant::now() + w);
        if let Some(dom) = reply.dom.take() {
            page.dom = dom;
            self.known = reply.dom_hash;
            reply.effects.changed = true;
        }
        reply.effects.submit = reply.effects.submit.filter(|&n| page.dom.contains(n));
        (reply.follow, reply.effects)
    }

    fn stop(&mut self) {
        self.dead = true;
        self.next = None;
        #[cfg(not(test))]
        self.process.stop();
    }

    pub fn run(&mut self, page: &mut Page, scripts: &[String]) -> Effects {
        let mut out = Writer::default();
        out.number(scripts.len() as u32);
        scripts.iter().for_each(|s| out.text(s));
        self.call(page, RUN, out).1
    }

    pub fn click(&mut self, page: &mut Page, node: NodeId) -> (bool, Effects) {
        let mut out = Writer::default();
        out.number(node);
        self.call(page, CLICK, out)
    }

    pub fn event(
        &mut self,
        page: &mut Page,
        node: NodeId,
        kind: &str,
        key: &str,
    ) -> (bool, Effects) {
        let mut out = Writer::default();
        out.number(node);
        out.text(kind);
        out.text(key);
        self.call(page, EVENT, out)
    }

    pub fn respond(
        &mut self,
        page: &mut Page,
        id: u32,
        answer: Result<Response, String>,
    ) -> Effects {
        let mut out = Writer::default();
        out.number(id);
        match answer {
            Ok(response) => {
                out.byte(1);
                out.number(u32::from(response.status));
                out.text(&response.url);
                pairs(&mut out, &response.headers);
                out.text(&response.body);
            }
            Err(message) => {
                out.byte(0);
                out.text(&message);
            }
        }
        self.call(page, ANSWER, out).1
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.next
    }

    pub fn tick(&mut self, page: &mut Page) -> Effects {
        self.call(page, TICK, Writer::default()).1
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Für die Prüfung im Test: was geht nach der Sperre noch?
pub fn probe() -> String {
    let locked = soryn_sandbox::lock_down();
    let file = std::fs::File::open(std::env::current_exe().unwrap_or_default());
    let file = file.is_ok();
    let new_file = std::env::temp_dir().join("soryn-probe");
    let write = std::fs::write(new_file, b"x").is_ok();
    let network = std::net::TcpListener::bind("127.0.0.1:0").is_ok();
    let program = std::process::Command::new("true").status().is_ok();
    format!("gesperrt={locked:?} lesen={file} schreiben={write} netz={network} programm={program}")
}

/// Einstieg des Skript-Prozesses: erst vorbereiten, dann absperren, dann
/// arbeiten.
pub fn run_process() -> Result<(), String> {
    // Die Zeitzone liest das System beim ersten Mal aus einer Datei.
    if let Ok(mut script) = Script::new("about:blank") {
        script.run(&mut Page::parse(""), &["new Date().toString()".into()]);
    }
    soryn_sandbox::lock_down()?;
    serve(std::io::stdin().lock(), std::io::stdout().lock());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn remote(input: impl Write + Send + 'static, output: impl Read + Send + 'static) -> Remote {
        let (orders, replies) = connect(input, output);
        Remote {
            orders,
            replies,
            patience: Duration::from_millis(300),
            known: 0,
            next: None,
            dead: false,
        }
    }

    #[test]
    fn a_process_that_does_not_read_cannot_hold_the_browser() {
        // Offene Leitungen, aber niemand liest oder antwortet.
        let (_unread, input) = std::io::pipe().unwrap();
        let (output, _silent) = std::io::pipe().unwrap();
        let mut remote = remote(input, output);
        let started = Instant::now();
        let large = "x".repeat(4 * 1024 * 1024);
        let effects = remote.run(&mut Page::parse(""), &[large]);
        assert!(effects.alert.is_some() && remote.dead);
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn a_process_that_floods_is_not_read_without_end() {
        let (_unread, input) = std::io::pipe().unwrap();
        let (output, mut flood) = std::io::pipe().unwrap();
        let sent = Arc::new(AtomicUsize::new(0));
        let count = sent.clone();
        std::thread::spawn(move || {
            let frame = vec![0; 1024 * 1024];
            while count.load(Ordering::SeqCst) < 100 && send(&mut flood, &frame).is_ok() {
                count.fetch_add(1, Ordering::SeqCst);
            }
        });
        let mut remote = remote(input, output);
        std::thread::sleep(Duration::from_millis(500));
        assert!(sent.load(Ordering::SeqCst) <= 2);
        // Ungefragt Geschicktes gilt als Fehler.
        let effects = remote.run(&mut Page::parse(""), &[]);
        assert!(effects.alert.is_some() && remote.dead);
    }
}
