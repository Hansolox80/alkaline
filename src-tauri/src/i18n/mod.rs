//! Texts written by the backend: sensor states, errors, test results, the overlay, the tray.
//!
//! `en.rs` declares the messages and `pt_br.rs` translates them: a missing translation does not compile, and the tests
//! compare the placeholders. A [`Text`] keeps the message with its values and only turns into words when it is shown, so
//! a change of language also reaches what was measured, saved or logged before.

mod en;
mod pt_br;

pub use en::{msg, Key};

use crate::core::fmt::{num, together, Day, Num, Size, Temp};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::cell::Cell;
use std::fmt;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lang {
    #[serde(rename = "en")]
    En,
    #[serde(rename = "pt-BR")]
    PtBr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TempUnit {
    C,
    F,
}

/// What the interface shows as money. The backend only does the math.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Currency {
    Usd,
    Brl,
    Eur,
}

impl Lang {
    /// The language of this Windows, or English when alkaline doesn't speak it. Tests always start in English.
    pub fn of_windows() -> Self {
        if cfg!(test) {
            return Self::En;
        }
        // The low 10 bits are the language; the others, the country.
        match unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() } & 0x3FF {
            0x16 => Self::PtBr,
            _ => Self::En,
        }
    }

    pub fn currency(self) -> Currency {
        match self {
            Self::En => Currency::Usd,
            Self::PtBr => Currency::Brl,
        }
    }
}

impl Currency {
    /// Average home price of one kWh, as a starting point: the interface asks for the price on the bill.
    pub fn kwh_price(self) -> f64 {
        match self {
            Self::Usd => 0.19,
            Self::Brl => 0.85,
            Self::Eur => 0.28,
        }
    }
}

static LANG: AtomicU8 = AtomicU8::new(Lang::En as u8);
static TEMP: AtomicU8 = AtomicU8::new(TempUnit::C as u8);

thread_local! {
    /// While a file is written, texts are saved as messages instead of words.
    static SAVING: Cell<bool> = const { Cell::new(false) };
    /// Tests run at the same time: each one switches only its own thread.
    #[cfg(test)]
    static HERE: Cell<Option<(Lang, TempUnit)>> = const { Cell::new(None) };
}

/// Every text shown from now on uses these.
pub fn set(lang: Lang, temp: TempUnit) {
    LANG.store(lang as u8, Relaxed);
    TEMP.store(temp as u8, Relaxed);
}

pub fn lang() -> Lang {
    #[cfg(test)]
    if let Some((lang, _)) = HERE.get() {
        return lang;
    }
    if LANG.load(Relaxed) == Lang::PtBr as u8 {
        Lang::PtBr
    } else {
        Lang::En
    }
}

pub fn temp_unit() -> TempUnit {
    #[cfg(test)]
    if let Some((_, temp)) = HERE.get() {
        return temp;
    }
    if TEMP.load(Relaxed) == TempUnit::F as u8 {
        TempUnit::F
    } else {
        TempUnit::C
    }
}

#[cfg(test)]
pub fn with<T>(lang: Lang, temp: TempUnit, f: impl FnOnce() -> T) -> T {
    let before = HERE.replace(Some((lang, temp)));
    let r = f();
    HERE.set(before);
    r
}

/// Runs `f` with texts serialized as messages, to be read again in any language.
pub fn saving<T>(f: impl FnOnce() -> T) -> T {
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            SAVING.set(self.0);
        }
    }
    let _back = Back(SAVING.replace(true));
    f()
}

/// Reads a setting that has a fixed list of values. An unknown one becomes the default instead of losing the whole file.
pub fn or_default<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D, default: T) -> Result<T, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).unwrap_or(default))
}

