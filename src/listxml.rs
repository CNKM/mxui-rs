use crate::error::AppResult;
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use serde::{Deserialize, Serialize};
use std::io::BufRead;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Rom {
    pub name: String,
    pub size: u64,
    pub crc: u32,
    pub status: u8, // 0 good, 1 baddump, 2 nodump
    pub optional: bool,
    pub region: String,
    pub merge: String,
    pub bios: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Disk {
    pub name: String,
    pub status: u8,
    pub optional: bool,
    pub region: String,
    pub merge: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Chip {
    pub kind: u8, // 0 cpu, 1 audio
    pub name: String,
    pub clock: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Display {
    pub dtype: String,
    pub rotate: u16,
    pub width: u32,
    pub height: u32,
    pub refresh: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Control {
    pub ctype: String,
    pub player: u8,
    pub buttons: u8,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SwList {
    pub tag: String,
    pub name: String,
    pub status: String,
}

/// Full machine record (parsed from `mame -listxml`).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Machine {
    pub name: String,
    pub description: String,
    pub year: String,
    pub manufacturer: String,
    pub sourcefile: String,
    pub cloneof: String,
    pub romof: String,
    pub sampleof: String,
    pub isbios: bool,
    pub isdevice: bool,
    pub ismechanical: bool,
    pub runnable: bool,
    pub roms: Vec<Rom>,
    pub disks: Vec<Disk>,
    pub devices: Vec<String>,
    pub samples: Vec<String>,
    pub chips: Vec<Chip>,
    pub displays: Vec<Display>,
    pub sound_channels: i32,
    pub players: i32,
    pub coins: i32,
    pub service: bool,
    pub tilt: bool,
    pub controls: Vec<Control>,
    pub dips: i32,
    pub driver_status: u8, // 0 good, 1 imperfect, 2 preliminary
    pub driver_emu: u8,
    pub color: u8,
    pub sound: u8,
    pub graphic: u8,
    pub savestate: u8, // 0 unsupported, 1 supported, 2 media
    pub cocktail: u8,
    pub features: Vec<(String, String)>,
    pub softwarelists: Vec<SwList>,
    pub slots: Vec<String>,
    pub devices_types: Vec<String>,
    pub mtype: u8, // 0 arcade, 1 console, 2 system, 3 device
}

fn status_u8(s: &str) -> u8 {
    match s {
        "good" => 0,
        "baddump" => 1,
        "nodump" => 2,
        "imperfect" => 1,
        "preliminary" => 2,
        "supported" => 1,
        "unsupported" => 0,
        "media" => 2,
        _ => 0,
    }
}

fn yes(s: &str) -> bool {
    s.eq_ignore_ascii_case("yes") || s == "1" || s.eq_ignore_ascii_case("true")
}

fn attr(e: &BytesStart, dec: quick_xml::encoding::Decoder, key: &[u8]) -> Option<String> {
    for a in e.attributes().flatten() {
        if a.key.as_ref() == key {
            return a.decode_and_unescape_value(dec).ok().map(|c| c.into_owned());
        }
    }
    None
}

fn parse_crc(s: &str) -> u32 {
    u32::from_str_radix(s.trim(), 16).unwrap_or(0)
}

impl Machine {
    fn finalize(&mut self) {
        let has_kbd_mouse = self.controls.iter().any(|c| c.ctype == "keyboard" || c.ctype == "mouse");
        if self.isdevice {
            self.mtype = 3;
        } else if self.coins > 0 {
            self.mtype = 0;
        } else if !self.softwarelists.is_empty() {
            self.mtype = 1;
        } else if has_kbd_mouse && self.dips == 0 {
            self.mtype = 2;
        } else if self.dips > 0 && !self.displays.is_empty() {
            self.mtype = 0;
        } else if !self.displays.is_empty() {
            self.mtype = 0;
        } else if !self.slots.is_empty() {
            self.mtype = 1;
        } else if has_kbd_mouse {
            self.mtype = 2;
        } else {
            self.mtype = 2;
        }
    }
}

/// Stream-parse `mame -listxml` output.
/// `on_machine` is called for every machine (used for progress reporting).
/// Parse `mame -listxml` and hand every finished machine to `on_machine` (streaming: the
/// caller can write them in batches instead of keeping the whole library in memory).
/// `on_progress` is called every 500 machines with the parsed count.
pub fn parse_listxml_stream<R: BufRead>(
    mut reader: R,
    mut on_progress: impl FnMut(usize),
    mut on_machine: impl FnMut(Machine),
) -> AppResult<String> {
    let mut xml = Reader::from_reader(&mut reader);
    xml.config_mut().trim_text(false);
    let mut buf: Vec<u8> = Vec::with_capacity(1 << 16);
    let mut count = 0usize;
    let mut build = String::new();
    let mut cur: Option<Machine> = None;
    let mut text_field: u8 = 0;
    let mut text_buf = String::new();
    let mut last_report = 0usize;

    loop {
        let ev = xml.read_event_into(&mut buf);
        match ev {
            Ok(Event::Start(ref e)) => {
                let dec = xml.decoder();
                let tag = e.name();
                let t: &[u8] = tag.as_ref();
                match t {
                    b"mame" => {
                        if let Some(b) = attr(e, dec, b"build") {
                            build = b;
                        }
                    }
                    b"machine" => {
                        let mut m = Machine::default();
                        m.name = attr(e, dec, b"name").unwrap_or_default();
                        m.sourcefile = attr(e, dec, b"sourcefile").unwrap_or_default();
                        m.cloneof = attr(e, dec, b"cloneof").unwrap_or_default();
                        m.romof = attr(e, dec, b"romof").unwrap_or_default();
                        m.sampleof = attr(e, dec, b"sampleof").unwrap_or_default();
                        m.isbios = attr(e, dec, b"isbios").map(|v| yes(&v)).unwrap_or(false);
                        m.isdevice = attr(e, dec, b"isdevice").map(|v| yes(&v)).unwrap_or(false);
                        m.ismechanical = attr(e, dec, b"ismechanical").map(|v| yes(&v)).unwrap_or(false);
                        m.runnable = attr(e, dec, b"runnable").map(|v| yes(&v)).unwrap_or(true);
                        cur = Some(m);
                    }
                    b"description" => {
                        text_field = 1;
                        text_buf.clear();
                    }
                    b"year" => {
                        text_field = 2;
                        text_buf.clear();
                    }
                    b"manufacturer" => {
                        text_field = 3;
                        text_buf.clear();
                    }
                    b"rom" => add_rom(&mut cur, e, dec),
                    b"disk" => add_disk(&mut cur, e, dec),
                    b"device_ref" => {
                        if let Some(m) = cur.as_mut() {
                            if let Some(n) = attr(e, dec, b"name") {
                                m.devices.push(n);
                            }
                        }
                    }
                    b"sample" => {
                        if let Some(m) = cur.as_mut() {
                            if let Some(n) = attr(e, dec, b"name") {
                                m.samples.push(n);
                            }
                        }
                    }
                    b"chip" => {
                        if let Some(m) = cur.as_mut() {
                            let kind = match attr(e, dec, b"type").as_deref() {
                                Some("cpu") => 0,
                                _ => 1,
                            };
                            let name = attr(e, dec, b"name").unwrap_or_default();
                            let clock = attr(e, dec, b"clock")
                                .and_then(|v| v.parse::<u64>().ok())
                                .unwrap_or(0);
                            if !name.is_empty() {
                                m.chips.push(Chip { kind, name, clock });
                            }
                        }
                    }
                    b"display" => {
                        if let Some(m) = cur.as_mut() {
                            let dtype = attr(e, dec, b"type").unwrap_or_else(|| "unknown".into());
                            let rotate = attr(e, dec, b"rotate")
                                .and_then(|v| v.parse::<u16>().ok())
                                .unwrap_or(0);
                            let width = attr(e, dec, b"width")
                                .and_then(|v| v.parse::<u32>().ok())
                                .unwrap_or(0);
                            let height = attr(e, dec, b"height")
                                .and_then(|v| v.parse::<u32>().ok())
                                .unwrap_or(0);
                            let refresh = attr(e, dec, b"refresh")
                                .and_then(|v| v.parse::<f32>().ok())
                                .unwrap_or(0.0);
                            m.displays.push(Display { dtype, rotate, width, height, refresh });
                        }
                    }
                    b"sound" => {
                        if let Some(m) = cur.as_mut() {
                            if let Some(c) = attr(e, dec, b"channels") {
                                m.sound_channels = c.parse::<i32>().unwrap_or(0);
                            }
                        }
                    }
                    b"input" => {
                        if let Some(m) = cur.as_mut() {
                            m.players = attr(e, dec, b"players")
                                .and_then(|v| v.parse::<i32>().ok())
                                .unwrap_or(0);
                            m.coins = attr(e, dec, b"coins")
                                .and_then(|v| v.parse::<i32>().ok())
                                .unwrap_or(0);
                            m.service = attr(e, dec, b"service").map(|v| yes(&v)).unwrap_or(false);
                            m.tilt = attr(e, dec, b"tilt").map(|v| yes(&v)).unwrap_or(false);
                        }
                    }
                    b"control" => {
                        if let Some(m) = cur.as_mut() {
                            let ctype = attr(e, dec, b"type").unwrap_or_default();
                            let player = attr(e, dec, b"player")
                                .and_then(|v| v.parse::<u8>().ok())
                                .unwrap_or(0);
                            let buttons = attr(e, dec, b"buttons")
                                .and_then(|v| v.parse::<u8>().ok())
                                .unwrap_or(0);
                            m.controls.push(Control { ctype, player, buttons });
                        }
                    }
                    b"dipswitch" => {
                        if let Some(m) = cur.as_mut() {
                            m.dips += 1;
                        }
                    }
                    b"driver" => {
                        if let Some(m) = cur.as_mut() {
                            m.driver_status = attr(e, dec, b"status")
                                .map(|v| status_u8(&v))
                                .unwrap_or(0);
                            m.driver_emu = attr(e, dec, b"emulation")
                                .map(|v| status_u8(&v))
                                .unwrap_or(0);
                            m.color = attr(e, dec, b"color").map(|v| status_u8(&v)).unwrap_or(0);
                            m.sound = attr(e, dec, b"sound").map(|v| status_u8(&v)).unwrap_or(0);
                            m.graphic = attr(e, dec, b"graphic").map(|v| status_u8(&v)).unwrap_or(0);
                            m.savestate = attr(e, dec, b"savestate")
                                .map(|v| status_u8(&v))
                                .unwrap_or(0);
                            m.cocktail = attr(e, dec, b"cocktail")
                                .map(|v| match v.as_str() {
                                    "supported" => 1,
                                    "unsupported" => 0,
                                    _ => 0,
                                })
                                .unwrap_or(0);
                        }
                    }
                    b"feature" => {
                        if let Some(m) = cur.as_mut() {
                            let ty = attr(e, dec, b"type").unwrap_or_default();
                            let st = attr(e, dec, b"status").unwrap_or_default();
                            if !ty.is_empty() {
                                m.features.push((ty, st));
                            }
                        }
                    }
                    b"softwarelist" => {
                        if let Some(m) = cur.as_mut() {
                            let tagv = attr(e, dec, b"tag").unwrap_or_default();
                            let name = attr(e, dec, b"name").unwrap_or_default();
                            let status = attr(e, dec, b"status").unwrap_or_default();
                            if !name.is_empty() {
                                m.softwarelists.push(SwList { tag: tagv, name, status });
                            }
                        }
                    }
                    b"slot" => {
                        if let Some(m) = cur.as_mut() {
                            if let Some(n) = attr(e, dec, b"name") {
                                m.slots.push(n);
                            }
                        }
                    }
                    b"device" => {
                        if let Some(m) = cur.as_mut() {
                            if let Some(t) = attr(e, dec, b"type") {
                                if !m.devices_types.contains(&t) {
                                    m.devices_types.push(t);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(ref e)) => {
                let dec = xml.decoder();
                let tag = e.name();
                let t: &[u8] = tag.as_ref();
                match t {
                    b"rom" => add_rom(&mut cur, e, dec),
                    b"disk" => add_disk(&mut cur, e, dec),
                    b"device_ref" => {
                        if let Some(m) = cur.as_mut() {
                            if let Some(n) = attr(e, dec, b"name") {
                                m.devices.push(n);
                            }
                        }
                    }
                    b"sample" => {
                        if let Some(m) = cur.as_mut() {
                            if let Some(n) = attr(e, dec, b"name") {
                                m.samples.push(n);
                            }
                        }
                    }
                    b"chip" => {
                        if let Some(m) = cur.as_mut() {
                            let kind = match attr(e, dec, b"type").as_deref() {
                                Some("cpu") => 0,
                                _ => 1,
                            };
                            let name = attr(e, dec, b"name").unwrap_or_default();
                            let clock = attr(e, dec, b"clock")
                                .and_then(|v| v.parse::<u64>().ok())
                                .unwrap_or(0);
                            if !name.is_empty() {
                                m.chips.push(Chip { kind, name, clock });
                            }
                        }
                    }
                    b"display" => {
                        if let Some(m) = cur.as_mut() {
                            let dtype = attr(e, dec, b"type").unwrap_or_else(|| "unknown".into());
                            let rotate = attr(e, dec, b"rotate")
                                .and_then(|v| v.parse::<u16>().ok())
                                .unwrap_or(0);
                            let width = attr(e, dec, b"width")
                                .and_then(|v| v.parse::<u32>().ok())
                                .unwrap_or(0);
                            let height = attr(e, dec, b"height")
                                .and_then(|v| v.parse::<u32>().ok())
                                .unwrap_or(0);
                            let refresh = attr(e, dec, b"refresh")
                                .and_then(|v| v.parse::<f32>().ok())
                                .unwrap_or(0.0);
                            m.displays.push(Display { dtype, rotate, width, height, refresh });
                        }
                    }
                    b"sound" => {
                        if let Some(m) = cur.as_mut() {
                            if let Some(c) = attr(e, dec, b"channels") {
                                m.sound_channels = c.parse::<i32>().unwrap_or(0);
                            }
                        }
                    }
                    b"input" => {
                        if let Some(m) = cur.as_mut() {
                            m.players = attr(e, dec, b"players")
                                .and_then(|v| v.parse::<i32>().ok())
                                .unwrap_or(0);
                            m.coins = attr(e, dec, b"coins")
                                .and_then(|v| v.parse::<i32>().ok())
                                .unwrap_or(0);
                            m.service = attr(e, dec, b"service").map(|v| yes(&v)).unwrap_or(false);
                            m.tilt = attr(e, dec, b"tilt").map(|v| yes(&v)).unwrap_or(false);
                        }
                    }
                    b"control" => {
                        if let Some(m) = cur.as_mut() {
                            let ctype = attr(e, dec, b"type").unwrap_or_default();
                            let player = attr(e, dec, b"player")
                                .and_then(|v| v.parse::<u8>().ok())
                                .unwrap_or(0);
                            let buttons = attr(e, dec, b"buttons")
                                .and_then(|v| v.parse::<u8>().ok())
                                .unwrap_or(0);
                            m.controls.push(Control { ctype, player, buttons });
                        }
                    }
                    b"dipswitch" => {
                        if let Some(m) = cur.as_mut() {
                            m.dips += 1;
                        }
                    }
                    b"driver" => {
                        if let Some(m) = cur.as_mut() {
                            m.driver_status = attr(e, dec, b"status")
                                .map(|v| status_u8(&v))
                                .unwrap_or(0);
                            m.driver_emu = attr(e, dec, b"emulation")
                                .map(|v| status_u8(&v))
                                .unwrap_or(0);
                            m.color = attr(e, dec, b"color").map(|v| status_u8(&v)).unwrap_or(0);
                            m.sound = attr(e, dec, b"sound").map(|v| status_u8(&v)).unwrap_or(0);
                            m.graphic = attr(e, dec, b"graphic").map(|v| status_u8(&v)).unwrap_or(0);
                            m.savestate = attr(e, dec, b"savestate")
                                .map(|v| status_u8(&v))
                                .unwrap_or(0);
                            m.cocktail = attr(e, dec, b"cocktail")
                                .map(|v| match v.as_str() {
                                    "supported" => 1,
                                    _ => 0,
                                })
                                .unwrap_or(0);
                        }
                    }
                    b"feature" => {
                        if let Some(m) = cur.as_mut() {
                            let ty = attr(e, dec, b"type").unwrap_or_default();
                            let st = attr(e, dec, b"status").unwrap_or_default();
                            if !ty.is_empty() {
                                m.features.push((ty, st));
                            }
                        }
                    }
                    b"softwarelist" => {
                        if let Some(m) = cur.as_mut() {
                            let tagv = attr(e, dec, b"tag").unwrap_or_default();
                            let name = attr(e, dec, b"name").unwrap_or_default();
                            let status = attr(e, dec, b"status").unwrap_or_default();
                            if !name.is_empty() {
                                m.softwarelists.push(SwList { tag: tagv, name, status });
                            }
                        }
                    }
                    b"slot" => {
                        if let Some(m) = cur.as_mut() {
                            if let Some(n) = attr(e, dec, b"name") {
                                m.slots.push(n);
                            }
                        }
                    }
                    b"device" => {
                        if let Some(m) = cur.as_mut() {
                            if let Some(t) = attr(e, dec, b"type") {
                                if !m.devices_types.contains(&t) {
                                    m.devices_types.push(t);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(ref e)) => {
                if text_field != 0 {
                    if let Ok(s) = e.xml_content() {
                        text_buf.push_str(&s);
                    }
                }
            }
            Ok(Event::CData(ref e)) => {
                if text_field != 0 {
                    if let Ok(s) = std::str::from_utf8(e.as_ref()) {
                        text_buf.push_str(s);
                    }
                }
            }
            Ok(Event::End(ref e)) => {
                let tag = e.name();
                let t: &[u8] = tag.as_ref();
                match t {
                    b"description" => {
                        if let Some(m) = cur.as_mut() {
                            m.description = text_buf.trim().to_string();
                        }
                        text_field = 0;
                    }
                    b"year" => {
                        if let Some(m) = cur.as_mut() {
                            m.year = text_buf.trim().to_string();
                        }
                        text_field = 0;
                    }
                    b"manufacturer" => {
                        if let Some(m) = cur.as_mut() {
                            m.manufacturer = text_buf.trim().to_string();
                        }
                        text_field = 0;
                    }
                    b"machine" => {
                        if let Some(mut m) = cur.take() {
                            m.finalize();
                            count += 1;
                            on_machine(m);
                            if count - last_report >= 500 {
                                last_report = count;
                                on_progress(count);
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err((format!("xml parse error at {}: {}", xml.buffer_position(), e)).into());
            }
            _ => {}
        }
        buf.clear();
    }
    on_progress(count);
    Ok(build)
}

fn add_rom(cur: &mut Option<Machine>, e: &BytesStart, dec: quick_xml::encoding::Decoder) {
    if let Some(m) = cur.as_mut() {
        let name = attr(e, dec, b"name").unwrap_or_default();
        if name.is_empty() {
            return;
        }
        let size = attr(e, dec, b"size").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        let crc = attr(e, dec, b"crc").map(|v| parse_crc(&v)).unwrap_or(0);
        let status = attr(e, dec, b"status").map(|v| status_u8(&v)).unwrap_or(0);
        let optional = attr(e, dec, b"optional").map(|v| yes(&v)).unwrap_or(false);
        let region = attr(e, dec, b"region").unwrap_or_default();
        let merge = attr(e, dec, b"merge").unwrap_or_default();
        let bios = attr(e, dec, b"bios").unwrap_or_default();
        m.roms.push(Rom { name, size, crc, status, optional, region, merge, bios });
    }
}

fn add_disk(cur: &mut Option<Machine>, e: &BytesStart, dec: quick_xml::encoding::Decoder) {
    if let Some(m) = cur.as_mut() {
        let name = attr(e, dec, b"name").unwrap_or_default();
        if name.is_empty() {
            return;
        }
        let status = attr(e, dec, b"status").map(|v| status_u8(&v)).unwrap_or(0);
        let optional = attr(e, dec, b"optional").map(|v| yes(&v)).unwrap_or(false);
        let region = attr(e, dec, b"region").unwrap_or_default();
        let merge = attr(e, dec, b"merge").unwrap_or_default();
        m.disks.push(Disk { name, status, optional, region, merge });
    }
}
