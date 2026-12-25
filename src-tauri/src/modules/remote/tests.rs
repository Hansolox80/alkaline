use super::*;
use crate::core::paths::{temp_dir, Paths};
use crate::core::telemetry::Snapshot;
use parking_lot::Mutex;
use std::io::{Read, Write as _};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;
use tungstenite::{Message, WebSocket};

/// The tests turn on the same server, which is unique in the process.
static ONE: Mutex<()> = Mutex::new(());

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn get(port: u16, path: &str) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(s, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    let mut out = vec![];
    s.read_to_end(&mut out).unwrap();
    String::from_utf8_lossy(&out).into_owned()
}

fn open(port: u16, code: &str) -> WebSocket<TcpStream> {
    let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
    tungstenite::client(format!("ws://127.0.0.1:{port}/live?k={code}"), s).unwrap().0
}

/// Reads until the server closes and returns the code of the close.
fn closing(ws: &mut WebSocket<TcpStream>) -> u16 {
    loop {
        if let Message::Close(f) = ws.read().unwrap() {
            return f.unwrap().code.into();
        }
    }
}

#[test]
fn phone_from_start_to_finish() {
    let _one = ONE.lock();
    let ctx = Ctx::new(Paths::at(temp_dir("remote")));
    ctx.start_telemetry();
    let port = free_port();
    config(&ctx, ConfigArgs { port: Some(port), restore_on_start: None }).unwrap();
    assert!(!status(&ctx, ()).unwrap().phone.on, "it starts turned off");
    assert!(status(&ctx, ()).unwrap().phone.addresses.is_empty());

    assert!(enable(&ctx, OnArgs { on: true }).unwrap().phone.on);
    let code = ctx.config().remote.code.clone();
    assert_eq!(code.len(), 32);
    let page = get(port, "/");
    assert!(page.starts_with("HTTP/1.1 200") && page.contains("Content-Security-Policy"), "{}", &page[..200]);
    assert!(!page.contains(&code), "the page doesn't give the code away");
    assert!(get(port, "/api").starts_with("HTTP/1.1 404"));
    assert!(get(port, "/icon.png").starts_with("HTTP/1.1 200"));

    let mut ws = open(port, &code);
    // Each message brings one part, and the ones that rarely change don't come again.
    let mut part = |name: &str| loop {
        let m: serde_json::Value = serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap();
        if !m[name].is_null() {
            return m;
        }
    };
    let hello = part("words");
    assert!(hello["past"].is_array());
    assert_eq!((&hello["words"]["t"]["web_live"], &hello["words"]["currency"]), (&"Live".into(), &"USD".into()));
    let who = part("who")["who"].clone();
    assert!(who["cpu"].is_string() && who["version"].as_str().unwrap().contains(" — "), "{who}");
    let live = part("ram");
    assert!(live["ram"][1].as_f64().unwrap() > 0.0, "{live}");
    // Another currency arrives without opening the page again.
    ctx.update_config(|c| c.currency = crate::i18n::Currency::Eur).unwrap();
    assert_eq!(part("words")["words"]["currency"], "EUR");
    assert_eq!(status(&ctx, ()).unwrap().phone.clients.len(), 1);

    // A wrong code receives nothing; changing the code drops whoever had the old one.
    assert_eq!(closing(&mut open(port, "0123")), 4001);
    renew(&ctx, ()).unwrap();
    assert_eq!(closing(&mut ws), 4001);
    assert_eq!(closing(&mut open(port, &code)), 4001);

    let mut ws = open(port, &ctx.config().remote.code);
    ws.read().unwrap();
    assert!(!enable(&ctx, OnArgs { on: false }).unwrap().phone.on);
    assert_eq!(closing(&mut ws), 4002);
    TcpListener::bind(("127.0.0.1", port)).expect("the port is free after turning off");
    for _ in 0..40 {
        if panel::clients().is_empty() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("the device stayed on the list");
}

#[test]
fn a_busy_port_does_not_bring_the_dashboard_down() {
    let _one = ONE.lock();
    let ctx = Ctx::new(Paths::at(temp_dir("remote-port")));
    let port = free_port();
    config(&ctx, ConfigArgs { port: Some(port), restore_on_start: Some(true) }).unwrap();
    enable(&ctx, OnArgs { on: true }).unwrap();
    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let other = taken.local_addr().unwrap().port();
    let e = config(&ctx, ConfigArgs { port: Some(other), restore_on_start: None }).err().unwrap();
    assert!(e.message.has(&other.to_string()), "{}", e.message);
    assert_eq!((ctx.config().remote.port, panel::port()), (port, Some(port)));
    assert!(get(port, "/").starts_with("HTTP/1.1 200"));
    assert!(config(&ctx, ConfigArgs { port: Some(80), restore_on_start: None }).is_err());
    panel::stop();
}

#[test]
fn the_display_asks_for_a_valid_port() {
    let ctx = Ctx::new(Paths::at(temp_dir("remote-serial")));
    let a = |j: &str| serde_json::from_str::<DisplayArgs>(j).unwrap();
    assert!(display(&ctx, a(r#"{"on":true}"#)).err().unwrap().message.has("port"));
    assert!(display(&ctx, a(r#"{"port":"C:\\x"}"#)).is_err());
    assert!(display(&ctx, a(r#"{"baud":123}"#)).is_err());
    let s = display(&ctx, a(r#"{"port":"COM213","baud":9600}"#)).unwrap();
    assert!(s.display.live.is_none() && s.display.baud == 9600);
    // A port that doesn't exist: the sending turns on, but shows the reason.
    display(&ctx, a(r#"{"on":true}"#)).unwrap();
    let error = (0..60).find_map(|_| {
        std::thread::sleep(Duration::from_millis(50));
        serde_json::to_value(display::live()?).unwrap()["error"].as_str().map(String::from)
    });
    assert!(error.unwrap().contains("COM213"));
    display::stop();
    assert!(serde_json::from_str::<serde_json::Value>(&data::line(&Snapshot::default())).is_ok());
}