macro_rules! messages {
    ($($key:ident($($arg:ident),*) = $text:literal;)*) => {
        use super::{Arg, Text};

        /// Every message of the backend.
        #[allow(non_camel_case_types)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr(u16)]
        pub enum Key { $($key,)* }

        impl Key {
            pub const ALL: &[Key] = &[$(Key::$key,)*];

            pub const fn name(self) -> &'static str {
                match self { $(Key::$key => stringify!($key),)* }
            }
            /// Names of the values that the message needs.
            pub const fn args(self) -> &'static [&'static str] {
                match self { $(Key::$key => &[$(stringify!($arg)),*],)* }
            }
            pub(super) const fn english(self) -> &'static str {
                match self { $(Key::$key => $text,)* }
            }
        }

        /// One function for each message, with the values it needs.
        pub mod msg {
            use super::{Arg, Key, Text};
            $(
                #[doc = $text]
                pub fn $key($($arg: impl Into<Arg>),*) -> Text {
                    Text::Message(Key::$key, vec![$($arg.into()),*])
                }
            )*
        }
    };
}

macro_rules! translation {
    ($($key:ident = $text:literal;)*) => {
        use super::Key;

        pub(super) const fn text(key: Key) -> &'static str {
            match key { $(Key::$key => $text,)* }
        }
    };
}

use {messages, translation};

impl Key {
    pub fn text(self, lang: Lang) -> &'static str {
        match lang {
            Lang::En => self.english(),
            Lang::PtBr => pt_br::text(self),
        }
    }

    fn named(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|k| k.name() == name)
    }
}

/// A text for the person. It has no `From<&str>` on purpose: a fixed text must be a message.
#[derive(Clone, Debug, PartialEq)]
pub enum Text {
    /// Written by Windows, a driver or the person: the same in every language.
    Plain(String),
    Message(Key, Vec<Arg>),
    /// Texts in a row, for a paragraph that depends on what was found.
    Joined(Vec<Text>),
}

/// A value inside a message, formatted only when the message is shown.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Arg {
    Text(Text),
    Int(i64),
    Num(Num),
    Size(Size),
    Temp(Temp),
    Day(Day),
    /// "A, B, and C"
    List(Vec<Text>),
}

impl Text {
    pub const EMPTY: Self = Self::Plain(String::new());

    pub fn plain(s: impl Into<String>) -> Self {
        Self::Plain(s.into())
    }

    pub fn is_empty(&self) -> bool {
        match self {
            Self::Plain(s) => s.is_empty(),
            Self::Message(..) => false,
            Self::Joined(all) => all.iter().all(Text::is_empty),
        }
    }

    /// Texts in a row, with `between` separating them.
    pub fn join(all: &[Self], between: &str) -> Self {
        let mut out = Vec::with_capacity(all.len() * 2);
        for t in all {
            if !out.is_empty() {
                out.push(Self::plain(between));
            }
            out.push(t.clone());
        }
        Self::Joined(out)
    }

    /// A text that came from alkaline goes back to being a message, whatever the language it was written in. What the
    /// person typed stays as it is. The first key that fits counts.
    pub fn recognize(self, ours: &[Key]) -> Self {
        let Self::Plain(s) = &self else { return self };
        let read = |k: &Key| {
            let forms = [Lang::En, Lang::PtBr].map(|l| [true, false].map(|one| worded(k.text(l), one)));
            forms.iter().flatten().find_map(|text| Some(Self::Message(*k, values(text, k.args(), s)?)))
        };
        ours.iter().find_map(read).unwrap_or(self)
    }

    /// Is this the message `key`, whatever its values?
    pub fn is(&self, key: Key) -> bool {
        matches!(self, Self::Message(k, _) if *k == key)
    }
}

impl Default for Text {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl fmt::Display for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Plain(s) => f.write_str(s),
            Self::Message(key, args) => fill(f, key.text(lang()), key.args(), args),
            Self::Joined(all) => all.iter().try_for_each(|t| t.fmt(f)),
        }
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        Text::from(*self).fmt(f)
    }
}

