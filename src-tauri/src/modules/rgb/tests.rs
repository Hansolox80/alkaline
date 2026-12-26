//! A complete conversation with a test OpenRGB server. The blocks follow the format of OpenRGB 1.1, checked against the
//! real program during development.

use super::color::Rgb;
use super::effect::{Effect, Look};
use super::openrgb::OpenRgb;
use super::*;
use crate::core::paths::temp_dir;
use crate::core::shake;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{channel, Receiver, Sender};

struct Block(Vec<u8>);

impl Block {
    fn u16(mut self, v: usize) -> Self {
        self.0.extend((v as u16).to_le_bytes());
        self
    }
    fn u32(mut self, v: u32) -> Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    fn text(self, s: &str) -> Self {
        let mut b = self.u16(s.len() + 1);
        b.0.extend(s.as_bytes());
        b.0.push(0);
        b
    }
    fn when(self, yes: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if yes {
            f(self)
        } else {
            self
        }
    }
    /// Name, flags, way of coloring and the colors of the mode.
    fn mode(self, v: u32, name: &str, flags: u32, color_mode: u32, colors: &[u32]) -> Self {
        let b = self.text(name).u32(7).u32(flags).u32(10).u32(0);
        let b = b.when(v >= 3, |b| b.u32(0).u32(4)).u32(0).u32(2).u32(5);
        let b = b.when(v >= 3, |b| b.u32(4)).u32(0).u32(color_mode).u16(colors.len());
        colors.iter().fold(b, |b, c| b.u32(*c))
    }
    fn zone(self, v: u32, name: &str, range: [u32; 3], flags: u32) -> Self {
        let b = self.text(name).u32(1).u32(range[0]).u32(range[1]).u32(range[2]).u16(0);
        b.when(v >= 4, |b| b.u16(1).text("part").u32(1).u32(0).u32(1)).when(v >= 5, |b| b.u32(flags))
    }
}

const PER_LED: u32 = 1 << 5;
const MODE_COLOR: u32 = 1 << 6;
const SPEED: u32 = 1;
const SAVES: u32 = 1 << 9;

/// Motherboard with a per-LED mode, an effect of its own and an adjustable header.
fn board(v: u32, strip: u32) -> Vec<u8> {
    let leds = 2 + strip;
    let b = Block(vec![0; 4]).u32(0).text("Board").when(v >= 1, |b| b.text("ASUS"));
    let b = b.text("Aura").text("1.0").text("SN1").text("I2C").u16(2).u32(1);
    let b = b.mode(v, "Direct", PER_LED, 1, &[]).mode(v, "Breathing", SPEED | MODE_COLOR, 2, &[0x0000FF]);
    let b = b.u16(2).zone(v, "Heatsink", [2, 2, 2], 0).zone(v, "ARGB 1", [0, 120, strip], 0);
    let b = (0..leds).fold(b.u16(leds as usize), |b, i| b.text(&format!("LED {i}")).u32(i));
    let b = (0..leds).fold(b.u16(leds as usize), |b, i| b.u32(0x10 + i));
    b.when(v >= 5, |b| b.u16(0).u32(1)).0
}

/// Memory that writes each change and has a single color.
fn ram(v: u32) -> Vec<u8> {
    let b = Block(vec![0; 4]).u32(1).text("Stick").when(v >= 1, |b| b.text("G.Skill"));
    let b = b.text("").text("").text("").text("I2C 0x58").u16(1).u32(0);
    let b = b.mode(v, "Static", MODE_COLOR | SAVES, 2, &[0x00FF00]).u16(1).zone(v, "Stick", [5, 5, 5], 0);
    let b = (0..5).fold(b.u16(5), |b, i| b.text("LED").u32(i));
    let b = (0..5).fold(b.u16(5), |b, _| b.u32(0));
    b.when(v >= 5, |b| b.u16(0).u32(1)).0
}

type Packet = (u32, u32, Vec<u8>);

fn read(s: &mut TcpStream) -> Option<Packet> {
    let mut h = [0u8; 16];
    s.read_exact(&mut h).ok()?;
    assert_eq!(&h[..4], b"ORGB");
    let n = |i: usize| u32::from_le_bytes(h[i..i + 4].try_into().unwrap());
    let mut b = vec![0; n(12) as usize];
    s.read_exact(&mut b).ok()?;
    Some((n(4), n(8), b))
}

