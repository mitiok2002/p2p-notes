use std::{
    collections::HashSet,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

pub const RULES_SCHEMA_VERSION: u32 = 2;

fn default_true() -> bool {
    true
}

fn default_version() -> u32 {
    RULES_SCHEMA_VERSION
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppendMode {
    #[default]
    AlwaysNew,
    AppendMatching,
    AppendLast,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleAction {
    Checklist,
    Tasks,
    Note,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceRule {
    pub id: String,
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub builtin: bool,
    #[serde(default)]
    pub triggers: Vec<String>,
    pub action: RuleAction,
    #[serde(default)]
    pub append_mode: AppendMode,
    #[serde(default)]
    pub default_title: Option<String>,
    #[serde(default)]
    pub target_folder: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub keep_raw: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceRulesConfig {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub clean_fillers: bool,
    #[serde(default = "default_true")]
    pub convert_numbers: bool,
    #[serde(default)]
    pub keep_raw_transcript: bool,
    #[serde(default)]
    pub rules: Vec<VoiceRule>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedTaskItem {
    pub text: String,
    pub due: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceRuleResult {
    pub rule_id: Option<String>,
    pub rule_name: Option<String>,
    pub action: Option<RuleAction>,
    pub append_mode: AppendMode,
    pub title: Option<String>,
    pub paragraphs: Vec<String>,
    pub items: Vec<ParsedTaskItem>,
    pub target_folder: Option<String>,
    pub tags: Vec<String>,
    pub raw_text: String,
    pub cleaned_text: String,
    pub keep_raw: bool,
}

pub fn default_rules_config() -> VoiceRulesConfig {
    VoiceRulesConfig {
        version: RULES_SCHEMA_VERSION,
        enabled: true,
        clean_fillers: true,
        convert_numbers: true,
        keep_raw_transcript: false,
        rules: vec![
            VoiceRule {
                id: "shopping".into(),
                name: "Список покупок".into(),
                enabled: true,
                builtin: true,
                triggers: vec![
                    "список покупок".into(),
                    "в список покупок".into(),
                    "купить".into(),
                    "покупки".into(),
                    "shopping list".into(),
                    "groceries".into(),
                    "buy".into(),
                ],
                action: RuleAction::Checklist,
                append_mode: AppendMode::AppendMatching,
                default_title: Some("Список покупок".into()),
                target_folder: None,
                tags: vec!["покупки".into()],
                keep_raw: false,
            },
            VoiceRule {
                id: "continue_list".into(),
                name: "Продолжить список".into(),
                enabled: true,
                builtin: true,
                triggers: vec![
                    "продолжить список".into(),
                    "продолжи список".into(),
                    "дополнить список".into(),
                    "дополни список".into(),
                    "добавить в список".into(),
                    "добавь в список".into(),
                    "ещё в список".into(),
                    "еще в список".into(),
                    "continue list".into(),
                    "add to list".into(),
                    "append to list".into(),
                ],
                action: RuleAction::Checklist,
                append_mode: AppendMode::AppendLast,
                default_title: None,
                target_folder: None,
                tags: vec![],
                keep_raw: false,
            },
            VoiceRule {
                id: "tasks".into(),
                name: "Задачи".into(),
                enabled: true,
                builtin: true,
                triggers: vec![
                    "задача".into(),
                    "задачи".into(),
                    "напомни".into(),
                    "напомнить".into(),
                    "нужно".into(),
                    "надо".into(),
                    "todo".into(),
                    "task".into(),
                    "remind me".into(),
                    "remind".into(),
                ],
                action: RuleAction::Tasks,
                append_mode: AppendMode::AlwaysNew,
                default_title: None,
                target_folder: None,
                tags: vec!["задачи".into()],
                keep_raw: false,
            },
            VoiceRule {
                id: "idea".into(),
                name: "Идея".into(),
                enabled: true,
                builtin: true,
                triggers: vec![
                    "идея".into(),
                    "новая идея".into(),
                    "мысль".into(),
                    "idea".into(),
                ],
                action: RuleAction::Note,
                append_mode: AppendMode::AlwaysNew,
                default_title: None,
                target_folder: None,
                tags: vec!["идея".into()],
                keep_raw: false,
            },
            VoiceRule {
                id: "work".into(),
                name: "Работа".into(),
                enabled: true,
                builtin: true,
                triggers: vec![
                    "работа".into(),
                    "по работе".into(),
                    "рабочая заметка".into(),
                    "work".into(),
                ],
                action: RuleAction::Note,
                append_mode: AppendMode::AlwaysNew,
                default_title: None,
                target_folder: None,
                tags: vec!["работа".into()],
                keep_raw: false,
            },
        ],
    }
}

fn normalize_tag(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_start_matches('#').trim();
    if trimmed.is_empty() {
        return None;
    }
    let lowered = trimmed.to_lowercase();
    let normalized = lowered
        .split_whitespace()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if normalized.is_empty() {
        None
    } else {
        Some(normalized)
    }
}

fn trim_non_empty(s: Option<String>) -> Option<String> {
    s.and_then(|v| {
        let trimmed = v.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    })
}

fn slugify_rule_id(name: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if (ch == '-' || ch == '_' || ch.is_whitespace()) && !slug.is_empty() && !prev_dash
        {
            slug.push('-');
            prev_dash = true;
        }
    }
    slug.trim_matches('-').to_string()
}

pub fn sanitize_rules_config(mut cfg: VoiceRulesConfig) -> VoiceRulesConfig {
    cfg.version = RULES_SCHEMA_VERSION;
    let mut used_ids: HashSet<String> = HashSet::new();
    let mut custom_seq = 1usize;
    let mut sanitized_rules = Vec::with_capacity(cfg.rules.len());

    for mut rule in cfg.rules {
        let trimmed_name = rule.name.trim().to_string();

        let mut seen_triggers = HashSet::new();
        let mut triggers = Vec::with_capacity(rule.triggers.len());
        for trig in rule.triggers {
            let normalized = trig
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if normalized.is_empty() {
                continue;
            }
            let key = normalized.to_lowercase();
            if seen_triggers.insert(key) {
                triggers.push(normalized);
            }
        }

        if trimmed_name.is_empty() && triggers.is_empty() {
            continue;
        }

        rule.name = if trimmed_name.is_empty() {
            "Правило".to_string()
        } else {
            trimmed_name
        };
        rule.triggers = triggers;

        let mut seen_tags = HashSet::new();
        let mut tags = Vec::with_capacity(rule.tags.len());
        for tag in rule.tags {
            if let Some(norm) = normalize_tag(&tag) {
                if seen_tags.insert(norm.clone()) {
                    tags.push(norm);
                }
            }
        }
        rule.tags = tags;
        rule.default_title = trim_non_empty(rule.default_title);
        rule.target_folder = trim_non_empty(rule.target_folder);

        let base_id = {
            let trimmed = rule.id.trim();
            if !trimmed.is_empty() {
                trimmed.to_string()
            } else {
                let slug = slugify_rule_id(&rule.name);
                if !slug.is_empty() && !used_ids.contains(&slug) {
                    slug
                } else {
                    loop {
                        let candidate = format!("custom-{custom_seq}");
                        custom_seq += 1;
                        if !used_ids.contains(&candidate) {
                            break candidate;
                        }
                    }
                }
            }
        };

        let final_id = if used_ids.insert(base_id.clone()) {
            base_id
        } else {
            let mut n = 2usize;
            loop {
                let candidate = format!("{base_id}-{n}");
                n += 1;
                if used_ids.insert(candidate.clone()) {
                    break candidate;
                }
            }
        };
        rule.id = final_id;
        sanitized_rules.push(rule);
    }

    cfg.rules = sanitized_rules;
    cfg
}

pub fn load_rules(path: &Path) -> VoiceRulesConfig {
    let Ok(raw) = fs::read_to_string(path) else {
        return default_rules_config();
    };
    match serde_json::from_str::<VoiceRulesConfig>(&raw) {
        Ok(mut cfg) => {
            if cfg.version < RULES_SCHEMA_VERSION {
                for rule in &mut cfg.rules {
                    if rule.id == "shopping"
                        && rule.builtin
                        && rule.append_mode == AppendMode::AlwaysNew
                    {
                        rule.append_mode = AppendMode::AppendMatching;
                    }
                }
                if !cfg.rules.iter().any(|r| r.id == "continue_list") {
                    if let Some(continue_rule) = default_rules_config()
                        .rules
                        .into_iter()
                        .find(|r| r.id == "continue_list")
                    {
                        let insert_idx = cfg
                            .rules
                            .iter()
                            .position(|r| r.id == "shopping")
                            .map(|idx| idx + 1)
                            .unwrap_or(0);
                        cfg.rules.insert(insert_idx, continue_rule);
                    }
                }
            }
            sanitize_rules_config(cfg)
        }
        Err(_) => default_rules_config(),
    }
}

pub fn save_rules(path: &Path, config: &VoiceRulesConfig) -> Result<VoiceRulesConfig> {
    let sanitized = sanitize_rules_config(config.clone());
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).with_context(|| {
                format!("Failed to create rules directory {}", parent.display())
            })?;
        }
    }
    let json = serde_json::to_vec_pretty(&sanitized)
        .context("Failed to serialize voice rules config")?;
    let mut part_os: OsString = path.as_os_str().to_os_string();
    part_os.push(".part");
    let part_path = PathBuf::from(part_os);
    fs::write(&part_path, &json)
        .with_context(|| format!("Failed to write temporary rules file {}", part_path.display()))?;
    fs::rename(&part_path, path)
        .with_context(|| format!("Failed to save rules file {}", path.display()))?;
    Ok(sanitized)
}

pub fn reset_rules(path: &Path) -> Result<VoiceRulesConfig> {
    let defaults = default_rules_config();
    save_rules(path, &defaults)
}

// --------------------------------------------------------------------------- CivilDate (Howard Hinnant)

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CivilDate {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

impl CivilDate {
    pub fn is_leap_year(year: i32) -> bool {
        (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
    }

    pub fn days_in_month(year: i32, month: u32) -> u32 {
        match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if Self::is_leap_year(year) => 29,
            2 => 28,
            _ => 0,
        }
    }

    pub fn from_ymd(year: i32, month: u32, day: u32) -> Option<Self> {
        if !(1..=12).contains(&month) {
            return None;
        }
        let max_day = Self::days_in_month(year, month);
        if day == 0 || day > max_day {
            return None;
        }
        Some(Self { year, month, day })
    }

    pub fn parse_iso(s: &str) -> Option<Self> {
        let s = s.trim();
        let bytes = s.as_bytes();
        if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
            return None;
        }
        let year: i32 = s[0..4].parse().ok()?;
        let month: u32 = s[5..7].parse().ok()?;
        let day: u32 = s[8..10].parse().ok()?;
        Self::from_ymd(year, month, day)
    }

    pub fn to_iso(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    fn days_from_civil(self) -> i64 {
        let y = self.year as i64 - if self.month <= 2 { 1 } else { 0 };
        let era = y.div_euclid(400);
        let yoe = y.rem_euclid(400);
        let m = self.month as i64;
        let d = self.day as i64;
        let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    fn civil_from_days(z: i64) -> Self {
        let z = z + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = mp + if mp < 10 { 3 } else { -9 };
        let y = y + if m <= 2 { 1 } else { 0 };
        Self {
            year: y as i32,
            month: m as u32,
            day: d as u32,
        }
    }

    pub fn add_days(self, delta: i32) -> Self {
        Self::civil_from_days(self.days_from_civil() + delta as i64)
    }

    /// Weekday where 1 = Monday .. 7 = Sunday.
    pub fn weekday_mon1(self) -> u32 {
        (self.days_from_civil() + 3).rem_euclid(7) as u32 + 1
    }

    pub fn today_utc() -> Self {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        Self::civil_from_days(secs.div_euclid(86_400))
    }
}

// --------------------------------------------------------------------------- UTF-8 Boundary & Matching Helpers

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '-'
}

fn is_boundary_before(s: &str, byte_idx: usize) -> bool {
    match s[..byte_idx].chars().next_back() {
        None => true,
        Some(c) => !is_word_char(c),
    }
}

fn is_boundary_after(s: &str, byte_idx: usize) -> bool {
    match s[byte_idx..].chars().next() {
        None => true,
        Some(c) => !is_word_char(c),
    }
}

/// Case-insensitive prefix match of lowercase `needle_lower` against `haystack`.
/// Horizontal whitespace runs in `haystack` match `' '` in `needle_lower`.
/// Returns matched byte length in `haystack`.
fn match_prefix_ci(haystack: &str, needle_lower: &str) -> Option<usize> {
    let mut h_iter = haystack.char_indices().peekable();
    let mut n_chars = needle_lower.chars().peekable();
    let mut consumed = 0usize;

    while let Some(nc) = n_chars.next() {
        if nc == ' ' {
            let mut matched_space = false;
            while let Some(&(idx, hc)) = h_iter.peek() {
                if hc == ' ' || hc == '\t' || hc == '\u{00A0}' {
                    matched_space = true;
                    consumed = idx + hc.len_utf8();
                    h_iter.next();
                } else {
                    break;
                }
            }
            if !matched_space {
                return None;
            }
            continue;
        }

        let (idx, hc) = h_iter.next()?;
        let mut lower_iter = hc.to_lowercase();
        let first_lc = lower_iter.next()?;
        if first_lc != nc {
            return None;
        }
        for extra_lc in lower_iter {
            let next_nc = n_chars.next()?;
            if extra_lc != next_nc {
                return None;
            }
        }
        consumed = idx + hc.len_utf8();
    }

    Some(consumed)
}

fn find_phrase_ci(haystack: &str, needle_lower: &str, start_from: usize) -> Option<(usize, usize)> {
    for (rel_idx, _) in haystack[start_from..].char_indices() {
        let idx = start_from + rel_idx;
        if !is_boundary_before(haystack, idx) {
            continue;
        }
        if let Some(len) = match_prefix_ci(&haystack[idx..], needle_lower) {
            let end = idx + len;
            if is_boundary_after(haystack, end) {
                return Some((idx, end));
            }
        }
    }
    None
}

fn capitalize_first(s: &str) -> String {
    let mut chars = s.char_indices();
    let Some((_, first)) = chars.next() else {
        return String::new();
    };
    if first.is_alphabetic() && first.is_lowercase() {
        let rest = &s[first.len_utf8()..];
        let mut out = String::with_capacity(s.len());
        for c in first.to_uppercase() {
            out.push(c);
        }
        out.push_str(rest);
        out
    } else {
        s.to_string()
    }
}

// --------------------------------------------------------------------------- Speech Cleanup

// Ordered longest-first so multi-word fillers match before single words.
const FILLER_PHRASES: &[&str] = &[
    "собственно говоря",
    "короче говоря",
    "в общем-то",
    "you know",
    "ну вот",
    "как бы",
    "короче",
    "ээээ",
    "типа",
    "эээ",
    "ммм",
    "а-а",
    "э-э",
    "umm",
    "uhh",
    "erm",
    "ээ",
    "мм",
    "uh",
    "um",
];

fn collapse_horizontal_spaces(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut prev_space = true; // trims leading horizontal whitespace
    for ch in line.chars() {
        if ch == ' ' || ch == '\t' || ch == '\u{00A0}' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

fn strip_fillers_from_line(line: &str) -> (String, bool) {
    let mut current = line.to_string();
    let mut stripped_leading = false;

    loop {
        let mut best: Option<(usize, usize)> = None;
        for &phrase in FILLER_PHRASES {
            if let Some((start, end)) = find_phrase_ci(&current, phrase, 0) {
                match best {
                    None => best = Some((start, end)),
                    Some((b_start, b_end)) => {
                        if start < b_start || (start == b_start && (end - start) > (b_end - b_start))
                        {
                            best = Some((start, end));
                        }
                    }
                }
            }
        }
        let Some((start, end)) = best else {
            break;
        };

        let prefix = current[..start].trim();
        let is_at_leading = prefix.is_empty()
            || prefix
                .chars()
                .all(|c| matches!(c, '"' | '\'' | '«' | '„' | '“' | ',' | '-' | '—' | '–'));
        if is_at_leading {
            stripped_leading = true;
        }

        let mut next = String::with_capacity(current.len());
        next.push_str(&current[..start]);
        next.push_str(&current[end..]);
        current = collapse_horizontal_spaces(&next);
        current = fix_line_punctuation(&current, true);
    }

    (current, stripped_leading)
}

fn dedup_consecutive_words(line: &str) -> String {
    // Split preserving spaces vs non-spaces while only deduplicating identical
    // alphabetic word tokens separated purely by a single space.
    let tokens: Vec<&str> = line.split(' ').collect();
    if tokens.len() < 2 {
        return line.to_string();
    }
    let mut out: Vec<&str> = Vec::with_capacity(tokens.len());
    let mut prev_word_lower: Option<String> = None;

    for tok in tokens {
        if tok.is_empty() {
            continue;
        }
        let is_pure_word = !tok.is_empty()
            && tok.chars().all(is_word_char)
            && tok.chars().any(|c| c.is_alphabetic());
        if is_pure_word {
            let lower = tok.to_lowercase();
            if prev_word_lower.as_deref() == Some(lower.as_str()) {
                continue;
            }
            prev_word_lower = Some(lower);
        } else {
            prev_word_lower = None;
        }
        out.push(tok);
    }
    out.join(" ")
}

fn fix_line_punctuation(line: &str, strip_leading_punct: bool) -> String {
    let mut s = collapse_horizontal_spaces(line);

    // Remove spaces immediately before `,`, `.`, `!`, `?`, `:`, `;`.
    let mut no_pre_space = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    for i in 0..chars.len() {
        let ch = chars[i];
        if ch == ' ' {
            if let Some(&next) = chars.get(i + 1) {
                if matches!(next, ',' | '.' | '!' | '?' | ':' | ';') {
                    continue;
                }
            }
        }
        no_pre_space.push(ch);
    }
    s = no_pre_space;

    // Collapse duplicate commas (e.g. ",," or ", ,") and comma before sentence terminator.
    loop {
        let mut changed = false;
        let mut cleaned = String::with_capacity(s.len());
        let chs: Vec<char> = s.chars().collect();
        let mut i = 0;
        while i < chs.len() {
            if chs[i] == ',' {
                // Skip comma immediately followed by optional space and `,`, `.`, `!`, `?`, `;`, `:`
                let mut j = i + 1;
                while j < chs.len() && chs[j] == ' ' {
                    j += 1;
                }
                if j < chs.len() && matches!(chs[j], ',' | '.' | '!' | '?' | ';' | ':') {
                    changed = true;
                    i += 1;
                    continue;
                }
            }
            cleaned.push(chs[i]);
            i += 1;
        }
        s = collapse_horizontal_spaces(&cleaned);
        if !changed {
            break;
        }
    }

    if strip_leading_punct {
        loop {
            let trimmed = s.trim_start();
            if let Some(first) = trimmed.chars().next() {
                if matches!(first, ',' | ';' | ':') {
                    s = trimmed[first.len_utf8()..].trim_start().to_string();
                    continue;
                }
            }
            s = trimmed.to_string();
            break;
        }
    }

    // Also strip trailing dangling comma left at the very end when filler was removed.
    if strip_leading_punct {
        let trimmed_end = s.trim_end();
        if let Some(stripped) = trimmed_end.strip_suffix(',') {
            s = stripped.trim_end().to_string();
        }
    }

    collapse_horizontal_spaces(&s)
}

pub fn clean_speech(raw: &str, clean_fillers: bool) -> String {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines_out: Vec<String> = Vec::new();
    let mut any_leading_filler_stripped = false;

    for (line_idx, raw_line) in normalized.split('\n').enumerate() {
        let mut line = collapse_horizontal_spaces(raw_line);
        if line.is_empty() {
            continue;
        }

        if clean_fillers {
            let (stripped, stripped_leading) = strip_fillers_from_line(&line);
            if line_idx == 0 && stripped_leading {
                any_leading_filler_stripped = true;
            }
            line = dedup_consecutive_words(&stripped);
            line = fix_line_punctuation(&line, true);
        } else {
            line = fix_line_punctuation(&line, false);
        }

        if !line.is_empty() {
            lines_out.push(line);
        }
    }

    let mut joined = lines_out.join("\n");
    if clean_fillers && any_leading_filler_stripped {
        joined = capitalize_first(&joined);
    }
    joined
}

// --------------------------------------------------------------------------- Spoken Russian Numbers (ITN)

#[derive(Clone, Copy, PartialEq, Eq)]
enum NumberWord {
    Zero,
    Unit(u64),
    Teen(u64),
    Ten(u64),
    Hundred(u64),
    Thousand,
    Million,
}

fn parse_ru_number_word(core: &str) -> Option<NumberWord> {
    let lower = core.to_lowercase().replace('ё', "е");
    Some(match lower.as_str() {
        "ноль" | "нуль" => NumberWord::Zero,
        "один" | "одна" | "одно" => NumberWord::Unit(1),
        "два" | "две" => NumberWord::Unit(2),
        "три" => NumberWord::Unit(3),
        "четыре" => NumberWord::Unit(4),
        "пять" => NumberWord::Unit(5),
        "шесть" => NumberWord::Unit(6),
        "семь" => NumberWord::Unit(7),
        "восемь" => NumberWord::Unit(8),
        "девять" => NumberWord::Unit(9),
        "десять" => NumberWord::Teen(10),
        "одиннадцать" => NumberWord::Teen(11),
        "двенадцать" => NumberWord::Teen(12),
        "тринадцать" => NumberWord::Teen(13),
        "четырнадцать" => NumberWord::Teen(14),
        "пятнадцать" => NumberWord::Teen(15),
        "шестнадцать" => NumberWord::Teen(16),
        "семнадцать" => NumberWord::Teen(17),
        "восемнадцать" => NumberWord::Teen(18),
        "девятнадцать" => NumberWord::Teen(19),
        "двадцать" => NumberWord::Ten(20),
        "тридцать" => NumberWord::Ten(30),
        "сорок" => NumberWord::Ten(40),
        "пятьдесят" => NumberWord::Ten(50),
        "шестьдесят" => NumberWord::Ten(60),
        "семьдесят" => NumberWord::Ten(70),
        "восемьдесят" => NumberWord::Ten(80),
        "девяносто" => NumberWord::Ten(90),
        "сто" => NumberWord::Hundred(100),
        "двести" => NumberWord::Hundred(200),
        "триста" => NumberWord::Hundred(300),
        "четыреста" => NumberWord::Hundred(400),
        "пятьсот" => NumberWord::Hundred(500),
        "шестьсот" => NumberWord::Hundred(600),
        "семьсот" => NumberWord::Hundred(700),
        "восемьсот" => NumberWord::Hundred(800),
        "девятьсот" => NumberWord::Hundred(900),
        "тысяча" | "тысячи" | "тысяч" => NumberWord::Thousand,
        "миллион" | "миллиона" | "миллионов" => NumberWord::Million,
        _ => return None,
    })
}

fn is_measurement_unit(word_raw: &str) -> bool {
    let w = word_raw.to_lowercase().replace('ё', "е");
    const PREFIXES: &[&str] = &[
        "вольт",
        "ампер",
        "ватт",
        "фарад",
        "микрофарад",
        "микрофарат",
        "пикофарад",
        "нанофарад",
        "герц",
        "килогерц",
        "мегагерц",
        "метр",
        "грамм",
        "литр",
        "штук",
        "рубл",
        "доллар",
        "процент",
        "градус",
        "час",
        "минут",
        "секунд",
        "недел",
        "месяц",
    ];
    const EXACT: &[&str] = &[
        "ом", "ома", "омов", "мм", "см", "км", "кг", "мл", "шт", "евро", "день", "дня", "дней",
        "год", "года", "лет",
    ];
    EXACT.contains(&w.as_str()) || PREFIXES.iter().any(|p| w.starts_with(p))
}

struct NumToken<'a> {
    leading_ws: &'a str,
    lead_punct: &'a str,
    core: &'a str,
    trail_punct: &'a str,
}

fn split_punct<'a>(tok: &'a str) -> (&'a str, &'a str, &'a str) {
    let Some((first_idx, _)) = tok.char_indices().find(|(_, c)| c.is_alphanumeric()) else {
        return (tok, "", "");
    };
    let Some((last_idx, last_ch)) = tok.char_indices().rfind(|(_, c)| c.is_alphanumeric()) else {
        return (tok, "", "");
    };
    let end_idx = last_idx + last_ch.len_utf8();
    (&tok[..first_idx], &tok[first_idx..end_idx], &tok[end_idx..])
}

fn tokenize_with_ws<'a>(text: &'a str) -> (Vec<NumToken<'a>>, &'a str) {
    let mut tokens = Vec::new();
    let mut idx = 0usize;
    let bytes = text.len();

    while idx < bytes {
        let ws_start = idx;
        for (rel, ch) in text[idx..].char_indices() {
            if !ch.is_whitespace() {
                idx += rel;
                break;
            }
            if rel + ch.len_utf8() == bytes - idx {
                return (tokens, &text[ws_start..]);
            }
        }
        let leading_ws = &text[ws_start..idx];

        let tok_start = idx;
        let mut hit_ws = false;
        for (rel, ch) in text[idx..].char_indices() {
            if ch.is_whitespace() {
                idx += rel;
                hit_ws = true;
                break;
            }
        }
        if !hit_ws {
            idx = bytes;
        }
        let (lead_punct, core, trail_punct) = split_punct(&text[tok_start..idx]);
        tokens.push(NumToken {
            leading_ws,
            lead_punct,
            core,
            trail_punct,
        });
    }

    (tokens, "")
}

struct PendingNumber {
    start_idx: usize,
    end_idx: usize,
    total: u64,
    group: u64,
    group_has_value: bool,
    group_rank: u8,    // 4 = empty, 3 = hundred, 2 = ten, 1 = unit/teen/zero
    min_mult_rank: u8, // 3 = none, 2 = million, 1 = thousand
    word_count: usize,
}

impl PendingNumber {
    fn start(idx: usize, nw: NumberWord) -> Self {
        let mut p = Self {
            start_idx: idx,
            end_idx: idx,
            total: 0,
            group: 0,
            group_has_value: false,
            group_rank: 4,
            min_mult_rank: 3,
            word_count: 1,
        };
        match nw {
            NumberWord::Zero => {
                p.group = 0;
                p.group_has_value = true;
                p.group_rank = 1;
            }
            NumberWord::Unit(v) => {
                p.group = v;
                p.group_has_value = true;
                p.group_rank = 1;
            }
            NumberWord::Teen(v) => {
                p.group = v;
                p.group_has_value = true;
                p.group_rank = 1;
            }
            NumberWord::Ten(v) => {
                p.group = v;
                p.group_has_value = true;
                p.group_rank = 2;
            }
            NumberWord::Hundred(v) => {
                p.group = v;
                p.group_has_value = true;
                p.group_rank = 3;
            }
            NumberWord::Thousand => {
                p.total = 1_000;
                p.min_mult_rank = 1;
            }
            NumberWord::Million => {
                p.total = 1_000_000;
                p.min_mult_rank = 2;
            }
        }
        p
    }

    fn try_extend(&mut self, idx: usize, nw: NumberWord, tokens: &[NumToken<'_>]) -> bool {
        let prev = &tokens[self.end_idx];
        let curr = &tokens[idx];
        if !prev.trail_punct.is_empty()
            || !curr.lead_punct.is_empty()
            || curr.leading_ws.contains('\n')
        {
            return false;
        }

        match nw {
            NumberWord::Zero => return false,
            NumberWord::Hundred(v) => {
                if self.group_rank <= 3 {
                    return false;
                }
                self.group = v;
                self.group_has_value = true;
                self.group_rank = 3;
            }
            NumberWord::Ten(v) => {
                if self.group_rank <= 2 {
                    return false;
                }
                self.group = self.group.saturating_add(v);
                self.group_has_value = true;
                self.group_rank = 2;
            }
            NumberWord::Teen(v) => {
                if self.group_rank <= 2 {
                    return false;
                }
                self.group = self.group.saturating_add(v);
                self.group_has_value = true;
                self.group_rank = 1;
            }
            NumberWord::Unit(v) => {
                if self.group_rank <= 1 {
                    return false;
                }
                self.group = self.group.saturating_add(v);
                self.group_has_value = true;
                self.group_rank = 1;
            }
            NumberWord::Thousand => {
                if self.min_mult_rank <= 1 {
                    return false;
                }
                let coeff = if self.group_has_value { self.group } else { 1 };
                self.total = self.total.saturating_add(coeff.saturating_mul(1_000));
                self.group = 0;
                self.group_has_value = false;
                self.group_rank = 4;
                self.min_mult_rank = 1;
            }
            NumberWord::Million => {
                if self.min_mult_rank <= 2 {
                    return false;
                }
                let coeff = if self.group_has_value { self.group } else { 1 };
                self.total = self.total.saturating_add(coeff.saturating_mul(1_000_000));
                self.group = 0;
                self.group_has_value = false;
                self.group_rank = 4;
                self.min_mult_rank = 2;
            }
        }
        self.end_idx = idx;
        self.word_count += 1;
        true
    }

    fn flush(self, out: &mut String, tokens: &[NumToken<'_>]) {
        let first = &tokens[self.start_idx];
        let last = &tokens[self.end_idx];
        out.push_str(first.leading_ws);

        let is_standalone_one = self.word_count == 1 && self.total == 0 && self.group == 1;
        if is_standalone_one {
            let followed_by_unit = tokens.get(self.end_idx + 1).is_some_and(|next| {
                last.trail_punct.is_empty()
                    && !next.leading_ws.contains('\n')
                    && next.lead_punct.is_empty()
                    && !next.core.is_empty()
                    && is_measurement_unit(next.core)
            });
            if !followed_by_unit {
                out.push_str(first.lead_punct);
                out.push_str(first.core);
                out.push_str(first.trail_punct);
                return;
            }
        }

        let value = self.total.saturating_add(self.group);
        out.push_str(first.lead_punct);
        out.push_str(&value.to_string());
        out.push_str(last.trail_punct);
    }
}

/// Converts spoken Russian cardinal number words to digits offline.
pub fn convert_spoken_numbers(text: &str) -> String {
    let (tokens, trailing_ws) = tokenize_with_ws(text);
    if tokens.is_empty() {
        return text.to_string();
    }

    let mut out = String::with_capacity(text.len());
    let mut pending: Option<PendingNumber> = None;

    for (i, tok) in tokens.iter().enumerate() {
        let parsed = if tok.core.is_empty() {
            None
        } else {
            parse_ru_number_word(tok.core)
        };

        match (pending.take(), parsed) {
            (Some(mut p), Some(nw)) => {
                if p.try_extend(i, nw, &tokens) {
                    pending = Some(p);
                } else {
                    p.flush(&mut out, &tokens);
                    pending = Some(PendingNumber::start(i, nw));
                }
            }
            (None, Some(nw)) => {
                pending = Some(PendingNumber::start(i, nw));
            }
            (Some(p), None) => {
                p.flush(&mut out, &tokens);
                out.push_str(tok.leading_ws);
                out.push_str(tok.lead_punct);
                out.push_str(tok.core);
                out.push_str(tok.trail_punct);
            }
            (None, None) => {
                out.push_str(tok.leading_ws);
                out.push_str(tok.lead_punct);
                out.push_str(tok.core);
                out.push_str(tok.trail_punct);
            }
        }
    }

    if let Some(p) = pending {
        p.flush(&mut out, &tokens);
    }
    out.push_str(trailing_ws);
    out
}

// --------------------------------------------------------------------------- Trigger Matching

fn strip_leading_wrappers(s: &str) -> &str {
    s.trim_start_matches(|c: char| {
        c.is_whitespace() || matches!(c, '"' | '\'' | '«' | '„' | '“' | '-' | '—' | '–' | '•')
    })
}

fn strip_immediate_delimiters(s: &str) -> &str {
    s.trim_start_matches(|c: char| {
        c.is_whitespace() || matches!(c, ':' | '-' | '—' | '–' | ',' | '.' | ';' | '!' | '"' | '\'' | '»' | '”')
    })
}

fn match_trigger_at_start<'a>(text: &'a str, trigger: &str) -> Option<&'a str> {
    let trig_lower = trigger.trim().to_lowercase();
    if trig_lower.is_empty() {
        return None;
    }
    let candidate = strip_leading_wrappers(text);
    let len = match_prefix_ci(candidate, &trig_lower)?;
    let rest = &candidate[len..];
    match rest.chars().next() {
        None => Some(""),
        Some(c)
            if c.is_whitespace()
                || matches!(
                    c,
                    ':' | '-' | '—' | '–' | ',' | '.' | ';' | '!' | '?' | '"' | '\'' | '»' | '”'
                ) =>
        {
            Some(strip_immediate_delimiters(rest).trim())
        }
        Some(_) => None,
    }
}

// --------------------------------------------------------------------------- Splitting Helpers

fn is_decimal_dot_or_comma(s: &str, idx: usize, ch: char) -> bool {
    let prev = s[..idx].chars().next_back();
    let next = s[idx + ch.len_utf8()..].chars().next();
    matches!((prev, next), (Some(p), Some(n)) if p.is_ascii_digit() && n.is_ascii_digit())
}

fn split_by_conjunctions(chunk: &str, conjunctions: &[&str]) -> Vec<String> {
    let mut parts = vec![chunk.to_string()];
    for &conj in conjunctions {
        let mut next_parts = Vec::new();
        for part in parts {
            let mut rest = part.as_str();
            loop {
                let mut found: Option<(usize, usize)> = None;
                for (idx, _) in rest.char_indices() {
                    // Require whitespace before conjunction (or start of string if leading conjunction)
                    let prev_ok = idx == 0
                        || rest[..idx]
                            .chars()
                            .next_back()
                            .is_some_and(|c| c.is_whitespace() || c == ',');
                    if !prev_ok {
                        continue;
                    }
                    if let Some(len) = match_prefix_ci(&rest[idx..], conj) {
                        let after = idx + len;
                        let next_ok = rest[after..]
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_whitespace());
                        if next_ok {
                            found = Some((idx, after));
                            break;
                        }
                    }
                }
                if let Some((start, end)) = found {
                    let left = rest[..start].trim();
                    if !left.is_empty() {
                        next_parts.push(left.to_string());
                    }
                    rest = rest[end..].trim_start();
                } else {
                    let tail = rest.trim();
                    if !tail.is_empty() {
                        next_parts.push(tail.to_string());
                    }
                    break;
                }
            }
        }
        parts = next_parts;
    }
    parts
}

fn clean_list_item(raw: &str) -> Option<String> {
    let mut s = raw.trim();
    s = s.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '•' | '*' | '–' | '—'));
    s = s.trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '.' | ',' | ';'));
    s = s.trim();
    if s.is_empty() {
        None
    } else {
        Some(capitalize_first(s))
    }
}