impl fmt::Display for Arg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(t) => t.fmt(f),
            Self::Int(n) => n.fmt(f),
            Self::Num(n) => n.fmt(f),
            Self::Size(n) => n.fmt(f),
            Self::Temp(t) => t.fmt(f),
            Self::Day(d) => d.fmt(f),
            Self::List(all) => {
                let (and, last) = match lang() {
                    Lang::En if all.len() == 2 => (" and ", 1),
                    Lang::En => (", and ", all.len().saturating_sub(1)),
                    Lang::PtBr => (" e ", all.len().saturating_sub(1)),
                };
                all.iter().enumerate().try_for_each(|(i, t)| {
                    f.write_str(if i == 0 {
                        ""
                    } else if i == last {
                        and
                    } else {
                        ", "
                    })?;
                    t.fmt(f)
                })
            }
        }
    }
}

impl Arg {
    /// Names in a row, as [`Arg::List`] writes them.
    pub fn names<S: Into<String>>(all: impl IntoIterator<Item = S>) -> Self {
        Self::List(all.into_iter().map(Text::plain).collect())
    }

    fn is_one(&self) -> bool {
        match self {
            Self::Int(n) => n.unsigned_abs() == 1,
            // What the person reads decides: 1.04 without decimals is "1 minute".
            Self::Num(_) => matches!(self.to_string().as_str(), "1" | "-1"),
            Self::List(all) => all.len() == 1,
            // Older versions saved a list as one text.
            Self::Text(names) => !names.to_string().contains(", "),
            _ => false,
        }
    }
}

/// `{name}` is replaced by the value; `{count|game|games}` picks the word for the number, or for the length of a list, and
/// a number used that way gets the digit separators of the language.
fn fill(f: &mut fmt::Formatter<'_>, text: &str, names: &[&str], args: &[Arg]) -> fmt::Result {
    let mut rest = text;
    while let Some((before, tail)) = rest.split_once('{') {
        let Some((slot, after)) = tail.split_once('}') else { break };
        f.write_str(before)?;
        let mut parts = slot.split('|');
        let name = parts.next().unwrap_or_default();
        if let Some(arg) = names.iter().position(|n| *n == name).and_then(|i| args.get(i)) {
            match (parts.next(), parts.next(), arg) {
                (Some(one), Some(many), _) => f.write_str(if arg.is_one() { one } else { many })?,
                (_, _, Arg::Int(n)) if text.contains(&format!("{{{name}|")) => write!(f, "{}", num(*n as f64, 0))?,
                _ => write!(f, "{arg}")?,
            }
        }
        rest = after;
    }
    f.write_str(rest)
}

/// A message with its words for one, or with the ones for many, and only the places of the values left.
fn worded(text: &str, one: bool) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, tail)) = rest.split_once('{') {
        let Some((slot, after)) = tail.split_once('}') else { break };
        out.push_str(before);
        match slot.split('|').skip(1).nth(if one { 0 } else { 1 }) {
            Some(word) => out.push_str(word),
            None => out.extend(["{", slot, "}"]),
        }
        rest = after;
    }
    out + rest
}

/// The opposite of [`fill`]: takes the values back out of a text that was already written.
fn values(template: &str, names: &[&str], written: &str) -> Option<Vec<Arg>> {
    let mut found = vec![None; names.len()];
    let (start, mut rest) = template.split_once('{').unwrap_or((template, ""));
    let mut written = written.strip_prefix(start)?;
    while !rest.is_empty() {
        let (slot, after) = rest.split_once('}')?;
        let (next, tail) = after.split_once('{').unwrap_or((after, ""));
        let end = if tail.is_empty() { written.strip_suffix(next)?.len() } else { written.find(next)? };
        let at = names.iter().position(|n| *n == slot)?;
        found[at] = Some(Arg::Text(Text::plain(&written[..end])));
        written = &written[end + next.len()..];
        rest = tail;
    }
    if !written.is_empty() || found.iter().flatten().any(|a| a.to_string().is_empty()) {
        return None;
    }
    found.into_iter().collect()
}

#[derive(Serialize)]
struct Saved<'a> {
    key: &'static str,
    #[serde(skip_serializing_if = "<[Arg]>::is_empty")]
    args: &'a [Arg],
    /// For versions of alkaline that don't have this message.
    text: String,
}