fn reply(s: &mut TcpStream, dev: u32, id: u32, b: &[u8]) {
    let mut p = b"ORGB".to_vec();
    for v in [dev, id, b.len() as u32] {
        p.extend(v.to_le_bytes());
    }
    p.extend(b);
    let _ = s.write_all(&p);
}

/// Serves one connection in the requested version and passes on the commands received.
fn serve(l: TcpListener, version: u32, got: Sender<Packet>) {
    let Ok((mut s, _)) = l.accept() else { return };
    let mut strip = 0;
    while let Some((dev, id, b)) = read(&mut s) {
        match id {
            40 if version > 0 => reply(&mut s, 0, 40, &version.to_le_bytes()),
            40 | 50 => {}
            // A notice in the middle of the answer can't confuse the client.
            0 => {
                reply(&mut s, 0, 100, &[]);
                reply(&mut s, 0, 0, &2u32.to_le_bytes());
            }
            1 => {
                assert_eq!(b.is_empty(), version == 0);
                reply(&mut s, dev, 1, &if dev == 0 { board(version, strip) } else { ram(version) });
            }
            _ => {
                if id == 1000 {
                    strip = u32::from_le_bytes(b[4..8].try_into().unwrap());
                }
                let _ = got.send((dev, id, b));
            }
        }
    }
}

fn open(version: u32, tag: &str) -> (OpenRgb, Receiver<Packet>, PathBuf) {
    open_after(Duration::ZERO, version, tag)
}

/// The server only starts answering after `delay`, as on a busy PC.
fn open_after(delay: Duration, version: u32, tag: &str) -> (OpenRgb, Receiver<Packet>, PathBuf) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        serve(l, version, tx)
    });
    let file = temp_dir(tag).join("rgb_original.json");
    (OpenRgb::open(port, file.clone()).unwrap(), rx, file)
}

fn next(rx: &Receiver<Packet>) -> Packet {
    rx.recv_timeout(Duration::from_secs(5)).expect("a command")
}

/// Colors of an UPDATELEDS.
fn leds(p: &Packet) -> Vec<u32> {
    assert_eq!(p.1, 1050);
    assert_eq!(u32::from_le_bytes(p.2[..4].try_into().unwrap()) as usize, p.2.len());
    let n = u16::from_le_bytes([p.2[4], p.2[5]]) as usize;
    let v: Vec<u32> = p.2[6..].chunks(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
    assert_eq!(v.len(), n);
    v
}

#[test]
fn understands_every_version_of_the_protocol() {
    for v in 0..=6 {
        let (l, _rx, _) = open(v, &format!("rgb-v{v}"));
        assert_eq!(l.version(), v.min(5));
        let p = l.parts();
        assert_eq!((p.len(), p[0].name.clone(), p[0].kind), (2, "Board".into(), "motherboard"));
        assert_eq!(p[0].vendor, if v == 0 { "" } else { "ASUS" });
        assert_eq!((p[0].ability, p[1].ability), (Ability::PerLed, Ability::Slow));
        assert_eq!(p[0].native, vec![Effect::Breathing]);
        assert_eq!(p[0].zones.iter().map(|z| (z.leds, z.max)).collect::<Vec<_>>(), [(2, 2), (0, 120)]);
        assert_eq!((p[0].key.as_str(), p[1].key.as_str()), ("openrgb:Board:SN1", "openrgb:Stick:I2C 0x58"));
    }
}

#[test]
fn a_busy_pc_does_not_look_like_an_old_openrgb() {
    let (l, _rx, _) = open_after(Duration::from_millis(1700), 5, "rgb-busy");
    assert_eq!(l.version(), 5);
}

#[test]
fn paints_stores_the_original_and_gives_back() {
    let (mut l, rx, file) = open(5, "rgb-back");
    l.paint(0, &[Rgb::new(1, 2, 3), Rgb::new(4, 5, 6)]).unwrap();
    let mode = next(&rx);
    assert_eq!((mode.0, mode.1, mode.2[4]), (0, 1101, 0), "enters Direct mode");
    assert_eq!(leds(&next(&rx)), [0x030201, 0x060504]);
    assert!(file.exists(), "the original goes to disk before the change");
    // The next frames don't change the mode again.
    l.paint(0, &[Rgb::BLACK, Rgb::BLACK]).unwrap();
    assert_eq!(leds(&next(&rx)), [0, 0]);
    l.release(0).unwrap();
    let back = next(&rx);
    assert_eq!((back.1, back.2[4]), (1101, 1), "back to Breathing mode");
    let same = Block(vec![]).mode(5, "Breathing", SPEED | MODE_COLOR, 2, &[0x0000FF]).0;
    assert_eq!(back.2[8..], same, "with the previous speed and color");
    assert!(!file.exists());
}

#[test]
fn an_adjusted_header_comes_back_with_the_right_colors() {
    let (mut l, rx, _) = open(5, "rgb-plug");
    assert!(l.resize(0, 0, 3).is_err(), "fixed-size zone");
    assert!(l.resize(0, 1, 121).is_err(), "above the limit");
    l.native(0, &Look { effect: Effect::Breathing, ..Default::default() }).unwrap();
    assert_eq!(next(&rx).1, 1101);
    l.resize(0, 1, 4).unwrap();
    assert_eq!(next(&rx).2, [1u32.to_le_bytes(), 4u32.to_le_bytes()].concat());
    assert_eq!(l.parts()[0].pos.len(), 6);
    l.paint(0, &[Rgb::new(9, 9, 9); 6]).unwrap();
    assert_eq!((next(&rx).1, leds(&next(&rx)).len()), (1101, 6));
}

#[test]
fn a_single_color_component_uses_its_own_mode() {
    let (mut l, rx, _) = open(4, "rgb-one-color");
    l.paint(1, &[Rgb::new(255, 0, 0); 5]).unwrap();
    let p = next(&rx);
    assert_eq!((p.0, p.1), (1, 1101));
    assert_eq!(p.2[p.2.len() - 4..], 0x0000FFu32.to_le_bytes(), "red in OpenRGB's format");
}

#[test]
fn whoever_does_not_speak_the_protocol_is_refused() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        if let Ok((mut s, _)) = l.accept() {
            let _ = s.write_all(b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n");
            std::thread::sleep(Duration::from_millis(300));
        }
    });
    let e = OpenRgb::open(port, temp_dir("rgb-http").join("x.json")).err().unwrap();
    assert!(e.message.has("the OpenRGB protocol"), "{}", e.message);
}

