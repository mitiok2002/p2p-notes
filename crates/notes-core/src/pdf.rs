//! Pure-Rust PDF text-layer extractor (uncompressed and FlateDecode streams, ToUnicode CMaps,
//! UTF-16BE, WinAnsi/PDFDocEncoding fallback). Output is whitespace-normalized and capped at 512 KB.

use std::{
    collections::HashMap,
    io::Read,
};

use flate2::read::{DeflateDecoder, ZlibDecoder};

pub const MAX_PDF_TEXT_BYTES: usize = 512 * 1024;
const MAX_STREAM_DECOMPRESSED: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone)]
struct CMap {
    map: HashMap<u32, String>,
    code_bytes: u8,
}

impl CMap {
    fn new() -> Self {
        Self { map: HashMap::new(), code_bytes: 1 }
    }

    fn decode(&self, bytes: &[u8]) -> String {
        let mut out = String::new();
        if self.code_bytes == 2 && bytes.len() >= 2 {
            let mut i = 0;
            while i + 1 < bytes.len() {
                let code = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as u32;
                if let Some(s) = self.map.get(&code) {
                    out.push_str(s);
                } else if bytes[i] == 0 && bytes[i + 1] >= 0x20 {
                    out.push(winansi_char(bytes[i + 1]));
                }
                i += 2;
            }
            if i < bytes.len() {
                if let Some(s) = self.map.get(&(bytes[i] as u32)) {
                    out.push_str(s);
                }
            }
        } else {
            for &b in bytes {
                if let Some(s) = self.map.get(&(b as u32)) {
                    out.push_str(s);
                } else if b >= 0x20 || b == b'\t' || b == b'\n' || b == b'\r' {
                    out.push(winansi_char(b));
                }
            }
        }
        out
    }
}

/// Extracts normalized plain text from a PDF byte slice, capped at 512 KB.
pub fn extract_text(pdf: &[u8]) -> String {
    if pdf.is_empty() {
        return String::new();
    }

    let streams = collect_streams(pdf);
    if streams.is_empty() {
        return String::new();
    }

    let obj_refs = parse_object_headers(pdf);
    let mut cmaps_by_obj: HashMap<(u32, u16), CMap> = HashMap::new();
    let mut fallback_cmap = CMap::new();

    for s in &streams {
        if looks_like_cmap(&s.data) {
            let cm = parse_cmap(&s.data);
            if !cm.map.is_empty() {
                if cm.code_bytes == 2 {
                    fallback_cmap.code_bytes = 2;
                }
                for (k, v) in &cm.map {
                    fallback_cmap.map.entry(*k).or_insert_with(|| v.clone());
                }
                if let Some(obj_id) = s.obj_id {
                    cmaps_by_obj.insert(obj_id, cm);
                }
            }
        }
    }

    // Map Font object -> ToUnicode CMap object, and resource /Font name -> Font object.
    let mut font_obj_to_cmap: HashMap<(u32, u16), (u32, u16)> = HashMap::new();
    let mut font_name_to_cmap: HashMap<String, (u32, u16)> = HashMap::new();
    let mut page_fonts: HashMap<(u32, u16), HashMap<String, (u32, u16)>> = HashMap::new();

    for &(obj_id, dict_slice) in &obj_refs {
        if let Some(tu) = find_ref_after_key(dict_slice, b"/ToUnicode") {
            font_obj_to_cmap.insert(obj_id, tu);
        }
    }
    for &(obj_id, dict_slice) in &obj_refs {
        let mut names = HashMap::new();
        collect_font_dict_mappings(dict_slice, &font_obj_to_cmap, &mut names);
        if !names.is_empty() {
            for (name, cmap_id) in &names {
                font_name_to_cmap.entry(name.clone()).or_insert(*cmap_id);
            }
            page_fonts.insert(obj_id, names);
        }
    }

    // Order content streams by page /Contents if possible; otherwise use stream order.
    let stream_by_obj: HashMap<(u32, u16), usize> = streams
        .iter()
        .enumerate()
        .filter_map(|(idx, s)| s.obj_id.map(|id| (id, idx)))
        .collect();

    let ordered_indices = order_page_content_streams(&obj_refs, &stream_by_obj, &streams);

    let mut raw_text = String::new();
    for (stream_idx, page_obj_id) in ordered_indices {
        let s = &streams[stream_idx];
        if s.is_image || looks_like_cmap(&s.data) {
            continue;
        }
        let local_fonts = page_obj_id.and_then(|pid| page_fonts.get(&pid));
        extract_content_stream(
            &s.data,
            local_fonts,
            &font_name_to_cmap,
            &cmaps_by_obj,
            if fallback_cmap.map.is_empty() { None } else { Some(&fallback_cmap) },
            &mut raw_text,
        );
        if raw_text.len() >= MAX_PDF_TEXT_BYTES * 2 {
            break;
        }
    }

    normalize_and_cap(&raw_text, MAX_PDF_TEXT_BYTES)
}

struct StreamData {
    obj_id: Option<(u32, u16)>,
    is_image: bool,
    data: Vec<u8>,
}

