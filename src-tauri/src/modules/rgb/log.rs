//! Console técnico: as últimas conversas com cada programa de iluminação.

use super::Source;
use crate::core::win::now_ms;
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::VecDeque;

const KEEP: usize = 400;

#[derive(Clone, Debug, Serialize)]
pub struct Line {
    pub seq: u64,
    pub ts: u64,
    pub source: Source,
    pub text: String,
}

struct Lines {
    next: u64,
    all: VecDeque<Line>,
}

static LINES: Mutex<Lines> = Mutex::new(Lines { next: 1, all: VecDeque::new() });

pub fn add(source: Source, text: impl Into<String>) {
    let mut l = LINES.lock();
    let line = Line { seq: l.next, ts: now_ms(), source, text: text.into() };
    // A mesma falha a cada tentativa de conexão não empurra o resto para fora.
    if let Some(last) = l.all.iter_mut().rev().find(|x| x.source == source).filter(|x| x.text == line.text) {
        last.ts = line.ts;
        return;
    }
    l.next += 1;
    if l.all.len() == KEEP {
        l.all.pop_front();
    }
    l.all.push_back(line);
}

pub fn all() -> Vec<Line> {
    LINES.lock().all.iter().cloned().collect()
}

pub fn clear() {
    LINES.lock().all.clear();
}