#[test]
fn presets_and_temporary_change() {
    let ctx = Ctx::new(crate::core::paths::Paths::at(temp_dir("rgb-presets")));
    assert!(save_preset(&ctx, NameArgs { name: "Night".into() }).is_err(), "nothing chosen yet");
    let red = Choice { look: Look { color: Rgb::new(255, 0, 0), ..Default::default() }, zones: BTreeMap::new() };
    with(&ctx, |s| drop(s.looks.insert("openrgb:x:1".into(), red.clone()))).unwrap();
    let s = save_preset(&ctx, NameArgs { name: " Night ".into() }).unwrap();
    assert_eq!((s.presets.len(), s.presets[0].name.as_str(), s.presets[0].current), (1, "Night", false));
    with(&ctx, |s| s.looks.clear()).unwrap();
    // Saving with the same name replaces it.
    with(&ctx, |s| drop(s.looks.insert("openrgb:y:1".into(), red))).unwrap();
    assert_eq!(save_preset(&ctx, NameArgs { name: "night".into() }).unwrap().presets.len(), 1);
    // What a game changed comes back later, including the control being off.
    with(&ctx, |s| s.looks.clear()).unwrap();
    assert_eq!(hold(&ctx, 1).unwrap(), ("Night".to_string(), 0));
    assert!(with(&ctx, |s| s.on && s.looks.contains_key("openrgb:y:1")).unwrap());
    assert!(status(&ctx, ()).unwrap().held);
    assert!(unhold(&ctx).unwrap());
    assert!(!unhold(&ctx).unwrap(), "gives back only once");
    assert!(with(&ctx, |s| !s.on && s.looks.is_empty() && s.kept.is_none()).unwrap());
    assert!(hold(&ctx, 99).is_err());
    assert!(config(&ctx, ConfigArgs { port: Some(80), restore_on_start: None, hardware: None }).is_err());
}

#[test]
fn a_damaged_device_stops_nothing() {
    for v in 0..=5 {
        assert!(super::openrgb::tests::understand(&board(v, 8), v).is_some());
        shake::bytes(&board(v, 8), |b| drop(super::openrgb::tests::understand(b, v)));
    }
    shake::bytes(&ram(5), |b| drop(super::openrgb::tests::understand(b, 5)));
}