fn collect_streams(pdf: &[u8]) -> Vec<StreamData> {
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(rel) = find_subslice(&pdf[pos..], b"stream") {
        let kw_pos = pos + rel;
        // Must be preceded by whitespace or '>' (end of dict) and followed by \r\n or \n.
        let prev_ok = kw_pos == 0
            || pdf[kw_pos - 1].is_ascii_whitespace()
            || pdf[kw_pos - 1] == b'>';
        let after = kw_pos + 6;
        let data_start = if after + 1 < pdf.len() && pdf[after] == b'\r' && pdf[after + 1] == b'\n' {
            Some(after + 2)
        } else if after < pdf.len() && pdf[after] == b'\n' {
            Some(after + 1)
        } else if after < pdf.len() && pdf[after] == b'\r' {
            Some(after + 1)
        } else {
            None
        };
        let Some(data_start) = data_start.filter(|_| prev_ok) else {
            pos = kw_pos + 6;
            continue;
        };

        let dict = preceding_dict(pdf, kw_pos);
        let obj_id = preceding_obj_id(pdf, kw_pos);

        // Determine end of stream: prefer /Length when valid, otherwise scan for endstream.
        let length_hint = dict.and_then(|d| find_int_after_key(d, b"/Length")).filter(|&n| n >= 0).map(|n| n as usize);
        let data_end = if let Some(len) = length_hint {
            let candidate = data_start.saturating_add(len);
            if candidate <= pdf.len() && check_endstream_near(pdf, candidate) {
                candidate
            } else {
                find_endstream(pdf, data_start).unwrap_or(data_start)
            }
        } else {
            find_endstream(pdf, data_start).unwrap_or(data_start)
        };

        let raw = &pdf[data_start..data_end];
        let is_image = dict.is_some_and(|d| contains_token(d, b"/Image"));
        let is_non_content = dict.is_some_and(|d| {
            contains_token(d, b"/XRef")
                || contains_token(d, b"/ObjStm")
                || contains_token(d, b"/Metadata")
                || contains_token(d, b"/XML")
                || contains_token(d, b"/Type1C")
                || contains_token(d, b"/CIDFontType0C")
                || contains_token(d, b"/OpenType")
                || contains_token(d, b"/EmbeddedFile")
                || contains_token(d, b"/Length1")
        });
        let is_flate = dict.is_some_and(|d| contains_token(d, b"/FlateDecode"));

        if !is_image && !is_non_content {
            let data = if is_flate {
                decompress_flate(raw)
            } else {
                Some(raw[..raw.len().min(MAX_STREAM_DECOMPRESSED)].to_vec())
            };
            if let Some(data) = data {
                out.push(StreamData { obj_id, is_image, data });
            }
        }
        pos = data_end.saturating_add(9);
        if pos >= pdf.len() {
            break;
        }
    }
    out
}

fn check_endstream_near(pdf: &[u8], idx: usize) -> bool {
    let mut i = idx;
    while i < pdf.len() && i < idx + 4 && pdf[i].is_ascii_whitespace() {
        i += 1;
    }
    pdf[i..].starts_with(b"endstream")
}

fn find_endstream(pdf: &[u8], start: usize) -> Option<usize> {
    let rel = find_subslice(&pdf[start..], b"endstream")?;
    let mut end = start + rel;
    if end > start && pdf[end - 1] == b'\n' {
        end -= 1;
        if end > start && pdf[end - 1] == b'\r' {
            end -= 1;
        }
    } else if end > start && pdf[end - 1] == b'\r' {
        end -= 1;
    }
    Some(end)
}

fn decompress_flate(raw: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut z = ZlibDecoder::new(raw).take(MAX_STREAM_DECOMPRESSED as u64);
    if z.read_to_end(&mut out).is_ok() && !out.is_empty() {
        return Some(out);
    }
    out.clear();
    let mut d = DeflateDecoder::new(raw).take(MAX_STREAM_DECOMPRESSED as u64);
    if d.read_to_end(&mut out).is_ok() && !out.is_empty() {
        return Some(out);
    }
    None
}

fn preceding_dict(pdf: &[u8], kw_pos: usize) -> Option<&[u8]> {
    let mut i = kw_pos;
    while i > 0 && pdf[i - 1].is_ascii_whitespace() {
        i -= 1;
    }
    if i < 2 || &pdf[i - 2..i] != b">>" {
        return None;
    }
    let end = i;
    let mut depth = 1usize;
    i -= 2;
    while i >= 2 {
        if &pdf[i - 2..i] == b">>" {
            depth += 1;
            i -= 2;
        } else if &pdf[i - 2..i] == b"<<" {
            depth -= 1;
            i -= 2;
            if depth == 0 {
                return Some(&pdf[i..end]);
            }
        } else {
            i -= 1;
        }
    }
    None
}

fn preceding_obj_id(pdf: &[u8], kw_pos: usize) -> Option<(u32, u16)> {
    let search_start = kw_pos.saturating_sub(4096);
    let window = &pdf[search_start..kw_pos];
    let rel = rfind_subslice(window, b"obj")?;
    let abs = search_start + rel;
    parse_obj_header_before(pdf, abs)
}

