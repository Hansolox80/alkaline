//! Quem limita o FPS: regras e textos, separados da coleta para poderem ser testados.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Cpu,
    Gpu,
    Vram,
    None,
    /// Falta a leitura de uso da GPU; sem ela não há como comparar.
    Unknown,
}

/// Uma leitura. Percentuais de 0 a 100; ausente = sem sensor.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reading {
    pub cpu: Option<f64>,
    pub core: Option<f64>,
    /// Thread mais ocupada do jogo, em % de um núcleo.
    pub thread: Option<f64>,
    pub gpu: Option<f64>,
    pub vram: Option<f64>,
    pub ram: Option<f64>,
    pub fps: Option<f64>,
}

/// Com a GPU acima disto, ela é o limite.
const GPU_FULL: f64 = 95.0;
const VRAM_FULL: f64 = 96.0;
const CORE_FULL: f64 = 92.0;
const THREAD_FULL: f64 = 88.0;
const CPU_FULL: f64 = 90.0;
pub const RAM_HIGH: f64 = 92.0;

pub fn judge(r: &Reading) -> Verdict {
    let over = |v: Option<f64>, limit: f64| v.is_some_and(|v| v >= limit);
    if over(r.vram, VRAM_FULL) {
        return Verdict::Vram;
    }
    if over(r.gpu, GPU_FULL) {
        return Verdict::Gpu;
    }
    if r.gpu.is_none() {
        return Verdict::Unknown;
    }
    if over(r.thread, THREAD_FULL) || over(r.core, CORE_FULL) || over(r.cpu, CPU_FULL) {
        return Verdict::Cpu;
    }
    Verdict::None
}

/// O FPS acompanha a taxa do monitor (V-Sync) ou metade dela.
pub fn synced(fps: Option<f64>, hz: Option<u32>) -> Option<u32> {
    let (f, hz) = (fps?, hz.filter(|h| *h >= 30)?);
    [hz, hz / 2].into_iter().find(|h| *h >= 24 && (f - *h as f64).abs() <= (*h as f64 * 0.03).max(1.0))
}

/// Explicação curta do momento.
pub fn explain(v: Verdict, r: &Reading, hz: Option<u32>) -> String {
    match v {
        Verdict::Gpu => {
            "A placa de vídeo trabalha no máximo e a CPU ainda tem folga. É o normal em jogos pesados.".into()
        }
        Verdict::Cpu if r.thread.is_some_and(|t| t >= THREAD_FULL) => {
            "Uma única tarefa do jogo ocupa um núcleo inteiro, e a placa de vídeo fica esperando por ela.".into()
        }
        Verdict::Cpu => "O processador não prepara os quadros a tempo, e a placa de vídeo fica esperando.".into(),
        Verdict::Vram => {
            "A memória da placa de vídeo encheu. O excesso vai para a RAM, bem mais lenta, e causa engasgos.".into()
        }
        Verdict::None => match synced(r.fps, hz) {
            Some(h) => {
                format!("O FPS acompanha {h} Hz: o V-Sync ou um limitador segura os quadros, e sobra desempenho.")
            }
            None if r.fps.is_some() => {
                "Sobram CPU e GPU. O FPS deve estar preso por um limite do jogo, do driver ou do V-Sync.".into()
            }
            None => "CPU, GPU e memória de vídeo têm folga agora. A conclusão só vale com um jogo rodando.".into(),
        },
        Verdict::Unknown => "Este PC não informa o uso da GPU, então não dá para comparar os dois lados.".into(),
    }
}

/// O que fazer, do mais eficaz ao menos. Com folga e sem FPS medido, não há o que aconselhar.
pub fn tips(v: Verdict, fps: bool) -> &'static [&'static str] {
    match v {
        Verdict::None if !fps => &[],
        Verdict::Gpu => &[
            "Use DLSS, FSR ou XeSS no modo Qualidade: é o maior ganho com a menor perda de imagem.",
            "Reduza primeiro ray tracing, sombras e efeitos volumétricos, que pesam mais na GPU.",
            "Diminuir a resolução alivia a GPU e quase não muda o trabalho da CPU.",
        ],
        Verdict::Cpu => &[
            "Reduza distância de visão, quantidade de personagens e detalhes de física: são trabalho da CPU.",
            "Feche navegador, gravadores e launchers durante o jogo.",
            "Confira se a RAM está no perfil XMP ou EXPO: memória lenta limita a CPU em jogos.",
            "Como a GPU tem folga, você pode aumentar a qualidade gráfica quase sem perder FPS.",
        ],
        Verdict::Vram => &[
            "Baixe a qualidade das texturas um nível: é o que mais ocupa memória de vídeo.",
            "Desligue ray tracing e geração de quadros, que também reservam memória.",
            "Feche navegador e outros programas que usam a placa de vídeo.",
        ],
        Verdict::None => &[
            "Para liberar mais FPS, desligue o V-Sync e o limitador do jogo e do driver.",
            "Se o FPS já está bom, mantenha o limite: a imagem fica mais estável e o PC esquenta menos.",
        ],
        Verdict::Unknown => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(cpu: f64, core: f64, gpu: f64, vram: f64) -> Reading {
        Reading { cpu: Some(cpu), core: Some(core), gpu: Some(gpu), vram: Some(vram), ..Default::default() }
    }

    #[test]
    fn aponta_quem_limita() {
        assert_eq!(judge(&r(45.0, 70.0, 98.0, 60.0)), Verdict::Gpu);
        assert_eq!(judge(&r(30.0, 99.0, 60.0, 60.0)), Verdict::Cpu);
        // Uma thread cheia denuncia a CPU mesmo sem nenhum núcleo no limite.
        assert_eq!(judge(&Reading { thread: Some(95.0), ..r(20.0, 65.0, 60.0, 40.0) }), Verdict::Cpu);
        assert_eq!(judge(&r(30.0, 60.0, 97.0, 99.0)), Verdict::Vram);
        assert_eq!(judge(&r(30.0, 60.0, 50.0, 50.0)), Verdict::None);
        // As duas no limite: a GPU já entrega tudo que pode.
        assert_eq!(judge(&r(95.0, 99.0, 99.0, 50.0)), Verdict::Gpu);
        assert_eq!(judge(&Reading { gpu: None, ..r(95.0, 99.0, 0.0, 50.0) }), Verdict::Unknown);
    }

    #[test]
    fn sem_jogo_nao_aconselha() {
        assert!(tips(Verdict::None, false).is_empty());
        assert!(!tips(Verdict::None, true).is_empty());
        assert!(!tips(Verdict::Gpu, false).is_empty());
    }

    #[test]
    fn reconhece_v_sync() {
        assert_eq!(synced(Some(164.2), Some(165)), Some(165));
        assert_eq!(synced(Some(72.0), Some(144)), Some(72));
        assert_eq!(synced(Some(110.0), Some(144)), None);
        assert_eq!(synced(None, Some(144)), None);
        assert!(explain(Verdict::None, &Reading { fps: Some(60.0), ..Default::default() }, Some(60)).contains("60 Hz"));
    }
}
