//! Die Sperre lässt sich nur an einem eigenen Prozess prüfen.

#[cfg(target_os = "linux")]
#[test]
fn a_locked_process_cannot_reach_the_system() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_soryn"))
        .arg("--skript-probe")
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "gesperrt=Ok(true) lesen=false schreiben=false netz=false programm=false"
    );
}

/// Unter der Sperre müssen Skripte noch alles Übliche können.
#[test]
fn scripts_work_in_the_real_locked_process() {
    use noryx::wire::{Reader, Writer};
    use std::io::{Read, Write};
    use std::process::{Command, Stdio};

    let mut child = Command::new(env!("CARGO_BIN_EXE_soryn"))
        .arg("--skript-prozess")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = child.stdout.take().unwrap();
    let mut send = |frame: &[u8]| {
        input
            .write_all(&(frame.len() as u32).to_le_bytes())
            .unwrap();
        input.write_all(frame).unwrap();
        input.flush().unwrap();
    };
    let mut start = Writer::default();
    start.text("https://example.com/");
    send(&start.0);

    let script = "
        const big = [];
        for (let i = 0; i < 200000; i++) big.push({ i, t: 'x' + i });
        const year = new Date().getFullYear() > 2000;
        setTimeout(() => {}, 5);
        document.getElementById('a').textContent = 'neu';
        alert([big.length, year, Math.random() < 1, /x(\\d+)/.exec(big[7].t)[1]].join());
    ";
    let mut run = Writer::default();
    run.byte(1);
    run.bytes(&noryx::Page::parse("<p id=a>alt</p>").dom.encode());
    run.byte(1);
    run.number(1);
    run.text(script);
    send(&run.0);

    let mut length = [0; 4];
    output.read_exact(&mut length).unwrap();
    let mut reply = vec![0; u32::from_le_bytes(length) as usize];
    output.read_exact(&mut reply).unwrap();
    let mut read = Reader(&reply);
    let (_follow, changed, alerted) = (read.byte(), read.byte(), read.byte());
    assert_eq!((changed, alerted), (Some(1), Some(1)));
    assert_eq!(read.text(), Some("200000,true,true,7"));
    drop(input);
    assert!(child.wait().unwrap().success());
}