fn parse_obj_header_before(pdf: &[u8], obj_kw_pos: usize) -> Option<(u32, u16)> {
    let after = obj_kw_pos + 3;
    if after < pdf.len() && !pdf[after].is_ascii_whitespace() && pdf[after] != b'<' && pdf[after] != b'[' {
        return None;
    }
    let mut i = obj_kw_pos;
    while i > 0 && pdf[i - 1].is_ascii_whitespace() {
        i -= 1;
    }
    let gen_end = i;
    while i > 0 && pdf[i - 1].is_ascii_digit() {
        i -= 1;
    }
    if i == gen_end {
        return None;
    }
    let gen: u16 = std::str::from_utf8(&pdf[i..gen_end]).ok()?.parse().ok()?;
    while i > 0 && pdf[i - 1].is_ascii_whitespace() {
        i -= 1;
    }
    let num_end = i;
    while i > 0 && pdf[i - 1].is_ascii_digit() {
        i -= 1;
    }
    if i == num_end {
        return None;
    }
    if i > 0 && !pdf[i - 1].is_ascii_whitespace() {
        return None;
    }
    let num: u32 = std::str::from_utf8(&pdf[i..num_end]).ok()?.parse().ok()?;
    Some((num, gen))
}

fn parse_object_headers(pdf: &[u8]) -> Vec<((u32, u16), &[u8])> {
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(rel) = find_subslice(&pdf[pos..], b"obj") {
        let abs = pos + rel;
        if let Some(id) = parse_obj_header_before(pdf, abs) {
            let body_start = abs + 3;
            let window_end = (body_start + 16384).min(pdf.len());
            let body_end = find_subslice(&pdf[body_start..window_end], b"endobj")
                .map(|r| body_start + r)
                .unwrap_or(window_end);
            // Clip at stream keyword so we only inspect dictionary metadata.
            let dict_end = find_subslice(&pdf[body_start..body_end], b"stream")
                .map(|r| body_start + r)
                .unwrap_or(body_end);
            out.push((id, &pdf[body_start..dict_end]));
            pos = body_start;
        } else {
            pos = abs + 3;
        }
    }
    out
}

fn find_ref_after_key(slice: &[u8], key: &[u8]) -> Option<(u32, u16)> {
    let pos = find_token_pos(slice, key)?;
    let rest = &slice[pos + key.len()..];
    let mut it = split_ascii_tokens(rest);
    let num: u32 = it.next()?.parse().ok()?;
    let gen: u16 = it.next()?.parse().ok()?;
    let r = it.next()?;
    if r == "R" {
        Some((num, gen))
    } else {
        None
    }
}

fn find_int_after_key(slice: &[u8], key: &[u8]) -> Option<i64> {
    let pos = find_token_pos(slice, key)?;
    let rest = &slice[pos + key.len()..];
    let tok = split_ascii_tokens(rest).next()?;
    tok.parse().ok()
}

fn collect_font_dict_mappings(
    slice: &[u8],
    font_obj_to_cmap: &HashMap<(u32, u16), (u32, u16)>,
    out: &mut HashMap<String, (u32, u16)>,
) {
    let Some(pos) = find_token_pos(slice, b"/Font") else { return };
    let rest = skip_ws(&slice[pos + 5..]);
    if !rest.starts_with(b"<<") {
        return;
    }
    let Some(dict) = extract_balanced_dict(rest) else { return };
    let tokens: Vec<&str> = split_ascii_tokens(dict).collect();
    let mut i = 0;
    while i < tokens.len() {
        let t = tokens[i];
        if let Some(fname) = t.strip_prefix('/') {
            if i + 3 < tokens.len() && tokens[i + 3] == "R" {
                if let (Ok(num), Ok(gen)) = (tokens[i + 1].parse::<u32>(), tokens[i + 2].parse::<u16>()) {
                    if let Some(&cmap_id) = font_obj_to_cmap.get(&(num, gen)) {
                        out.insert(fname.to_string(), cmap_id);
                    }
                }
                i += 4;
                continue;
            }
        }
        i += 1;
    }
}

fn extract_balanced_dict(slice: &[u8]) -> Option<&[u8]> {
    if !slice.starts_with(b"<<") {
        return None;
    }
    let mut depth = 0usize;
    let mut i = 0;
    while i + 1 < slice.len() {
        if &slice[i..i + 2] == b"<<" {
            depth += 1;
            i += 2;
        } else if &slice[i..i + 2] == b">>" {
            depth -= 1;
            i += 2;
            if depth == 0 {
                return Some(&slice[2..i - 2]);
            }
        } else {
            i += 1;
        }
    }
    None
}

fn order_page_content_streams(
    obj_refs: &[((u32, u16), &[u8])],
    stream_by_obj: &HashMap<(u32, u16), usize>,
    streams: &[StreamData],
) -> Vec<(usize, Option<(u32, u16)>)> {
    let mut ordered = Vec::new();
    let mut seen = vec![false; streams.len()];
    for &(page_id, slice) in obj_refs {
        if !contains_token(slice, b"/Page") || contains_token(slice, b"/Pages") {
            continue;
        }
        if let Some(pos) = find_token_pos(slice, b"/Contents") {
            let rest = skip_ws(&slice[pos + 9..]);
            let refs = parse_refs_value(rest);
            for r in refs {
                if let Some(&idx) = stream_by_obj.get(&r) {
                    if !seen[idx] {
                        seen[idx] = true;
                        ordered.push((idx, Some(page_id)));
                    }
                }
            }
        }
    }
    for (idx, _) in streams.iter().enumerate() {
        if !seen[idx] {
            ordered.push((idx, None));
        }
    }
    ordered
}