impl Serialize for Text {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Message(key, args) if SAVING.get() => {
                Saved { key: key.name(), args, text: self.to_string() }.serialize(s)
            }
            Self::Joined(all) if SAVING.get() => all.serialize(s),
            // A name goes as it is: it may come back as an answer.
            Self::Plain(name) => s.serialize_str(name),
            _ => s.serialize_str(&together(&self.to_string())),
        }
    }
}

/// Fixed tables keep a key instead of a text. They are never read back from a file.
impl Serialize for Key {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        Text::from(*self).serialize(s)
    }
}

impl<'de> Deserialize<'de> for Text {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Read {
            Plain(String),
            Message {
                key: String,
                #[serde(default)]
                args: serde_json::Value,
                text: String,
            },
            Joined(Vec<Text>),
        }
        Ok(match Read::deserialize(d)? {
            Read::Plain(s) => Self::Plain(s),
            Read::Joined(all) => Self::Joined(all),
            Read::Message { key, args, text } => {
                let args = if args.is_null() { Some(vec![]) } else { serde_json::from_value::<Vec<Arg>>(args).ok() };
                match (Key::named(&key), args) {
                    (Some(k), Some(a)) if k.args().len() == a.len() => Self::Message(k, a),
                    _ => Self::Plain(text),
                }
            }
        })
    }
}

impl From<String> for Text {
    fn from(s: String) -> Self {
        Self::Plain(s)
    }
}

impl From<&String> for Text {
    fn from(s: &String) -> Self {
        Self::plain(s)
    }
}

impl From<&Text> for Text {
    fn from(t: &Text) -> Self {
        t.clone()
    }
}

impl From<Key> for Text {
    fn from(key: Key) -> Self {
        debug_assert!(key.args().is_empty(), "{} needs values", key.name());
        Self::Message(key, vec![])
    }
}

impl From<crate::core::error::ApiError> for Text {
    fn from(e: crate::core::error::ApiError) -> Self {
        e.message
    }
}

/// Names, paths and other data go into messages as they are.
impl From<&str> for Arg {
    fn from(s: &str) -> Self {
        Self::Text(Text::plain(s))
    }
}

impl From<&String> for Arg {
    fn from(s: &String) -> Self {
        Self::Text(Text::plain(s))
    }
}

impl From<&Text> for Arg {
    fn from(t: &Text) -> Self {
        Self::Text(t.clone())
    }
}

impl From<Vec<Text>> for Arg {
    fn from(all: Vec<Text>) -> Self {
        Self::List(all)
    }
}

macro_rules! arg_from {
    ($($t:ty => $v:expr),* $(,)?) => {
        $(impl From<$t> for Arg {
            fn from(v: $t) -> Self {
                $v(v)
            }
        })*
    };
}
arg_from!(
    Text => Self::Text,
    Key => |v| Self::Text(Text::from(v)),
    String => |v| Self::Text(Text::Plain(v)),
    crate::core::error::ApiError => |v| Self::Text(Text::from(v)),
    Num => Self::Num,
    Size => Self::Size,
    Temp => Self::Temp,
    Day => Self::Day,
    i64 => Self::Int,
    i32 => |v| Self::Int(v as i64),
    u8 => |v| Self::Int(v as i64),
    u16 => |v| Self::Int(v as i64),
    u32 => |v| Self::Int(v as i64),
    u64 => |v| Self::Int(v as i64),
    usize => |v| Self::Int(v as i64),
);

/// Only the tests write their texts in place.
#[cfg(test)]
impl From<&str> for Text {
    fn from(s: &str) -> Self {
        Self::plain(s)
    }
}

#[cfg(test)]
impl PartialEq<&str> for Text {
    fn eq(&self, other: &&str) -> bool {
        self.to_string().as_str() == *other
    }
}

/// What the person would read has this part. Code that isn't a test compares keys, never words.
#[cfg(test)]
impl Text {
    pub fn has(&self, part: &str) -> bool {
        self.to_string().contains(part)
    }
}