fn parse_checklist_items(remainder: &str) -> Vec<ParsedTaskItem> {
    let mut primary_chunks = Vec::new();
    let mut start = 0usize;

    for (idx, ch) in remainder.char_indices() {
        let is_sep = match ch {
            '\n' | ';' => true,
            ',' | '.' => !is_decimal_dot_or_comma(remainder, idx, ch),
            _ => false,
        };
        if is_sep {
            primary_chunks.push(&remainder[start..idx]);
            start = idx + ch.len_utf8();
        }
    }
    primary_chunks.push(&remainder[start..]);

    const CHECKLIST_CONJUNCTIONS: &[&str] = &["и ещё", "и еще", "а также", "ещё", "еще", "and", "и"];
    let mut items = Vec::new();
    for chunk in primary_chunks {
        let trimmed = chunk.trim();
        if trimmed.is_empty() {
            continue;
        }
        for sub in split_by_conjunctions(trimmed, CHECKLIST_CONJUNCTIONS) {
            if let Some(text) = clean_list_item(&sub) {
                items.push(ParsedTaskItem { text, due: None });
            }
        }
    }
    items
}

fn split_task_chunks(remainder: &str) -> Vec<String> {
    let mut primary_chunks = Vec::new();
    let mut start = 0usize;

    for (idx, ch) in remainder.char_indices() {
        let is_sep = match ch {
            '\n' | ';' => true,
            '.' | '!' | '?' => {
                if ch == '.' && is_decimal_dot_or_comma(remainder, idx, ch) {
                    false
                } else {
                    let after = &remainder[idx + ch.len_utf8()..];
                    after.is_empty() || after.chars().next().is_some_and(|c| c.is_whitespace())
                }
            }
            _ => false,
        };
        if is_sep {
            primary_chunks.push(&remainder[start..idx]);
            start = idx + ch.len_utf8();
        }
    }
    primary_chunks.push(&remainder[start..]);

    const TASK_CONJUNCTIONS: &[&str] = &["и ещё", "и еще", "а также", "также"];
    let mut out = Vec::new();
    for chunk in primary_chunks {
        let trimmed = chunk.trim();
        if trimmed.is_empty() {
            continue;
        }
        for sub in split_by_conjunctions(trimmed, TASK_CONJUNCTIONS) {
            let trimmed_sub = sub
                .trim()
                .trim_start_matches(|c: char| {
                    c.is_whitespace() || matches!(c, '-' | '•' | '*' | '–' | '—' | ',')
                })
                .trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '.' | ',' | ';'));
            if !trimmed_sub.is_empty() {
                out.push(trimmed_sub.to_string());
            }
        }
    }
    out
}