fn parse_refs_value(slice: &[u8]) -> Vec<(u32, u16)> {
    let mut out = Vec::new();
    if slice.starts_with(b"[") {
        if let Some(end) = slice.iter().position(|&b| b == b']') {
            let toks: Vec<&str> = split_ascii_tokens(&slice[1..end]).collect();
            let mut i = 0;
            while i + 2 < toks.len() {
                if toks[i + 2] == "R" {
                    if let (Ok(n), Ok(g)) = (toks[i].parse::<u32>(), toks[i + 1].parse::<u16>()) {
                        out.push((n, g));
                        i += 3;
                        continue;
                    }
                }
                i += 1;
            }
        }
    } else {
        let mut it = split_ascii_tokens(slice);
        if let (Some(n), Some(g), Some("R")) = (it.next(), it.next(), it.next()) {
            if let (Ok(n), Ok(g)) = (n.parse::<u32>(), g.parse::<u16>()) {
                out.push((n, g));
            }
        }
    }
    out
}

fn looks_like_cmap(data: &[u8]) -> bool {
    find_subslice(data, b"begincmap").is_some()
        || find_subslice(data, b"beginbfchar").is_some()
        || find_subslice(data, b"beginbfrange").is_some()
}

fn parse_cmap(data: &[u8]) -> CMap {
    let text = String::from_utf8_lossy(data);
    let mut cmap = CMap::new();

    // Check codespacerange for 2-byte vs 1-byte source codes.
    let mut rest = text.as_ref();
    while let Some(start) = rest.find("begincodespacerange") {
        let after = &rest[start + "begincodespacerange".len()..];
        let Some(end) = after.find("endcodespacerange") else { break };
        for hex in iter_hex_tokens(&after[..end]) {
            if hex.len() > 2 {
                cmap.code_bytes = 2;
            }
        }
        rest = &after[end..];
    }

    // Parse beginbfchar ... endbfchar
    let mut rest = text.as_ref();
    while let Some(start) = rest.find("beginbfchar") {
        let after = &rest[start + "beginbfchar".len()..];
        let Some(end) = after.find("endbfchar") else { break };
        let hexes: Vec<&str> = iter_hex_tokens(&after[..end]).collect();
        for pair in hexes.chunks_exact(2) {
            if pair[0].len() > 2 {
                cmap.code_bytes = 2;
            }
            if let Ok(code) = u32::from_str_radix(pair[0], 16) {
                let decoded = decode_utf16be_hex(pair[1]);
                if !decoded.is_empty() {
                    cmap.map.insert(code, decoded);
                }
            }
        }
        rest = &after[end..];
    }

    // Parse beginbfrange ... endbfrange
    let mut rest = text.as_ref();
    while let Some(start) = rest.find("beginbfrange") {
        let after = &rest[start + "beginbfrange".len()..];
        let Some(end) = after.find("endbfrange") else { break };
        parse_bfrange_section(&after[..end], &mut cmap);
        rest = &after[end..];
    }

    cmap
}

fn parse_bfrange_section(sec: &str, cmap: &mut CMap) {
    let bytes = sec.as_bytes();
    let mut i = 0;
    let mut pending_hex: Vec<&str> = Vec::new();
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some(end) = bytes[i + 1..].iter().position(|&b| b == b'>') {
                let hex = &sec[i + 1..i + 1 + end];
                pending_hex.push(hex);
                if pending_hex.len() == 3 {
                    let s_hex = pending_hex[0];
                    let e_hex = pending_hex[1];
                    let d_hex = pending_hex[2];
                    pending_hex.clear();
                    if s_hex.len() > 2 || e_hex.len() > 2 {
                        cmap.code_bytes = 2;
                    }
                    if let (Ok(start), Ok(end)) = (u32::from_str_radix(s_hex, 16), u32::from_str_radix(e_hex, 16)) {
                        let units = decode_utf16be_hex_units(d_hex);
                        if !units.is_empty() && end >= start {
                            let limit = end.min(start.saturating_add(65535));
                            for code in start..=limit {
                                let mut u = units.clone();
                                let last = u.last_mut().unwrap();
                                *last = last.wrapping_add((code - start) as u16);
                                cmap.map.insert(code, String::from_utf16_lossy(&u));
                            }
                        }
                    }
                }
                i += end + 2;
                continue;
            }
        } else if bytes[i] == b'[' && pending_hex.len() == 2 {
            let s_hex = pending_hex[0];
            let e_hex = pending_hex[1];
            pending_hex.clear();
            if s_hex.len() > 2 || e_hex.len() > 2 {
                cmap.code_bytes = 2;
            }
            if let Some(end) = bytes[i + 1..].iter().position(|&b| b == b']') {
                let inner = &sec[i + 1..i + 1 + end];
                if let (Ok(start), Ok(end_code)) = (u32::from_str_radix(s_hex, 16), u32::from_str_radix(e_hex, 16)) {
                    for (offset, dst) in iter_hex_tokens(inner).enumerate() {
                        let code = start + offset as u32;
                        if code > end_code {
                            break;
                        }
                        let decoded = decode_utf16be_hex(dst);
                        if !decoded.is_empty() {
                            cmap.map.insert(code, decoded);
                        }
                    }
                }
                i += end + 2;
                continue;
            }
        }
        i += 1;
    }
}