#[cfg(test)]
impl Key {
    pub fn has(self, part: &str) -> bool {
        self.to_string().contains(part)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::fmt::{size, temp};

    fn slots(text: &str) -> Vec<&str> {
        let mut names: Vec<_> =
            text.split('{').skip(1).filter_map(|s| s.split('}').next()?.split('|').next()).collect();
        names.sort_unstable();
        names.dedup();
        names
    }

    #[test]
    fn both_languages_use_the_declared_values() {
        for key in Key::ALL {
            let mut args = key.args().to_vec();
            args.sort_unstable();
            for lang in [Lang::En, Lang::PtBr] {
                assert_eq!(slots(key.text(lang)), args, "{} in {lang:?}", key.name());
            }
        }
    }

    #[test]
    fn no_text_is_empty_broken_or_shouts_the_name() {
        for key in Key::ALL {
            let ends = |t: &str| (t.starts_with(' '), t.ends_with(' '));
            let [en, pt] = [Lang::En, Lang::PtBr].map(|l| key.text(l));
            assert_eq!(ends(en), ends(pt), "{}", key.name());
            for text in [en, pt] {
                assert!(!text.trim().is_empty() && !text.contains("  "), "{}: {text:?}", key.name());
                assert!(!text.contains("Alkaline") && !text.contains("ALKALINE"), "{}: {text:?}", key.name());
                assert_eq!(text.matches('{').count(), text.matches('}').count(), "{}: {text:?}", key.name());
                assert!(!text.contains('\\'), "an escape was escaped twice in {}: {text:?}", key.name());
                let hedged = ["(s)", "(es)", "(is)", "(m)"].iter().any(|end| text.contains(end));
                assert!(!hedged, "a plural in brackets in {}: {text:?}", key.name());
                for slot in text.split('{').skip(1).filter_map(|s| s.split('}').next()) {
                    assert!([0, 2].contains(&slot.matches('|').count()), "{}: {text:?}", key.name());
                }
            }
            assert!(!en.chars().any(|c| "ãõáàâéêíóôúçÃÕÁÀÂÉÊÍÓÔÚÇ".contains(c)), "{}: {en:?}", key.name());
        }
    }

    #[test]
    fn a_count_has_a_word_for_one_and_another_for_many() {
        // Sizes of a conversation, counts that start at two, and the ones that have another text for one.
        const NEVER_ONE: &[&str] = &[
            "ai_too_long",
            "ai_bench_short",
            "ai_step_reading",
            "ai_step_writing",
            "ai_step_context",
            "ai_note_slow",
            "ai_note_size",
            "ai_fix_context_ok",
            "ai_fix_context_bad",
            "ai_fix_context_long",
            "ai_fix_drive_bad",
            "audit_days_ago",
            "audit_whea_many",
            "bench_grains",
            "fact_channels",
        ];
        const COUNTS: &[&str] =
            &["n", "leds", "modes", "read", "tokens", "cores", "threads", "seconds", "now", "count", "files"];
        let plural = |word: &str| {
            let word = word.trim_end_matches(['.', ',', ':', ';', ')']);
            word.ends_with('s') && word != "ms" && word.chars().all(char::is_lowercase)
        };
        for key in Key::ALL.iter().filter(|k| !NEVER_ONE.contains(&k.name())) {
            for text in [Lang::En, Lang::PtBr].map(|l| key.text(l)) {
                for (slot, after) in text.split('{').skip(1).filter_map(|s| s.split_once('}')) {
                    // The word after the count, or the next one: "{n} files", "{n} other folders".
                    let mut words = after.strip_prefix(' ').into_iter().flat_map(|a| a.split(' ')).take(2);
                    let wrong = COUNTS.contains(&slot) && words.any(plural);
                    assert!(!wrong, "\"{{{slot}}}{after}\" says it wrong for one, in {}", key.name());
                }
            }
        }
    }

    #[test]
    fn values_follow_the_language_and_the_unit() {
        let show = |lang, temp| with(lang, temp, || msg::error_context("X", num(1234.5, 1)).to_string());
        assert_eq!(show(Lang::En, TempUnit::C), "X: 1,234.5");
        assert_eq!(show(Lang::PtBr, TempUnit::C), "X: 1.234,5");
        let hot = msg::error_context("CPU", temp(100.0));
        assert_eq!(with(Lang::En, TempUnit::C, || hot.to_string()), "CPU: 100 °C");
        assert_eq!(with(Lang::En, TempUnit::F, || hot.to_string()), "CPU: 212 °F");
    }

    #[test]
    fn plural_and_digit_separators() {
        struct T(&'static str, Vec<Arg>);
        impl fmt::Display for T {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fill(f, self.0, &["n", "port"], &self.1)
            }
        }
        let t = |n: i64| T("{n} {n|file|files} on port {port}", vec![Arg::Int(n), Arg::Int(8080)]).to_string();
        assert_eq!([t(0), t(1), t(1234)], ["0 files on port 8080", "1 file on port 8080", "1,234 files on port 8080"]);
        assert_eq!(T("{n} {n|minute|minutes}", vec![num(1.04, 0).into()]).to_string(), "1 minute");
        assert_eq!(T("{n} {n|minute|minutes}", vec![num(1.04, 1).into()]).to_string(), "1.0 minutes");
        // A value with braces is not a placeholder.
        assert_eq!(T("Delete {n}?", vec!["{port|a|b}".into()]).to_string(), "Delete {port|a|b}?");
        // A list counts the names in it, also when an older version saved them as one text.
        let open = |all: Arg| T("{n} {n|is|are} open", vec![all]).to_string();
        assert_eq!([open(Arg::names(["A"])), open(Arg::names(["A", "B"]))], ["A is open", "A and B are open"]);
        assert_eq!([open("A".into()), open("A, B".into())], ["A is open", "A, B are open"]);
    }

    #[test]
    fn lists_of_any_length() {
        let list = |lang, n: usize| {
            let all = ["A", "B", "C"][..n].iter().map(|s| Text::plain(*s)).collect::<Vec<_>>();
            with(lang, TempUnit::C, || Arg::from(all).to_string())
        };
        assert_eq!([0, 1, 2, 3].map(|n| list(Lang::En, n)), ["", "A", "A and B", "A, B, and C"]);
        assert_eq!([1, 2, 3].map(|n| list(Lang::PtBr, n)), ["A", "A e B", "A, B e C"]);
    }

    #[test]
    fn a_saved_text_can_be_read_in_another_language() {
        let text =
            Text::Joined(vec![msg::error_admin("X"), msg::error_context(size(1536), temp(50.0)), Text::plain(" ok")]);
        let shown = serde_json::to_value(&text).unwrap();
        assert_eq!(shown, "X needs Full Mode (Administrator).1.5\u{a0}KB: 50\u{a0}°C ok");
        let json = saving(|| serde_json::to_string(&text)).unwrap();
        let back: Text = serde_json::from_str(&json).unwrap();
        assert_eq!(back, text);
        let pt = with(Lang::PtBr, TempUnit::F, || back.to_string());
        assert!(pt.contains("1,5 KB: 122 °F") && pt.contains("modo completo"), "{pt}");
        // Outside `saving` the interface receives plain words again.
        assert_eq!(serde_json::to_value(&back).unwrap(), shown);
    }

    #[test]
    fn unknown_messages_and_old_files_keep_their_words() {
        let read = |s: &str| serde_json::from_str::<Text>(s).unwrap();
        assert_eq!(read(r#""CPU a 90 °C""#), "CPU a 90 °C");
        assert_eq!(read(r#"{"key":"from_the_future","args":[],"text":"later"}"#), "later");
        assert_eq!(read(r#"{"key":"error_admin","args":[],"text":"fewer values"}"#), "fewer values");
        assert_eq!(read(r#"{"key":"error_admin","args":[{"new_kind":1}],"text":"new value"}"#), "new value");
    }
}