// --------------------------------------------------------------------------- Task Date Extraction

const RU_WEEKDAYS: &[(&str, u32)] = &[
    ("понедельник", 1),
    ("вторник", 2),
    ("среду", 3),
    ("среда", 3),
    ("четверг", 4),
    ("пятницу", 5),
    ("пятница", 5),
    ("субботу", 6),
    ("суббота", 6),
    ("воскресенье", 7),
];

const EN_WEEKDAYS: &[(&str, u32)] = &[
    ("monday", 1),
    ("tuesday", 2),
    ("wednesday", 3),
    ("thursday", 4),
    ("friday", 5),
    ("saturday", 6),
    ("sunday", 7),
];

const RU_MONTHS_GENITIVE: &[(&str, u32)] = &[
    ("января", 1),
    ("февраля", 2),
    ("марта", 3),
    ("апреля", 4),
    ("мая", 5),
    ("июня", 6),
    ("июля", 7),
    ("августа", 8),
    ("сентября", 9),
    ("октября", 10),
    ("ноября", 11),
    ("декабря", 12),
];

fn next_weekday_date(today: CivilDate, target_mon1: u32) -> CivilDate {
    let delta = (target_mon1 + 7 - today.weekday_mon1()) % 7;
    let delta = if delta == 0 { 7 } else { delta };
    today.add_days(delta as i32)
}