fn iter_hex_tokens(s: &str) -> impl Iterator<Item = &str> {
    let bytes = s.as_bytes();
    let mut i = 0;
    std::iter::from_fn(move || {
        while i < bytes.len() {
            if bytes[i] == b'<' {
                if let Some(end) = bytes[i + 1..].iter().position(|&b| b == b'>') {
                    let inner = s[i + 1..i + 1 + end].trim();
                    i += end + 2;
                    return Some(inner);
                }
            }
            i += 1;
        }
        None
    })
}

fn decode_utf16be_hex_units(hex: &str) -> Vec<u16> {
    let clean: String = hex.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if clean.is_empty() {
        return Vec::new();
    }
    if clean.len() <= 2 {
        return u16::from_str_radix(&clean, 16).map(|v| vec![v]).unwrap_or_default();
    }
    let bytes: Vec<u8> = clean
        .as_bytes()
        .chunks_exact(2)
        .filter_map(|c| std::str::from_utf8(c).ok().and_then(|s| u8::from_str_radix(s, 16).ok()))
        .collect();
    bytes.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect()
}

fn decode_utf16be_hex(hex: &str) -> String {
    let units = decode_utf16be_hex_units(hex);
    String::from_utf16_lossy(&units)
}

#[derive(Debug, Clone)]
enum PdfTok {
    Str(Vec<u8>),
    Array(Vec<PdfTok>),
    Name(String),
    Num(f64),
    Op(String),
}

fn extract_content_stream(
    data: &[u8],
    local_fonts: Option<&HashMap<String, (u32, u16)>>,
    global_fonts: &HashMap<String, (u32, u16)>,
    cmaps: &HashMap<(u32, u16), CMap>,
    fallback_cmap: Option<&CMap>,
    out: &mut String,
) {
    let mut in_text = false;
    let mut stack: Vec<PdfTok> = Vec::new();
    let mut cur_font: Option<String> = None;
    let mut last_tm_y: Option<f64> = None;

    let mut i = 0;
    while i < data.len() {
        let Some((tok, next_i)) = next_token(data, i) else { break };
        i = if next_i > i { next_i } else { i + 1 };
        match tok {
            PdfTok::Op(ref op) if op == "BT" => {
                in_text = true;
                stack.clear();
            }
            PdfTok::Op(ref op) if op == "ET" => {
                in_text = false;
                stack.clear();
                push_space(out);
            }
            PdfTok::Op(ref op) if in_text => {
                match op.as_str() {
                    "Tf" => {
                        if stack.len() >= 2 {
                            if let PdfTok::Name(n) = &stack[stack.len() - 2] {
                                cur_font = Some(n.clone());
                            }
                        }
                        stack.clear();
                    }
                    "Tj" => {
                        if let Some(PdfTok::Str(bytes)) = stack.last() {
                            let cmap = resolve_cmap(cur_font.as_deref(), local_fonts, global_fonts, cmaps, fallback_cmap);
                            out.push_str(&decode_pdf_bytes(bytes, cmap));
                        }
                        stack.clear();
                    }
                    "TJ" => {
                        if let Some(PdfTok::Array(items)) = stack.last() {
                            let cmap = resolve_cmap(cur_font.as_deref(), local_fonts, global_fonts, cmaps, fallback_cmap);
                            for item in items {
                                match item {
                                    PdfTok::Str(bytes) => out.push_str(&decode_pdf_bytes(bytes, cmap)),
                                    PdfTok::Num(n) if *n < -120.0 => push_space(out),
                                    _ => {}
                                }
                            }
                        }
                        stack.clear();
                    }
                    "'" => {
                        push_space(out);
                        if let Some(PdfTok::Str(bytes)) = stack.last() {
                            let cmap = resolve_cmap(cur_font.as_deref(), local_fonts, global_fonts, cmaps, fallback_cmap);
                            out.push_str(&decode_pdf_bytes(bytes, cmap));
                        }
                        stack.clear();
                    }
                    "\"" => {
                        push_space(out);
                        if let Some(PdfTok::Str(bytes)) = stack.last() {
                            let cmap = resolve_cmap(cur_font.as_deref(), local_fonts, global_fonts, cmaps, fallback_cmap);
                            out.push_str(&decode_pdf_bytes(bytes, cmap));
                        }
                        stack.clear();
                    }
                    "T*" => {
                        push_space(out);
                        stack.clear();
                    }
                    "Td" | "TD" => {
                        if stack.len() >= 2 {
                            if let (PdfTok::Num(tx), PdfTok::Num(ty)) = (&stack[stack.len() - 2], &stack[stack.len() - 1]) {
                                if ty.abs() > 0.01 || tx.abs() > 2.0 {
                                    push_space(out);
                                }
                            }
                        }
                        stack.clear();
                    }
                    "Tm" => {
                        if stack.len() >= 6 {
                            if let PdfTok::Num(ty) = stack[stack.len() - 1] {
                                if last_tm_y.is_some_and(|prev| (prev - ty).abs() > 0.5) {
                                    push_space(out);
                                }
                                last_tm_y = Some(ty);
                            }
                        }
                        stack.clear();
                    }
                    _ => {
                        stack.clear();
                    }
                }
                if out.len() >= MAX_PDF_TEXT_BYTES * 2 {
                    break;
                }
            }
            other if in_text => {
                if stack.len() > 32 {
                    stack.drain(..16);
                }
                stack.push(other);
            }
            _ => {}
        }
    }
}

