//! alkaline: suíte minimalista de diagnóstico, desempenho, controle e otimização para Windows.

// Estruturas da API do Windows são preenchidas campo a campo depois do `default()`.
#![allow(clippy::field_reassign_with_default)]

pub mod core;
pub mod modules;