fn next_calendar_date(today: CivilDate, month: u32, day: u32) -> Option<CivilDate> {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    if month == 2 && day == 29 {
        for offset in 0..=8 {
            if let Some(d) = CivilDate::from_ymd(today.year + offset, 2, 29) {
                if d >= today {
                    return Some(d);
                }
            }
        }
        return None;
    }
    let this_year = CivilDate::from_ymd(today.year, month, day)?;
    if this_year >= today {
        Some(this_year)
    } else {
        CivilDate::from_ymd(today.year + 1, month, day)
    }
}

fn try_match_in_n_days(text: &str, today: CivilDate) -> Option<(usize, usize, CivilDate)> {
    for (idx, _) in text.char_indices() {
        if !is_boundary_before(text, idx) {
            continue;
        }
        let slice = &text[idx..];
        let (prefix_len, is_ru) = if let Some(len) = match_prefix_ci(slice, "через ") {
            (len, true)
        } else if let Some(len) = match_prefix_ci(slice, "in ") {
            (len, false)
        } else {
            continue;
        };

        let after_prefix = &slice[prefix_len..];
        let num_bytes = after_prefix
            .char_indices()
            .take_while(|(_, c)| c.is_ascii_digit())
            .last()
            .map(|(i, c)| i + c.len_utf8())
            .unwrap_or(0);
        if num_bytes == 0 {
            continue;
        }
        let Ok(n) = after_prefix[..num_bytes].parse::<i32>() else {
            continue;
        };
        if !(1..=365).contains(&n) {
            continue;
        }
        let after_num = &after_prefix[num_bytes..];
        let space_bytes = after_num
            .char_indices()
            .take_while(|(_, c)| c.is_whitespace())
            .last()
            .map(|(i, c)| i + c.len_utf8())
            .unwrap_or(0);
        if space_bytes == 0 {
            continue;
        }
        let unit_slice = &after_num[space_bytes..];
        let unit_candidates: &[&str] = if is_ru {
            &["дней", "дня", "день"]
        } else {
            &["days", "day"]
        };
        for &unit in unit_candidates {
            if let Some(u_len) = match_prefix_ci(unit_slice, unit) {
                let total_end = idx + prefix_len + num_bytes + space_bytes + u_len;
                if is_boundary_after(text, total_end) {
                    return Some((idx, total_end, today.add_days(n)));
                }
            }
        }
    }
    None
}