fn resolve_cmap<'a>(
    font_name: Option<&str>,
    local_fonts: Option<&HashMap<String, (u32, u16)>>,
    global_fonts: &HashMap<String, (u32, u16)>,
    cmaps: &'a HashMap<(u32, u16), CMap>,
    fallback: Option<&'a CMap>,
) -> Option<&'a CMap> {
    if let Some(name) = font_name {
        if let Some(cmap_id) = local_fonts.and_then(|m| m.get(name)).or_else(|| global_fonts.get(name)) {
            if let Some(cm) = cmaps.get(cmap_id) {
                return Some(cm);
            }
        }
        return None;
    }
    if global_fonts.is_empty() {
        fallback
    } else {
        None
    }
}

fn decode_pdf_bytes(bytes: &[u8], cmap: Option<&CMap>) -> String {
    if let Some(cm) = cmap {
        return cm.decode(bytes);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) && bytes.len() >= 2 {
        let units: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&units);
    }
    bytes
        .iter()
        .filter(|&&b| b >= 0x20 || b == b'\t' || b == b'\n' || b == b'\r')
        .map(|&b| winansi_char(b))
        .collect()
}

const MAX_ARRAY_DEPTH: usize = 8;
const MAX_ARRAY_ITEMS: usize = 4096;

fn next_token(data: &[u8], i: usize) -> Option<(PdfTok, usize)> {
    next_token_depth(data, i, 0)
}

