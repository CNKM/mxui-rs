use quick_xml::events::Event;
use quick_xml::Reader;
use std::collections::HashMap;
use std::path::Path;

fn decode_text(bytes: &[u8]) -> String {
    let b = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) { &bytes[3..] } else { bytes };
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => {
            let (cow, _, _) = encoding_rs::GBK.decode(b);
            cow.into_owned()
        }
    }
}

pub fn read_text_file(p: &Path) -> Option<String> {
    let bytes = std::fs::read(p).ok()?;
    Some(decode_text(&bytes))
}

/// Parse a `$info=<romset[,romset...]>` ... `$end` DAT file (mameinfo / command / gameinit / story / sysinfo).
pub fn parse_info_dat(text: &str) -> Vec<(Vec<String>, String)> {
    let mut out: Vec<(Vec<String>, String)> = Vec::new();
    let mut cur_names: Vec<String> = Vec::new();
    let mut body: Vec<String> = Vec::new();
    let mut in_block = false;
    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("$info=") {
            if in_block && !cur_names.is_empty() {
                out.push((std::mem::take(&mut cur_names), body.join("\n")));
            }
            body.clear();
            cur_names = rest
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            in_block = true;
            continue;
        }
        if t == "$end" {
            if in_block && !cur_names.is_empty() {
                out.push((std::mem::take(&mut cur_names), body.join("\n")));
            }
            body.clear();
            in_block = false;
            continue;
        }
        if !in_block {
            continue;
        }
        if t.starts_with("$mame") || t.starts_with("$mess") || t.starts_with("$cmd") || t.starts_with("$bio") {
            continue;
        }
        body.push(line.to_string());
    }
    if in_block && !cur_names.is_empty() {
        out.push((cur_names, body.join("\n")));
    }
    for (_, b) in out.iter_mut() {
        *b = b.trim().to_string();
    }
    out
}

pub struct HistoryData {
    pub machines: HashMap<String, String>,
    pub software: HashMap<(String, String), String>,
}