fn try_match_ru_calendar_date(text: &str, today: CivilDate) -> Option<(usize, usize, CivilDate)> {
    for (idx, _) in text.char_indices() {
        if !is_boundary_before(text, idx) {
            continue;
        }
        let slice = &text[idx..];
        let prefix_len = match_prefix_ci(slice, "на ")
            .or_else(|| match_prefix_ci(slice, "к "))
            .unwrap_or(0);

        let after_prefix = &slice[prefix_len..];
        let num_bytes = after_prefix
            .char_indices()
            .take_while(|(_, c)| c.is_ascii_digit())
            .last()
            .map(|(i, c)| i + c.len_utf8())
            .unwrap_or(0);
        if num_bytes == 0 {
            continue;
        }
        let Ok(day) = after_prefix[..num_bytes].parse::<u32>() else {
            continue;
        };
        if !(1..=31).contains(&day) {
            continue;
        }
        let after_num = &after_prefix[num_bytes..];
        let space_bytes = after_num
            .char_indices()
            .take_while(|(_, c)| c.is_whitespace())
            .last()
            .map(|(i, c)| i + c.len_utf8())
            .unwrap_or(0);
        if space_bytes == 0 {
            continue;
        }
        let month_slice = &after_num[space_bytes..];
        for &(m_name, month) in RU_MONTHS_GENITIVE {
            if let Some(m_len) = match_prefix_ci(month_slice, m_name) {
                let total_end = idx + prefix_len + num_bytes + space_bytes + m_len;
                if is_boundary_after(text, total_end) {
                    if let Some(date) = next_calendar_date(today, month, day) {
                        return Some((idx, total_end, date));
                    }
                }
            }
        }
    }
    None
}