fn next_token_depth(data: &[u8], mut i: usize, depth: usize) -> Option<(PdfTok, usize)> {
    while i < data.len() {
        let b = data[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b'%' {
            while i < data.len() && data[i] != b'\n' && data[i] != b'\r' {
                i += 1;
            }
            continue;
        }
        break;
    }
    if i >= data.len() {
        return None;
    }
    match data[i] {
        b'(' => {
            let (bytes, next) = parse_literal_string(data, i + 1);
            Some((PdfTok::Str(bytes), next.max(i + 1)))
        }
        b')' => Some((PdfTok::Op(")".into()), i + 1)),
        b'{' => Some((PdfTok::Op("{".into()), i + 1)),
        b'}' => Some((PdfTok::Op("}".into()), i + 1)),
        b'<' => {
            if i + 1 < data.len() && data[i + 1] == b'<' {
                // Dictionary open `<<`
                Some((PdfTok::Op("<<".into()), i + 2))
            } else {
                let (bytes, next) = parse_hex_string(data, i + 1);
                Some((PdfTok::Str(bytes), next.max(i + 1)))
            }
        }
        b'>' => {
            if i + 1 < data.len() && data[i + 1] == b'>' {
                Some((PdfTok::Op(">>".into()), i + 2))
            } else {
                Some((PdfTok::Op(">".into()), i + 1))
            }
        }
        b'[' => {
            if depth >= MAX_ARRAY_DEPTH {
                return Some((PdfTok::Op("[".into()), i + 1));
            }
            let mut items = Vec::new();
            i += 1;
            while i < data.len() && items.len() < MAX_ARRAY_ITEMS {
                while i < data.len() {
                    if data[i].is_ascii_whitespace() {
                        i += 1;
                    } else if data[i] == b'%' {
                        while i < data.len() && data[i] != b'\n' && data[i] != b'\r' {
                            i += 1;
                        }
                    } else {
                        break;
                    }
                }
                if i >= data.len() || data[i] == b']' {
                    if i < data.len() {
                        i += 1;
                    }
                    break;
                }
                let Some((t, next)) = next_token_depth(data, i, depth + 1) else { break };
                if next <= i {
                    i += 1;
                    break;
                }
                i = next;
                items.push(t);
            }
            Some((PdfTok::Array(items), i))
        }
        b']' => Some((PdfTok::Op("]".into()), i + 1)),
        b'/' => {
            i += 1;
            let start = i;
            while i < data.len() && !is_pdf_delim_or_ws(data[i]) {
                i += 1;
            }
            let name = String::from_utf8_lossy(&data[start..i]).into_owned();
            Some((PdfTok::Name(name), i))
        }
        _ => {
            let start = i;
            while i < data.len() && !is_pdf_delim_or_ws(data[i]) {
                i += 1;
            }
            if i == start {
                return Some((PdfTok::Op(String::new()), i + 1));
            }
            let s = std::str::from_utf8(&data[start..i]).unwrap_or("");
            if let Ok(n) = s.parse::<f64>() {
                Some((PdfTok::Num(n), i))
            } else {
                Some((PdfTok::Op(s.to_string()), i))
            }
        }
    }
}

fn parse_literal_string(data: &[u8], mut i: usize) -> (Vec<u8>, usize) {
    let mut out = Vec::new();
    let mut depth = 1usize;
    while i < data.len() {
        let b = data[i];
        if b == b'\\' {
            i += 1;
            if i >= data.len() {
                break;
            }
            match data[i] {
                b'n' => out.push(b'\n'),
                b'r' => out.push(b'\r'),
                b't' => out.push(b'\t'),
                b'b' => out.push(0x08),
                b'f' => out.push(0x0C),
                b'(' | b')' | b'\\' => out.push(data[i]),
                b'\r' => {
                    if i + 1 < data.len() && data[i + 1] == b'\n' {
                        i += 1;
                    }
                }
                b'\n' => {}
                c if (b'0'..=b'7').contains(&c) => {
                    let mut val = (c - b'0') as u16;
                    for _ in 0..2 {
                        if i + 1 < data.len() && (b'0'..=b'7').contains(&data[i + 1]) {
                            i += 1;
                            val = val * 8 + (data[i] - b'0') as u16;
                        } else {
                            break;
                        }
                    }
                    out.push((val & 0xFF) as u8);
                }
                other => out.push(other),
            }
            i += 1;
        } else if b == b'(' {
            depth += 1;
            out.push(b'(');
            i += 1;
        } else if b == b')' {
            depth -= 1;
            i += 1;
            if depth == 0 {
                break;
            }
            out.push(b')');
        } else {
            out.push(b);
            i += 1;
        }
    }
    (out, i)
}

fn parse_hex_string(data: &[u8], mut i: usize) -> (Vec<u8>, usize) {
    let mut nibbles: Vec<u8> = Vec::new();
    while i < data.len() {
        let b = data[i];
        i += 1;
        if b == b'>' {
            break;
        }
        if let Some(v) = hex_val(b) {
            nibbles.push(v);
        }
    }
    let mut out = Vec::with_capacity((nibbles.len() + 1) / 2);
    let mut idx = 0;
    while idx < nibbles.len() {
        let hi = nibbles[idx];
        let lo = if idx + 1 < nibbles.len() { nibbles[idx + 1] } else { 0 };
        out.push((hi << 4) | lo);
        idx += 2;
    }
    (out, i)
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn is_pdf_delim_or_ws(b: u8) -> bool {
    b.is_ascii_whitespace() || matches!(b, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
}

fn push_space(out: &mut String) {
    if !out.is_empty() && !out.ends_with(char::is_whitespace) {
        out.push(' ');
    }
}

fn winansi_char(b: u8) -> char {
    match b {
        0x80 => '\u{20AC}',
        0x82 => '\u{201A}',
        0x83 => '\u{0192}',
        0x84 => '\u{201E}',
        0x85 => '\u{2026}',
        0x86 => '\u{2020}',
        0x87 => '\u{2021}',
        0x88 => '\u{02C6}',
        0x89 => '\u{2030}',
        0x8A => '\u{0160}',
        0x8B => '\u{2039}',
        0x8C => '\u{0152}',
        0x8E => '\u{017D}',
        0x91 => '\u{2018}',
        0x92 => '\u{2019}',
        0x93 => '\u{201C}',
        0x94 => '\u{201D}',
        0x95 => '\u{2022}',
        0x96 => '\u{2013}',
        0x97 => '\u{2014}',
        0x98 => '\u{02DC}',
        0x99 => '\u{2122}',
        0x9A => '\u{0161}',
        0x9B => '\u{203A}',
        0x9C => '\u{0153}',
        0x9E => '\u{017E}',
        0x9F => '\u{0178}',
        other => other as char,
    }
}

fn normalize_and_cap(raw: &str, max_bytes: usize) -> String {
    let mut out = String::new();
    for word in raw.split_whitespace() {
        let add_len = if out.is_empty() { word.len() } else { word.len() + 1 };
        if out.len() + add_len > max_bytes {
            let mut rem = max_bytes.saturating_sub(out.len());
            if !out.is_empty() {
                if rem <= 1 {
                    break;
                }
                out.push(' ');
                rem -= 1;
            }
            let mut end = rem.min(word.len());
            while end > 0 && !word.is_char_boundary(end) {
                end -= 1;
            }
            out.push_str(&word[..end]);
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn rfind_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).rposition(|w| w == needle)
}

fn find_token_pos(haystack: &[u8], token: &[u8]) -> Option<usize> {
    let mut pos = 0;
    while let Some(rel) = find_subslice(&haystack[pos..], token) {
        let abs = pos + rel;
        let after = abs + token.len();
        let end_ok = after >= haystack.len() || is_pdf_delim_or_ws(haystack[after]);
        if end_ok {
            return Some(abs);
        }
        pos = abs + 1;
    }
    None
}

fn contains_token(haystack: &[u8], token: &[u8]) -> bool {
    find_token_pos(haystack, token).is_some()
}

fn skip_ws(mut s: &[u8]) -> &[u8] {
    while let Some((&b, rest)) = s.split_first() {
        if b.is_ascii_whitespace() {
            s = rest;
        } else {
            break;
        }
    }
    s
}

fn split_ascii_tokens(s: &[u8]) -> impl Iterator<Item = &str> {
    let mut i = 0;
    std::iter::from_fn(move || {
        while i < s.len() && (s[i].is_ascii_whitespace() || matches!(s[i], b'<' | b'>' | b'[' | b']')) {
            i += 1;
        }
        if i >= s.len() {
            return None;
        }
        let start = i;
        while i < s.len() && !s[i].is_ascii_whitespace() && !matches!(s[i], b'<' | b'>' | b'[' | b']') {
            i += 1;
        }
        std::str::from_utf8(&s[start..i]).ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::ZlibEncoder, Compression};
    use std::io::Write;

    fn deflate(s: &[u8]) -> Vec<u8> {
        let mut e = ZlibEncoder::new(Vec::new(), Compression::default());
        e.write_all(s).unwrap();
        e.finish().unwrap()
    }

    #[test]
    fn extracts_uncompressed_and_flate_and_tounicode() {
        let cmap = b"/CIDInit /ProcSet findresource begin\n\
            1 begincodespacerange <0001> <FFFF> endcodespacerange\n\
            2 beginbfchar\n<0001> <041F>\n<0002> <0440>\nendbfchar\n\
            1 beginbfrange\n<0003> <0004> <0438>\nendbfrange\n\
            endcmap";
        let cmap_z = deflate(cmap);
        let content = b"BT /F1 12 Tf <0001000200030004> Tj /F2 12 Tf [(Hello) -200 (World)] TJ ET";
        let content_z = deflate(content);

        let mut pdf = Vec::new();
        pdf.extend_from_slice(b"%PDF-1.4\n");
        pdf.extend_from_slice(b"1 0 obj << /Type /Font /ToUnicode 2 0 R >> endobj\n");
        pdf.extend_from_slice(format!("2 0 obj << /Length {} /Filter /FlateDecode >> stream\n", cmap_z.len()).as_bytes());
        pdf.extend_from_slice(&cmap_z);
        pdf.extend_from_slice(b"\nendstream endobj\n");
        pdf.extend_from_slice(b"3 0 obj << /Type /Page /Resources << /Font << /F1 1 0 R >> >> /Contents 4 0 R >> endobj\n");
        pdf.extend_from_slice(format!("4 0 obj << /Length {} /Filter /FlateDecode >> stream\n", content_z.len()).as_bytes());
        pdf.extend_from_slice(&content_z);
        pdf.extend_from_slice(b"\nendstream endobj\n");

        let extracted = extract_text(&pdf);
        assert!(extracted.contains("При"), "got: {extracted}");
        assert!(extracted.contains("Hello World"), "got: {extracted}");
    }

    #[test]
    fn extracts_uncompressed_literals_octal_and_utf16be() {
        let pdf = b"%PDF-1.4\n\
            1 0 obj << /Length 999 >> stream\n\
            BT\n\
            (Invoice \\043 42 \\(paid\\)) Tj\n\
            T*\n\
            <FEFF0414043E0433043E0432043E0440> Tj\n\
            ET\n\
            endstream endobj\n";
        let extracted = extract_text(pdf);
        assert_eq!(extracted, "Invoice # 42 (paid) Договор");
    }

    #[test]
    fn skips_image_streams_and_caps_512kb() {
        let img = vec![b'B', b'T', b' ', b'(', b'X', b')', b' ', b'T', b'j', b' ', b'E', b'T'];
        let big = format!("BT ({}) Tj ET", "a".repeat(600 * 1024));
        let mut pdf = Vec::new();
        pdf.extend_from_slice(b"%PDF-1.4\n1 0 obj << /Subtype /Image /Length 12 >> stream\n");
        pdf.extend_from_slice(&img);
        pdf.extend_from_slice(b"\nendstream endobj\n2 0 obj << /Length 999999 >> stream\n");
        pdf.extend_from_slice(big.as_bytes());
        pdf.extend_from_slice(b"\nendstream endobj\n");
        let extracted = extract_text(&pdf);
        assert_eq!(extracted.len(), MAX_PDF_TEXT_BYTES);
        assert!(!extracted.contains('X'));
    }

    #[test]
    fn handles_unmatched_delimiters_and_deep_brackets_without_hanging() {
        let mut pdf = Vec::new();
        pdf.extend_from_slice(b"%PDF-1.4\n");
        pdf.extend_from_slice(b"1 0 obj << /Length1 12 /Length 12 >> stream\n{ } ) [ BT (NO) Tj ET\nendstream endobj\n");
        pdf.extend_from_slice(
            b"2 0 obj << /Length 999 >> stream\n\
            ) { } [[[[[[[[[[[[ (ignored) ] ] ] ] ] ] ] ] ] ] ] ] BT (OK) Tj ET\n\
            endstream endobj\n",
        );
        let extracted = extract_text(&pdf);
        assert_eq!(extracted, "OK");
    }
}