/// Parse MAME history.xml (arcade-history project format).
pub fn parse_history_xml(path: &Path) -> HistoryData {
    let mut machines: HashMap<String, String> = HashMap::new();
    let mut software: HashMap<(String, String), String> = HashMap::new();
    let f = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(_) => return HistoryData { machines, software },
    };
    let reader = std::io::BufReader::with_capacity(1 << 20, f);
    let mut xml = Reader::from_reader(reader);
    xml.config_mut().trim_text(false);
    let mut buf: Vec<u8> = Vec::with_capacity(1 << 16);

    let mut systems: Vec<String> = Vec::new();
    let mut items: Vec<(String, String)> = Vec::new();
    let mut in_text = false;
    let mut text = String::new();
    let mut in_entry = false;

    loop {
        match xml.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let dec = xml.decoder();
                match e.name().as_ref() {
                    b"entry" => {
                        in_entry = true;
                        systems.clear();
                        items.clear();
                        text.clear();
                    }
                    b"text" => {
                        if in_entry {
                            in_text = true;
                        }
                    }
                    b"system" => {
                        if in_entry {
                            for a in e.attributes().flatten() {
                                if a.key.as_ref() == b"name" {
                                    if let Ok(v) = a.decode_and_unescape_value(dec) {
                                        systems.push(v.into_owned());
                                    }
                                }
                            }
                        }
                    }
                    b"item" => {
                        if in_entry {
                            let mut list = String::new();
                            let mut name = String::new();
                            for a in e.attributes().flatten() {
                                match a.key.as_ref() {
                                    b"list" => {
                                        if let Ok(v) = a.decode_and_unescape_value(dec) {
                                            list = v.into_owned();
                                        }
                                    }
                                    b"name" => {
                                        if let Ok(v) = a.decode_and_unescape_value(dec) {
                                            name = v.into_owned();
                                        }
                                    }
                                    _ => {}
                                }
                            }
                            if !name.is_empty() {
                                items.push((list, name));
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(ref e)) => {
                let dec = xml.decoder();
                match e.name().as_ref() {
                    b"system" => {
                        if in_entry {
                            for a in e.attributes().flatten() {
                                if a.key.as_ref() == b"name" {
                                    if let Ok(v) = a.decode_and_unescape_value(dec) {
                                        systems.push(v.into_owned());
                                    }
                                }
                            }
                        }
                    }
                    b"item" => {
                        if in_entry {
                            let mut list = String::new();
                            let mut name = String::new();
                            for a in e.attributes().flatten() {
                                match a.key.as_ref() {
                                    b"list" => {
                                        if let Ok(v) = a.decode_and_unescape_value(dec) {
                                            list = v.into_owned();
                                        }
                                    }
                                    b"name" => {
                                        if let Ok(v) = a.decode_and_unescape_value(dec) {
                                            name = v.into_owned();
                                        }
                                    }
                                    _ => {}
                                }
                            }
                            if !name.is_empty() {
                                items.push((list, name));
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(ref e)) => {
                if in_text {
                    if let Ok(s) = e.xml_content() {
                        text.push_str(&s);
                    }
                }
            }
            Ok(Event::CData(ref e)) => {
                if in_text {
                    if let Ok(s) = std::str::from_utf8(e.as_ref()) {
                        text.push_str(s);
                    }
                }
            }
            Ok(Event::End(ref e)) => match e.name().as_ref() {
                b"text" => in_text = false,
                b"entry" => {
                    in_entry = false;
                    in_text = false;
                    let t = text.trim().to_string();
                    if !t.is_empty() {
                        for s in &systems {
                            machines.insert(s.clone(), t.clone());
                        }
                        for (l, n) in &items {
                            software.insert((l.clone(), n.clone()), t.clone());
                        }
                    }
                    systems.clear();
                    items.clear();
                    text.clear();
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    HistoryData { machines, software }
}

/// Parse scores3.htm (MARP top scores plain-text block inside <pre>).
pub fn parse_scores_html(text: &str) -> HashMap<String, String> {
    let mut map: HashMap<String, String> = HashMap::new();
    let mut cur: Option<String> = None;
    let mut buf: Vec<String> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        // block start: "           005 :   2385860 ; VERTEX-DAN           : 005"
        let bytes = line.as_bytes();
        let mut start = 0;
        while start < bytes.len() && (bytes[start] == b' ' || bytes[start] == b'\t') {
            start += 1;
        }
        let rest = &line[start..];
        let is_block_start = start > 0
            && start <= 12
            && !rest.starts_with(':')
            && !rest.starts_with('<')
            && rest.contains(" : ");
        if is_block_start {
            let name = rest.split_whitespace().next().unwrap_or("");
            let valid = !name.is_empty()
                && name.len() <= 20
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.');
            if valid {
                if let Some(prev) = cur.take() {
                    let b = buf.join("\n").trim().to_string();
                    if !b.is_empty() {
                        map.insert(prev, b);
                    }
                }
                buf.clear();
                cur = Some(name.to_string());
                buf.push(line.to_string());
                continue;
            }
        }
        if cur.is_some() {
            buf.push(line.to_string());
        }
    }
    if let Some(prev) = cur.take() {
        let b = buf.join("\n").trim().to_string();
        if !b.is_empty() {
            map.insert(prev, b);
        }
    }
    map
}

/// Parse mame_cn.lst: GBK lines "romset<TAB>name<TAB>description".
pub fn parse_cn_lst(text: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut it = line.split('\t');
        let name = match it.next() {
            Some(n) if !n.trim().is_empty() => n.trim(),
            _ => continue,
        };
        let c2 = it.next().unwrap_or("").trim();
        let c3 = it.next().unwrap_or("").trim();
        let loc = if !c3.is_empty() { c3 } else { c2 };
        if !loc.is_empty() {
            map.insert(name.to_string(), loc.to_string());
        }
    }
    map
}