fn try_match_weekday(text: &str, today: CivilDate) -> Option<(usize, usize, CivilDate)> {
    let ru_prefixes = ["во ", "в ", "на ", "к "];
    let en_prefixes = ["on ", "next "];

    for (idx, _) in text.char_indices() {
        if !is_boundary_before(text, idx) {
            continue;
        }
        let slice = &text[idx..];

        for &(wd_name, wd_num) in RU_WEEKDAYS {
            for prefix in ru_prefixes {
                if let Some(p_len) = match_prefix_ci(slice, prefix) {
                    if let Some(w_len) = match_prefix_ci(&slice[p_len..], wd_name) {
                        let end = idx + p_len + w_len;
                        if is_boundary_after(text, end) {
                            return Some((idx, end, next_weekday_date(today, wd_num)));
                        }
                    }
                }
            }
            if let Some(w_len) = match_prefix_ci(slice, wd_name) {
                let end = idx + w_len;
                if is_boundary_after(text, end) {
                    return Some((idx, end, next_weekday_date(today, wd_num)));
                }
            }
        }

        for &(wd_name, wd_num) in EN_WEEKDAYS {
            for prefix in en_prefixes {
                if let Some(p_len) = match_prefix_ci(slice, prefix) {
                    if let Some(w_len) = match_prefix_ci(&slice[p_len..], wd_name) {
                        let end = idx + p_len + w_len;
                        if is_boundary_after(text, end) {
                            return Some((idx, end, next_weekday_date(today, wd_num)));
                        }
                    }
                }
            }
            if let Some(w_len) = match_prefix_ci(slice, wd_name) {
                let end = idx + w_len;
                if is_boundary_after(text, end) {
                    return Some((idx, end, next_weekday_date(today, wd_num)));
                }
            }
        }
    }
    None
}

fn try_match_relative_keyword(text: &str, today: CivilDate) -> Option<(usize, usize, CivilDate)> {
    let candidates: &[(&str, i32)] = &[
        ("через неделю", 7),
        ("in a week", 7),
        ("next week", 7),
        ("на послезавтра", 2),
        ("к послезавтра", 2),
        ("послезавтра", 2),
        ("на завтра", 1),
        ("к завтра", 1),
        ("завтра", 1),
        ("tomorrow", 1),
        ("на сегодня", 0),
        ("сегодня", 0),
        ("today", 0),
    ];
    for &(phrase, delta) in candidates {
        if let Some((start, end)) = find_phrase_ci(text, phrase, 0) {
            return Some((start, end, today.add_days(delta)));
        }
    }
    None
}

fn strip_date_span(task_text: &str, start: usize, end: usize) -> Option<String> {
    let mut combined = String::with_capacity(task_text.len());
    combined.push_str(&task_text[..start]);
    combined.push(' ');
    combined.push_str(&task_text[end..]);
    let mut cleaned = fix_line_punctuation(&combined, true);
    cleaned = cleaned
        .trim()
        .trim_start_matches(|c: char| c.is_whitespace() || matches!(c, ',' | '.' | ';' | ':' | '-'))
        .trim_end_matches(|c: char| c.is_whitespace() || matches!(c, ',' | '.' | ';' | ':'))
        .trim()
        .to_string();

    if cleaned.is_empty() {
        None
    } else {
        Some(capitalize_first(&cleaned))
    }
}

fn parse_task_item(raw_task: &str, today: CivilDate) -> ParsedTaskItem {
    let date_match = try_match_in_n_days(raw_task, today)
        .or_else(|| try_match_ru_calendar_date(raw_task, today))
        .or_else(|| try_match_weekday(raw_task, today))
        .or_else(|| try_match_relative_keyword(raw_task, today));

    match date_match {
        Some((start, end, date)) => {
            let text = strip_date_span(raw_task, start, end)
                .unwrap_or_else(|| capitalize_first(raw_task.trim()));
            ParsedTaskItem {
                text,
                due: Some(date.to_iso()),
            }
        }
        None => ParsedTaskItem {
            text: capitalize_first(raw_task.trim()),
            due: None,
        },
    }
}

// --------------------------------------------------------------------------- Note Parsing

fn parse_note_content(remainder: &str, rule: &VoiceRule) -> (Option<String>, Vec<String>) {
    let lines: Vec<String> = remainder
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .collect();

    if let Some(default_title) = rule.default_title.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        return (Some(default_title.to_string()), lines);
    }

    if lines.len() == 1 {
        let single = &lines[0];
        for (idx, ch) in single.char_indices() {
            if matches!(ch, '.' | '!' | '?') {
                if ch == '.' && is_decimal_dot_or_comma(single, idx, ch) {
                    continue;
                }
                let end_idx = idx + ch.len_utf8();
                let first_sentence = single[..end_idx].trim();
                let rest = single[end_idx..].trim();
                let first_chars = first_sentence.chars().count();
                if !rest.is_empty() && (3..=60).contains(&first_chars) {
                    let title = first_sentence
                        .strip_suffix('.')
                        .unwrap_or(first_sentence)
                        .trim();
                    return (
                        Some(capitalize_first(title)),
                        vec![capitalize_first(rest)],
                    );
                }
                break;
            }
        }
    }

    (Some(rule.name.clone()), lines)
}

// --------------------------------------------------------------------------- Rule Engine Entrypoint

pub fn apply_voice_rules(
    raw: &str,
    config: &VoiceRulesConfig,
    today_iso: Option<&str>,
) -> VoiceRuleResult {
    let mut cleaned_text = clean_speech(raw, config.enabled && config.clean_fillers);
    if config.enabled && config.convert_numbers && !cleaned_text.is_empty() {
        cleaned_text = convert_spoken_numbers(&cleaned_text);
    }
    if !config.enabled || cleaned_text.is_empty() {
        return VoiceRuleResult {
            rule_id: None,
            rule_name: None,
            action: None,
            append_mode: AppendMode::AlwaysNew,
            title: None,
            paragraphs: Vec::new(),
            items: Vec::new(),
            target_folder: None,
            tags: Vec::new(),
            raw_text: raw.to_string(),
            cleaned_text,
            keep_raw: config.keep_raw_transcript,
        };
    }

    let mut candidates: Vec<(usize, &str, &VoiceRule)> = Vec::new();
    for rule in config.rules.iter().filter(|r| r.enabled) {
        for trigger in &rule.triggers {
            let trimmed = trigger.trim();
            if !trimmed.is_empty() {
                candidates.push((trimmed.chars().count(), trimmed, rule));
            }
        }
    }
    // Sort by trigger length descending so multi-word triggers win over single-word ones.
    candidates.sort_by(|a, b| b.0.cmp(&a.0));

    let today = today_iso
        .and_then(CivilDate::parse_iso)
        .unwrap_or_else(CivilDate::today_utc);

    for (_, trigger, rule) in candidates {
        let Some(remainder) = match_trigger_at_start(&cleaned_text, trigger) else {
            continue;
        };
        if remainder.is_empty() {
            continue;
        }

        let default_or_rule_title = rule
            .default_title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .or_else(|| Some(rule.name.clone()));

        let (title, paragraphs, items) = match rule.action {
            RuleAction::Checklist => {
                let parsed = parse_checklist_items(remainder);
                if parsed.is_empty() {
                    continue;
                }
                (default_or_rule_title, Vec::new(), parsed)
            }
            RuleAction::Tasks => {
                let chunks = split_task_chunks(remainder);
                if chunks.is_empty() {
                    continue;
                }
                let parsed = chunks
                    .iter()
                    .map(|c| parse_task_item(c, today))
                    .collect::<Vec<_>>();
                (default_or_rule_title, Vec::new(), parsed)
            }
            RuleAction::Note => {
                let (t, p) = parse_note_content(remainder, rule);
                (t, p, Vec::new())
            }
        };

        return VoiceRuleResult {
            rule_id: Some(rule.id.clone()),
            rule_name: Some(rule.name.clone()),
            action: Some(rule.action.clone()),
            append_mode: rule.append_mode,
            title,
            paragraphs,
            items,
            target_folder: rule.target_folder.clone(),
            tags: rule.tags.clone(),
            raw_text: raw.to_string(),
            cleaned_text,
            keep_raw: config.keep_raw_transcript || rule.keep_raw,
        };
    }

    VoiceRuleResult {
        rule_id: None,
        rule_name: None,
        action: None,
        append_mode: AppendMode::AlwaysNew,
        title: None,
        paragraphs: Vec::new(),
        items: Vec::new(),
        target_folder: None,
        tags: Vec::new(),
        raw_text: raw.to_string(),
        cleaned_text,
        keep_raw: config.keep_raw_transcript,
    }
}

// --------------------------------------------------------------------------- Unit Tests

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_speech_removes_fillers_dedups_and_fixes_punctuation() {
        assert_eq!(
            clean_speech("Эээ, ну вот , купить купить молоко , хлеб .", true),
            "Купить молоко, хлеб."
        );
        assert_eq!(
            clean_speech("Я я как бы хотел , типа , позвонить !", true),
            "Я хотел, позвонить!"
        );
        assert_eq!(
            clean_speech("umm uh you know buy milk", true),
            "Buy milk"
        );
        // Preserves numbers after leading filler removal
        assert_eq!(
            clean_speech("ну вот, 2 кг яблок", true),
            "2 кг яблок"
        );
        // Preserves newlines and keeps fillers when clean_fillers=false
        assert_eq!(
            clean_speech("Эээ привет  \n  ну вот  мир , да", false),
            "Эээ привет\nну вот мир, да"
        );
    }

    #[test]
    fn clean_speech_respects_word_boundaries() {
        // Must not strip "ум" inside "умный" or "типа" inside "типаж"
        assert_eq!(
            clean_speech("умный типаж и короче говоря всё", true),
            "умный типаж и всё"
        );
        assert_eq!(clean_speech("в общем-то готово", true), "Готово");
    }

    #[test]
    fn checklist_rule_splits_and_preserves_decimals() {
        let cfg = default_rules_config();
        let res = apply_voice_rules(
            "Список покупок: молоко 1.5 литра, 0,5 кг сыра, хлеб и яблоки",
            &cfg,
            Some("2026-06-15"),
        );
        assert_eq!(res.rule_id.as_deref(), Some("shopping"));
        assert_eq!(res.action, Some(RuleAction::Checklist));
        assert_eq!(res.title.as_deref(), Some("Список покупок"));
        assert_eq!(res.tags, vec!["покупки"]);
        assert_eq!(
            res.items,
            vec![
                ParsedTaskItem { text: "Молоко 1.5 литра".into(), due: None },
                ParsedTaskItem { text: "0,5 кг сыра".into(), due: None },
                ParsedTaskItem { text: "Хлеб".into(), due: None },
                ParsedTaskItem { text: "Яблоки".into(), due: None },
            ]
        );
    }

    #[test]
    fn longest_trigger_wins_over_shorter_trigger() {
        let mut cfg = default_rules_config();
        cfg.rules.push(VoiceRule {
            id: "weekly-shop".into(),
            name: "Большая закупка".into(),
            enabled: true,
            builtin: false,
            triggers: vec!["список покупок на неделю".into()],
            action: RuleAction::Checklist,
            append_mode: AppendMode::AlwaysNew,
            default_title: Some("Закупка на неделю".into()),
            target_folder: Some("Дом".into()),
            tags: vec!["дом".into()],
            keep_raw: true,
        });
        let res = apply_voice_rules(
            "Список покупок на неделю: молоко и сыр",
            &cfg,
            Some("2026-06-15"),
        );
        assert_eq!(res.rule_id.as_deref(), Some("weekly-shop"));
        assert_eq!(res.title.as_deref(), Some("Закупка на неделю"));
        assert_eq!(res.target_folder.as_deref(), Some("Дом"));
        assert!(res.keep_raw);
    }

    #[test]
    fn trigger_requires_boundary() {
        let cfg = default_rules_config();
        // "работать" must not match trigger "работа"
        let res = apply_voice_rules("работать надо больше", &cfg, Some("2026-06-15"));
        assert_eq!(res.rule_id, None);
        assert_eq!(res.action, None);
    }

    #[test]
    fn tasks_rule_parses_relative_and_weekday_dates() {
        let cfg = default_rules_config();
        // 2026-06-15 is Monday (1)
        let res = apply_voice_rules(
            "Задачи: позвонить маме завтра; сдать отчёт послезавтра; проверить почту через 3 дня; оплатить счёт через неделю и ещё купить билеты в понедельник",
            &cfg,
            Some("2026-06-15"),
        );
        assert_eq!(res.rule_id.as_deref(), Some("tasks"));
        assert_eq!(res.action, Some(RuleAction::Tasks));
        assert_eq!(
            res.items,
            vec![
                ParsedTaskItem { text: "Позвонить маме".into(), due: Some("2026-06-16".into()) },
                ParsedTaskItem { text: "Сдать отчёт".into(), due: Some("2026-06-17".into()) },
                ParsedTaskItem { text: "Проверить почту".into(), due: Some("2026-06-18".into()) },
                ParsedTaskItem { text: "Оплатить счёт".into(), due: Some("2026-06-22".into()) },
                // Same weekday (Mon -> next Mon = +7 days)
                ParsedTaskItem { text: "Купить билеты".into(), due: Some("2026-06-22".into()) },
            ]
        );
    }

    #[test]
    fn tasks_rule_parses_english_dates_and_year_rollover() {
        let cfg = default_rules_config();
        let res = apply_voice_rules(
            "Remind me: submit taxes 5 января; call Alex on friday; pay rent today; check build in 2 days",
            &cfg,
            Some("2026-12-28"), // Monday
        );
        assert_eq!(
            res.items,
            vec![
                ParsedTaskItem { text: "Submit taxes".into(), due: Some("2027-01-05".into()) },
                ParsedTaskItem { text: "Call Alex".into(), due: Some("2027-01-01".into()) },
                ParsedTaskItem { text: "Pay rent".into(), due: Some("2026-12-28".into()) },
                ParsedTaskItem { text: "Check build".into(), due: Some("2026-12-30".into()) },
            ]
        );
    }

    #[test]
    fn tasks_rule_preserves_text_if_only_date_and_handles_feb29() {
        let cfg = default_rules_config();
        let res = apply_voice_rules("Напомни завтра", &cfg, Some("2026-06-15"));
        assert_eq!(
            res.items,
            vec![ParsedTaskItem { text: "Завтра".into(), due: Some("2026-06-16".into()) }]
        );

        let leap_res = apply_voice_rules(
            "Задача: продлить домен 29 февраля",
            &cfg,
            Some("2026-03-01"),
        );
        assert_eq!(
            leap_res.items,
            vec![ParsedTaskItem { text: "Продлить домен".into(), due: Some("2028-02-29".into()) }]
        );
    }

    #[test]
    fn note_rule_extracts_short_first_sentence_title_or_multiline() {
        let cfg = default_rules_config();
        let single = apply_voice_rules(
            "Идея: Новый голос. Добавить предпросмотр перед вставкой в заметку.",
            &cfg,
            Some("2026-06-15"),
        );
        assert_eq!(single.rule_id.as_deref(), Some("idea"));
        assert_eq!(single.action, Some(RuleAction::Note));
        assert_eq!(single.title.as_deref(), Some("Новый голос"));
        assert_eq!(
            single.paragraphs,
            vec!["Добавить предпросмотр перед вставкой в заметку."]
        );

        let multi = apply_voice_rules(
            "Работа:\nСозвон в 15:00\nПодготовить релиз 0.2.2",
            &cfg,
            Some("2026-06-15"),
        );
        assert_eq!(multi.rule_id.as_deref(), Some("work"));
        assert_eq!(multi.title.as_deref(), Some("Работа"));
        assert_eq!(
            multi.paragraphs,
            vec!["Созвон в 15:00", "Подготовить релиз 0.2.2"]
        );
    }

    #[test]
    fn config_sanitize_roundtrip_and_reset() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("nested").join("voice_rules.json");

        // Missing file returns defaults
        let loaded = load_rules(&path);
        assert_eq!(loaded, default_rules_config());

        let mut custom = loaded.clone();
        custom.keep_raw_transcript = true;
        custom.rules.push(VoiceRule {
            id: "".into(),
            name: "  Дневник  ".into(),
            enabled: true,
            builtin: false,
            triggers: vec!["дневник".into(), "Дневник".into(), "  ".into()],
            action: RuleAction::Note,
            append_mode: AppendMode::AlwaysNew,
            default_title: Some("   ".into()),
            target_folder: Some("  Личное ".into()),
            tags: vec!["#Мой Тег".into(), "мой тег".into(), "#".into()],
            keep_raw: false,
        });

        let saved = save_rules(&path, &custom).unwrap();
        let added = saved.rules.last().unwrap();
        assert_eq!(added.id, "custom-1");
        assert_eq!(added.name, "Дневник");
        assert_eq!(added.triggers, vec!["дневник"]);
        assert_eq!(added.default_title, None);
        assert_eq!(added.target_folder.as_deref(), Some("Личное"));
        assert_eq!(added.tags, vec!["мой-тег"]);

        let reloaded = load_rules(&path);
        assert_eq!(reloaded, saved);

        let reset = reset_rules(&path).unwrap();
        assert_eq!(reset, default_rules_config());
        assert_eq!(load_rules(&path), default_rules_config());
    }

    #[test]
    fn disabled_config_returns_unmatched_with_raw_kept() {
        let mut cfg = default_rules_config();
        cfg.enabled = false;
        cfg.keep_raw_transcript = true;
        let res = apply_voice_rules("Список покупок: эээ молоко", &cfg, Some("2026-06-15"));
        assert_eq!(res.rule_id, None);
        assert_eq!(res.action, None);
        assert_eq!(res.cleaned_text, "Список покупок: эээ молоко");
        assert!(res.keep_raw);
    }

    #[test]
    fn civil_date_math_checks_out() {
        let d = CivilDate::parse_iso("2024-02-28").unwrap();
        assert_eq!(d.add_days(1).to_iso(), "2024-02-29");
        assert_eq!(d.add_days(2).to_iso(), "2024-03-01");
        let thu = CivilDate::parse_iso("1970-01-01").unwrap();
        assert_eq!(thu.weekday_mon1(), 4);
        assert_eq!(CivilDate::parse_iso("2026-02-29"), None);
    }

    #[test]
    fn continue_list_rule_parses_items_with_append_last_mode() {
        let cfg = default_rules_config();
        let res = apply_voice_rules(
            "Продолжить список: кефир, батон и масло",
            &cfg,
            Some("2026-06-15"),
        );
        assert_eq!(res.rule_id.as_deref(), Some("continue_list"));
        assert_eq!(res.action, Some(RuleAction::Checklist));
        assert_eq!(res.append_mode, AppendMode::AppendLast);
        assert_eq!(
            res.items,
            vec![
                ParsedTaskItem { text: "Кефир".into(), due: None },
                ParsedTaskItem { text: "Батон".into(), due: None },
                ParsedTaskItem { text: "Масло".into(), due: None },
            ]
        );
    }

    #[test]
    fn shopping_rule_defaults_to_append_matching() {
        let cfg = default_rules_config();
        let shopping = cfg.rules.iter().find(|r| r.id == "shopping").unwrap();
        assert_eq!(shopping.append_mode, AppendMode::AppendMatching);

        let res = apply_voice_rules("Список покупок: молоко и сыр", &cfg, Some("2026-06-15"));
        assert_eq!(res.rule_id.as_deref(), Some("shopping"));
        assert_eq!(res.append_mode, AppendMode::AppendMatching);
    }

    #[test]
    fn v1_config_migrates_to_v2_with_continue_list_and_shopping_append_mode() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("voice_rules.json");
        let v1_json = r#"{
  "version": 1,
  "enabled": true,
  "clean_fillers": false,
  "keep_raw_transcript": true,
  "rules": [
    {
      "id": "shopping",
      "name": "Мои покупки",
      "enabled": true,
      "builtin": true,
      "triggers": ["купить", "покупки"],
      "action": "checklist",
      "default_title": "Продукты",
      "target_folder": "Дом",
      "tags": ["покупки", "еда"],
      "keep_raw": true
    },
    {
      "id": "custom-1",
      "name": "Дневник",
      "enabled": true,
      "builtin": false,
      "triggers": ["дневник"],
      "action": "note",
      "default_title": null,
      "target_folder": "Личное",
      "tags": ["личное"],
      "keep_raw": false
    }
  ]
}"#;
        fs::write(&path, v1_json).unwrap();

        let migrated = load_rules(&path);
        assert_eq!(migrated.version, RULES_SCHEMA_VERSION);
        assert_eq!(migrated.version, 2);
        assert!(!migrated.clean_fillers);
        assert!(migrated.keep_raw_transcript);

        assert_eq!(migrated.rules.len(), 3);
        assert_eq!(migrated.rules[0].id, "shopping");
        assert_eq!(migrated.rules[0].name, "Мои покупки");
        assert_eq!(migrated.rules[0].append_mode, AppendMode::AppendMatching);
        assert_eq!(migrated.rules[0].default_title.as_deref(), Some("Продукты"));
        assert_eq!(migrated.rules[0].target_folder.as_deref(), Some("Дом"));
        assert_eq!(migrated.rules[0].tags, vec!["покупки", "еда"]);
        assert!(migrated.rules[0].keep_raw);

        assert_eq!(migrated.rules[1].id, "continue_list");
        assert_eq!(migrated.rules[1].name, "Продолжить список");
        assert!(migrated.rules[1].builtin);
        assert_eq!(migrated.rules[1].action, RuleAction::Checklist);
        assert_eq!(migrated.rules[1].append_mode, AppendMode::AppendLast);

        assert_eq!(migrated.rules[2].id, "custom-1");
        assert_eq!(migrated.rules[2].name, "Дневник");
        assert_eq!(migrated.rules[2].append_mode, AppendMode::AlwaysNew);
    }

    #[test]
    fn convert_spoken_numbers_exact_dictation_and_variants() {
        assert_eq!(
            convert_spoken_numbers(
                "Тридцать пять вольт шестьсот восемьдесят микрофарат пятьдесят вольт шестьсот восемьдесят микрофарад тридцать пять вольт шестьсот восемьдесят микрофарат двадцать пять вольт двести двадцать микрофарат"
            ),
            "35 вольт 680 микрофарат 50 вольт 680 микрофарад 35 вольт 680 микрофарат 25 вольт 220 микрофарат"
        );
        assert_eq!(convert_spoken_numbers("ноль"), "0");
        assert_eq!(convert_spoken_numbers("нуль градусов"), "0 градусов");
        assert_eq!(convert_spoken_numbers("один миллион двести тысяч"), "1200000");
        assert_eq!(convert_spoken_numbers("(двадцать пять)"), "(25)");
    }

    #[test]
    fn convert_spoken_numbers_compound_and_multipliers() {
        assert_eq!(convert_spoken_numbers("тысяча двести тридцать четыре"), "1234");
        assert_eq!(convert_spoken_numbers("две тысячи пять"), "2005");
        assert_eq!(convert_spoken_numbers("двадцать один"), "21");
        assert_eq!(convert_spoken_numbers("сто один"), "101");
        assert_eq!(convert_spoken_numbers("тысяча один"), "1001");
    }

    #[test]
    fn convert_spoken_numbers_consecutive_and_punctuation_boundaries() {
        assert_eq!(convert_spoken_numbers("двадцать тридцать"), "20 30");
        assert_eq!(convert_spoken_numbers("пять шесть"), "5 6");
        assert_eq!(convert_spoken_numbers("двадцать, пять."), "20, 5.");
        assert_eq!(convert_spoken_numbers("двадцать\nпять"), "20\n5");
    }

    #[test]
    fn convert_spoken_numbers_standalone_one_guard() {
        assert_eq!(convert_spoken_numbers("один из вариантов"), "один из вариантов");
        assert_eq!(convert_spoken_numbers("один вольт"), "1 вольт");
        assert_eq!(convert_spoken_numbers("двадцать одна штука"), "21 штука");
        assert_eq!(convert_spoken_numbers("одна минута"), "1 минута");
        assert_eq!(convert_spoken_numbers("одно правило"), "одно правило");
        assert_eq!(convert_spoken_numbers("один, вольт"), "один, вольт");
    }

    #[test]
    fn convert_numbers_flag_and_backward_compat_default() {
        let mut cfg = default_rules_config();
        assert!(cfg.convert_numbers);

        let converted = apply_voice_rules("тридцать пять вольт", &cfg, Some("2026-06-15"));
        assert_eq!(converted.cleaned_text, "35 вольт");

        let rule_res = apply_voice_rules(
            "Список покупок: две бутылки молока, пять яблок",
            &cfg,
            Some("2026-06-15"),
        );
        assert_eq!(rule_res.rule_id.as_deref(), Some("shopping"));
        assert_eq!(
            rule_res.items,
            vec![
                ParsedTaskItem { text: "2 бутылки молока".into(), due: None },
                ParsedTaskItem { text: "5 яблок".into(), due: None },
            ]
        );

        cfg.convert_numbers = false;
        let untouched = apply_voice_rules("тридцать пять вольт", &cfg, Some("2026-06-15"));
        assert_eq!(untouched.cleaned_text, "тридцать пять вольт");

        let old_json = r#"{
  "version": 2,
  "enabled": true,
  "clean_fillers": true,
  "keep_raw_transcript": false,
  "rules": []
}"#;
        let parsed: VoiceRulesConfig = serde_json::from_str(old_json).unwrap();
        assert!(parsed.convert_numbers);
    }
}
