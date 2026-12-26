//! Models worth knowing, chosen by hand. The sizes and shapes were read from the headers of the real files, so the
//! calculations here are as exact as the ones for a model on the drive. Nothing is downloaded: the buttons open the page
//! of the model.

use super::calc::Cell;
use super::hardware;
use crate::core::llm::{Fit, Model, Room, GB};
use crate::core::{Ctx, Res};
use crate::i18n::Key;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Task {
    Chat,
    Code,
    Reasoning,
    Vision,
    Translation,
    Audio,
    Image,
    /// Runs on almost any PC.
    Light,
}

pub struct Entry {
    pub id: &'static str,
    pub name: &'static str,
    pub maker: &'static str,
    /// Official page, on Hugging Face.
    pub page: &'static str,
    /// Where the GGUF files are, on Hugging Face.
    pub repo: &'static str,
    pub license: &'static str,
    /// From the page of the model. The first one is its specialty.
    pub tasks: &'static [Task],
    /// Order chosen by alkaline: size and generation. It isn't a benchmark.
    pub rank: u8,
    /// Format and size of the usual files, from the smallest to the largest.
    pub files: &'static [(&'static str, u64)],
    /// Extra file that reads images or audio, in bytes.
    pub extra: u64,
    pub about: Key,
    pub model: Model,
}

const NONE: Model = Model {
    params: 0.0,
    layers: 0,
    embd: 0,
    heads: 0,
    vocab: 0,
    context: 0,
    keys: 0,
    window_keys: 0,
    window: 0,
    state: 0,
    experts: 0,
    experts_used: 0,
    active: 0.0,
    expert_share: 0.0,
    lookup_share: 0.0,
    native: false,
};

pub fn find(id: &str) -> Option<&'static Entry> {
    MODELS.iter().find(|m| m.id == id)
}

impl Entry {
    /// Billions of parameters that work on each token, in a mixture of experts.
    pub fn active(&self) -> Option<f64> {
        self.model.is_moe().then_some(self.model.active / GB)
    }

    pub fn is(&self, task: Task) -> bool {
        self.tasks.contains(&task)
    }

    /// Every file against the memory of a PC. The part that sees or hears stays on the card with the model.
    pub fn cells(&self, senses: bool, gpu: Option<Room>, ram: Room) -> Vec<Cell> {
        let extra = if senses { self.extra as f64 } else { 0.0 };
        let gpu = gpu.map(|g| Room { bytes: (g.bytes - extra).max(0.0), ..g });
        self.files.iter().map(|(q, b)| Cell::of(&self.model, q, *b as f64, gpu, ram)).collect()
    }
}

/// A model of the list and what this PC does with it.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub id: &'static str,
    pub name: &'static str,
    pub maker: &'static str,
    pub page: &'static str,
    pub repo: &'static str,
    pub license: &'static str,
    pub tasks: &'static [Task],
    pub rank: u8,
    pub about: Key,
    /// Billions of parameters.
    pub billions: f64,
    pub context: u32,
    /// Billions that work on each token. `null` = all of them.
    pub active: Option<f64>,
    pub extra: u64,
    pub files: Vec<Cell>,
    /// Which of the files to use here: the largest that fits on the card or, if none does, the smallest.
    pub best: usize,
}

pub fn card(e: &'static Entry, gpu: Option<Room>, ram: Room) -> Card {
    let files = e.cells(e.is(Task::Vision) || e.is(Task::Audio), gpu, ram);
    Card {
        id: e.id,
        name: e.name,
        maker: e.maker,
        page: e.page,
        repo: e.repo,
        license: e.license,
        tasks: e.tasks,
        rank: e.rank,
        about: e.about,
        billions: e.model.params / GB,
        context: e.model.context,
        active: e.active(),
        extra: e.extra,
        best: files.iter().rposition(|c| c.plan.fit == Fit::Gpu).unwrap_or(0),
        files,
    }
}

pub fn list(ctx: &Arc<Ctx>, _: ()) -> Res<Vec<Card>> {
    let h = hardware::read(ctx);
    Ok(MODELS.iter().map(|e| card(e, h.room, h.ram_room())).collect())
}

pub static MODELS: [Entry; 40] = [
    Entry {
        id: "qwen3.5-0.8b",
        name: "Qwen3.5 0.8B",
        maker: "Qwen",
        page: "Qwen/Qwen3.5-0.8B",
        repo: "unsloth/Qwen3.5-0.8B-GGUF",
        license: "Apache 2.0",
        tasks: &[Task::Light, Task::Chat, Task::Vision],
        rank: 8,
        files: &[("Q4_K_M", 532_517_120), ("Q8_0", 811_843_840)],
        extra: 204_987_232,
        about: Key::ai_m_qwen35_08b,
        model: Model {
            params: 752_393_024.0,
            layers: 24,
            embd: 1024,
            heads: 8,
            vocab: 248_320,
            context: 262_144,
            keys: 6_144,
            state: 20_201_472,
            ..NONE
        },
    },
    Entry {
        id: "llama-3.2-1b",
        name: "Llama 3.2 1B",
        maker: "Meta",
        page: "meta-llama/Llama-3.2-1B-Instruct",
        repo: "unsloth/Llama-3.2-1B-Instruct-GGUF",
        license: "Llama 3.2",
        tasks: &[Task::Light, Task::Chat],
        rank: 6,
        files: &[("Q4_K_M", 807_694_368), ("Q8_0", 1_321_082_528)],
        extra: 0,
        about: Key::ai_m_llama_32_1b,
        model: Model {
            params: 1_235_814_432.0,
            layers: 16,
            embd: 2048,
            heads: 32,
            vocab: 128_256,
            context: 131_072,
            keys: 16_384,
            ..NONE
        },
    },
    Entry {
        id: "lfm3-1.7b",
        name: "LFM3 1.7B",
        maker: "Liquid AI",
        page: "LiquidAI/LFM3-1.7B",
        repo: "LiquidAI/LFM3-1.7B-GGUF",
        license: "LFM 1.0",
        tasks: &[Task::Light, Task::Chat],
        rank: 12,
        files: &[("Q4_K_M", 1_099_627_808), ("Q8_0", 1_846_238_496)],
        extra: 0,
        about: Key::ai_m_lfm3_17b,
        model: Model {
            params: 1_728_801_600.0,
            layers: 24,
            embd: 2048,
            heads: 16,
            vocab: 128_000,
            context: 262_144,
            keys: 6_144,
            window_keys: 5_120,
            window: 256,
            state: 638_976,
            ..NONE
        },
    },
    Entry {
        id: "lfm3-vl-2b",
        name: "LFM3-VL 2B",
        maker: "Liquid AI",
        page: "LiquidAI/LFM3-VL-2B",
        repo: "LiquidAI/LFM3-VL-2B-GGUF",
        license: "LFM 1.0",
        tasks: &[Task::Vision, Task::Light],
        rank: 15,
        files: &[("Q4_K_M", 1_099_627_808), ("Q8_0", 1_846_238_496)],
        extra: 203_031_872,
        about: Key::ai_m_lfm3_vl_2b,
        model: Model {
            params: 1_728_801_600.0,
            layers: 24,
            embd: 2048,
            heads: 16,
            vocab: 128_000,
            context: 128_000,
            keys: 6_144,
            window_keys: 5_120,
            window: 256,
            state: 638_976,
            ..NONE
        },
    },
    Entry {
        id: "smollm3-3b",
        name: "SmolLM3 3B",
        maker: "Hugging Face",
        page: "HuggingFaceTB/SmolLM3-3B",
        repo: "ggml-org/SmolLM3-3B-GGUF",
        license: "Apache 2.0",
        tasks: &[Task::Light, Task::Chat, Task::Reasoning],
        rank: 16,
        files: &[("Q4_K_M", 1_915_305_312), ("Q8_0", 3_275_574_624)],
        extra: 0,
        about: Key::ai_m_smollm3_3b,
        model: Model {
            params: 3_075_098_624.0,
            layers: 36,
            embd: 2048,
            heads: 16,
            vocab: 128_256,
            context: 65_536,
            keys: 36_864,
            ..NONE
        },
    },
    Entry {
        id: "llama-3.2-3b",
        name: "Llama 3.2 3B",
        maker: "Meta",
        page: "meta-llama/Llama-3.2-3B-Instruct",
        repo: "unsloth/Llama-3.2-3B-Instruct-GGUF",
        license: "Llama 3.2",
        tasks: &[Task::Light, Task::Chat],
        rank: 14,
        files: &[("Q4_K_M", 2_019_377_600), ("Q8_0", 3_421_898_816)],
        extra: 0,
        about: Key::ai_m_llama_32_3b,
        model: Model {
            params: 3_212_749_888.0,
            layers: 28,
            embd: 3072,
            heads: 24,
            vocab: 128_256,
            context: 131_072,
            keys: 57_344,
            ..NONE
        },
    },
    Entry {
        id: "granite-4.2-3b",
        name: "Granite 4.2 3B",
        maker: "IBM",
        page: "ibm-granite/granite-4.2-3b",
        repo: "ibm-granite/granite-4.2-3b-GGUF",
        license: "Apache 2.0",
        tasks: &[Task::Light, Task::Chat, Task::Code, Task::Reasoning],
        rank: 20,
        files: &[("Q4_K_M", 2_244_011_552), ("Q8_0", 3_892_651_552)],
        extra: 0,
        about: Key::ai_m_granite_42_3b,
        model: Model {
            params: 3_659_737_600.0,
            layers: 40,
            embd: 2560,
            heads: 40,
            vocab: 100_352,
            context: 131_072,
            keys: 40_960,
            lookup_share: 0.0645,
            ..NONE
        },
    },
    Entry {
        id: "phi-4-mini",
        name: "Phi-4 mini 3.8B",
        maker: "Microsoft",
        page: "microsoft/Phi-4-mini-instruct",
        repo: "bartowski/microsoft_Phi-4-mini-instruct-GGUF",
        license: "MIT",
        tasks: &[Task::Light, Task::Chat],
        rank: 18,
        files: &[("Q4_K_M", 2_491_874_688), ("Q8_0", 4_084_611_456)],
        extra: 0,
        about: Key::ai_m_phi_4_mini,
        model: Model {
            params: 3_836_021_856.0,
            layers: 32,
            embd: 3072,
            heads: 24,
            vocab: 200_064,
            context: 131_072,
            keys: 65_536,
            ..NONE
        },
    },
    Entry {
        id: "gemma-4-e2b",
        name: "Gemma 4 E2B",
        maker: "Google",
        page: "google/gemma-4-E2B-it",
        repo: "unsloth/gemma-4-E2B-it-GGUF",
        license: "Apache 2.0",
        tasks: &[Task::Light, Task::Chat, Task::Vision, Task::Audio],
        rank: 22,
        files: &[("Q4_K_M", 3_106_738_272), ("Q8_0", 5_048_352_864)],
        extra: 985_654_080,
        about: Key::ai_m_gemma_4_e2b,
        model: Model {
            params: 4_647_450_147.0,
            layers: 35,
            embd: 1536,
            heads: 8,
            vocab: 262_144,
            context: 131_072,
            keys: 3_072,
            window_keys: 6_144,
            window: 512,
            lookup_share: 0.5224,
            ..NONE
        },
    },
    Entry {
        id: "qwen3.5-4b",
        name: "Qwen3.5 4B",
        maker: "Qwen",
        page: "Qwen/Qwen3.5-4B",
        repo: "unsloth/Qwen3.5-4B-GGUF",
        license: "Apache 2.0",
        tasks: &[Task::Chat, Task::Reasoning, Task::Vision, Task::Code],
        rank: 30,
        files: &[("Q4_K_M", 2_740_937_888), ("Q8_0", 4_482_403_488)],
        extra: 672_423_616,
        about: Key::ai_m_qwen35_4b,
        model: Model {
            params: 4_205_751_296.0,
            layers: 32,
            embd: 2560,
            heads: 16,
            vocab: 248_320,
            context: 262_144,
            keys: 16_384,
            state: 52_690_944,
            ..NONE
        },
    },
    Entry {
        id: "gemma-4-e4b",
        name: "Gemma 4 E4B",
        maker: "Google",
        page: "google/gemma-4-E4B-it",
        repo: "unsloth/gemma-4-E4B-it-GGUF",
        license: "Apache 2.0",
        tasks: &[Task::Chat, Task::Vision, Task::Audio],
        rank: 32,
        files: &[("Q4_K_M", 4_977_171_584), ("Q8_0", 8_192_953_472)],
        extra: 990_372_672,
        about: Key::ai_m_gemma_4_e4b,
        model: Model {
            params: 7_518_069_290.0,
            layers: 42,
            embd: 2560,
            heads: 8,
            vocab: 262_144,
            context: 131_072,
            keys: 8_192,
            window_keys: 20_480,
            window: 512,
            lookup_share: 0.3906,
            ..NONE
        },
    },
    Entry {
        id: "llama-3.1-8b",
        name: "Llama 3.1 8B",
        maker: "Meta",
        page: "meta-llama/Llama-3.1-8B-Instruct",
        repo: "bartowski/Meta-Llama-3.1-8B-Instruct-GGUF",
        license: "Llama 3.1",
        tasks: &[Task::Chat],
        rank: 28,
        files: &[("Q4_K_M", 4_920_739_232), ("Q8_0", 8_540_775_840)],
        extra: 0,
        about: Key::ai_m_llama_31_8b,
        model: Model {
            params: 8_030_261_312.0,
            layers: 32,
            embd: 4096,
            heads: 32,
            vocab: 128_256,
            context: 131_072,
            keys: 65_536,
            lookup_share: 0.0601,
            ..NONE
        },
    },
    Entry {
        id: "ministral-3-8b",
        name: "Ministral 3 8B",
        maker: "Mistral AI",
        page: "mistralai/Ministral-3-8B-Instruct-2512",
        repo: "mistralai/Ministral-3-8B-Instruct-2512-GGUF",
        license: "Apache 2.0",
        tasks: &[Task::Chat, Task::Vision],
        rank: 36,
        files: &[("Q4_K_M", 5_198_911_904), ("Q8_0", 9_029_392_800)],
        extra: 858_283_168,
        about: Key::ai_m_ministral_3_8b,
        model: Model {
            params: 8_489_553_920.0,
            layers: 34,
            embd: 4096,
            heads: 32,
            vocab: 131_072,
            context: 262_144,
            keys: 69_632,
            lookup_share: 0.0582,
            ..NONE
        },
    },
    Entry {
        id: "granite-4.2-8b",
        name: "Granite 4.2 8B",
        maker: "IBM",
        page: "ibm-granite/granite-4.2-8b",
        repo: "ibm-granite/granite-4.2-8b-GGUF",
        license: "Apache 2.0",
        tasks: &[Task::Chat, Task::Code, Task::Reasoning],
        rank: 37,
        files: &[("Q4_K_M", 5_347_917_952), ("Q8_0", 9_345_613_952)],
        extra: 0,
        about: Key::ai_m_granite_42_8b,
        model: Model {
            params: 8_791_592_960.0,
            layers: 40,
            embd: 4096,
            heads: 32,
            vocab: 100_352,
            context: 131_072,
            keys: 81_920,
            lookup_share: 0.0433,
            ..NONE
        },
    },
    Entry {
        id: "lfm2.5-8b-a1b",
        name: "LFM2.5 8B-A1B",
        maker: "Liquid AI",
        page: "LiquidAI/LFM2.5-8B-A1B",
        repo: "LiquidAI/LFM2.5-8B-A1B-GGUF",
        license: "LFM 1.0",
        tasks: &[Task::Chat, Task::Light],
        rank: 33,
        files: &[("Q4_K_M", 5_155_564_768), ("Q8_0", 9_010_195_680)],
        extra: 0,
        about: Key::ai_m_lfm25_8b_a1b,
        model: Model {
            params: 8_467_856_832.0,
            layers: 24,
            embd: 2048,
            heads: 32,
            vocab: 128_000,
            context: 128_000,
            keys: 6_144,
            state: 294_912,
            experts: 32,
            experts_used: 4,
            active: 1_685_667_264.0,
            expert_share: 0.9059,
            ..NONE
        },
    },
    Entry {
        id: "qwen3-vl-8b",
        name: "Qwen3-VL 8B",
        maker: "Qwen",
        page: "Qwen/Qwen3-VL-8B-Instruct",
        repo: "Qwen/Qwen3-VL-8B-Instruct-GGUF",
        license: "Apache 2.0",
        tasks: &[Task::Vision],
        rank: 40,
        files: &[("Q4_K_M", 5_027_784_800), ("Q8_0", 8_709_519_456)],
        extra: 752_289_728,
        about: Key::ai_m_qwen3_vl_8b,
        model: Model {
            params: 8_190_735_360.0,
            layers: 36,
            embd: 4096,
            heads: 32,
            vocab: 151_936,
            context: 262_144,
            keys: 73_728,
            lookup_share: 0.0697,
            ..NONE
        },
    },
    Entry {
        id: "qwen3.5-9b",
        name: "Qwen3.5 9B",
        maker: "Qwen",
        page: "Qwen/Qwen3.5-9B",
        repo: "unsloth/Qwen3.5-9B-GGUF",
        license: "Apache 2.0",
        tasks: &[Task::Chat, Task::Reasoning, Task::Vision, Task::Code],
        rank: 45,
        files: &[("Q4_K_M", 5_680_522_464), ("Q8_0", 9_527_502_048)],
        extra: 918_166_080,
        about: Key::ai_m_qwen35_9b,
        model: Model {
            params: 8_953_803_264.0,
            layers: 32,
            embd: 4096,
            heads: 16,
            vocab: 248_320,
            context: 262_144,
            keys: 16_384,
            state: 52_690_944,
            lookup_share: 0.1009,
            ..NONE
        },
    },
    Entry {
        id: "gemma-4-12b",
        name: "Gemma 4 12B",
        maker: "Google",
        page: "google/gemma-4-12B-it",
        repo: "unsloth/gemma-4-12b-it-GGUF",
        license: "Apache 2.0",
        tasks: &[Task::Chat, Task::Reasoning, Task::Vision, Task::Audio],
        rank: 50,
        files: &[("Q4_K_M", 7_121_861_440), ("Q8_0", 12_669_647_680)],
        extra: 175_115_840,
        about: Key::ai_m_gemma_4_12b,
        model: Model {
            params: 11_907_350_576.0,
            layers: 48,
            embd: 3840,
            heads: 16,
            vocab: 262_144,
            context: 262_144,
            keys: 8_192,
            window_keys: 163_840,
            window: 1024,
            ..NONE
        },
    },
    Entry {
        id: "ministral-3-14b",
        name: "Ministral 3 14B",
        maker: "Mistral AI",
        page: "mistralai/Ministral-3-14B-Instruct-2512",
        repo: "mistralai/Ministral-3-14B-Instruct-2512-GGUF",
        license: "Apache 2.0",
        tasks: &[Task::Chat, Task::Vision],
        rank: 49,
        files: &[("Q4_K_M", 8_239_593_024), ("Q8_0", 14_359_836_224)],
        extra: 879_258_784,
        about: Key::ai_m_ministral_3_14b,
        model: Model {
            params: 13_506_073_600.0,
            layers: 40,
            embd: 5120,
            heads: 32,
            vocab: 131_072,
            context: 262_144,
            keys: 81_920,
            lookup_share: 0.0459,
            ..NONE
        },
    },
    Entry {
        id: "gpt-oss-20b",
        name: "gpt-oss 20B",
        maker: "OpenAI",
        page: "openai/gpt-oss-20b",
        repo: "ggml-org/gpt-oss-20b-GGUF",
        license: "Apache 2.0",
        tasks: &[Task::Reasoning, Task::Chat, Task::Code],
        rank: 60,
        files: &[("MXFP4", 12_109_566_624)],
        extra: 0,
        about: Key::ai_m_gpt_oss_20b,
        model: Model {
            params: 20_914_757_184.0,
            layers: 24,
            embd: 2880,
            heads: 64,
            vocab: 201_088,
            context: 131_072,
            keys: 12_288,
            window_keys: 12_288,
            window: 128,
            experts: 32,
            experts_used: 4,
            active: 3_608_307_264.0,
            expert_share: 0.8415,
            lookup_share: 0.0509,
            native: true,
            ..NONE
        },
    },
    Entry {
        id: "devstral-small-2",
        name: "Devstral Small 2 24B",
        maker: "Mistral AI",
        page: "mistralai/Devstral-Small-2-24B-Instruct-2512",
        repo: "unsloth/Devstral-Small-2-24B-Instruct-2512-GGUF",
        license: "Apache 2.0",
        tasks: &[Task::Code],
        rank: 68,
        files: &[("Q4_K_M", 14_334_446_752), ("Q8_0", 25_055_317_152)],
        extra: 0,
        about: Key::ai_m_devstral_small_2,
        model: Model {
            params: 23_572_403_200.0,
            layers: 40,
            embd: 5120,
            heads: 32,
            vocab: 131_072,
            context: 393_216,
            keys: 81_920,
            lookup_share: 0.0263,
            ..NONE
        },
    },
    Entry {
        id: "lfm2.5-24b-a2b",
        name: "LFM2.5 24B-A2B",
        maker: "Liquid AI",
        page: "LiquidAI/LFM2.5-24B-A2B",
        repo: "LiquidAI/LFM2.5-24B-A2B-GGUF",
        license: "LFM 1.0",
        tasks: &[Task::Reasoning, Task::Chat],
        rank: 55,
        files: &[("Q4_K_M", 14_526_258_464), ("Q8_0", 25_493_732_640)],
        extra: 0,
        about: Key::ai_m_lfm25_24b_a2b,
        model: Model {
            params: 23_971_587_712.0,
            layers: 40,
            embd: 2048,
            heads: 32,
            vocab: 128_000,
            context: 131_072,
            keys: 10_240,
            state: 491_520,
            experts: 64,
            experts_used: 4,
            active: 2_454_808_192.0,
            expert_share: 0.9536,
            ..NONE
        },
    },
    Entry {
        id: "gemma-4-26b-a4b",
        name: "Gemma 4 26B-A4B",
        maker: "Google",
        page: "google/gemma-4-26B-A4B-it",
        repo: "unsloth/gemma-4-26B-A4B-it-GGUF",
        license: "Apache 2.0",
        tasks: &[Task::Chat, Task::Reasoning, Task::Vision],
        rank: 66,
        files: &[("Q4_K_M", 16_947_541_728), ("Q8_0", 26_859_861_728)],
        extra: 1_193_058_784,
        about: Key::ai_m_gemma_4_26b_a4b,
        model: Model {
            params: 25_233_142_046.0,
            layers: 30,
            embd: 2816,
            heads: 16,
            vocab: 262_144,
            context: 262_144,
            keys: 10_240,
            window_keys: 102_400,
            window: 1024,
            experts: 128,
            experts_used: 8,
            active: 3_822_527_246.0,
            expert_share: 0.8477,
            ..NONE
        },
    },
    Entry {
        id: "qwen3.8-27b",
        name: "Qwen3.8 27B",
        maker: "Qwen",
        page: "Qwen/Qwen3.8-27B",
        repo: "unsloth/Qwen3.8-27B-GGUF",
        license: "Apache 2.0",
        tasks: &[Task::Chat, Task::Reasoning, Task::Code, Task::Vision],
        rank: 80,
        files: &[("Q4_K_M", 16_564_259_744), ("Q8_0", 29_047_086_048)],
        extra: 927_607_488,
        about: Key::ai_m_qwen38_27b,
        model: Model {
            params: 27_320_697_856.0,
            layers: 64,
            embd: 5120,
            heads: 24,
            vocab: 248_320,
            context: 262_144,
            keys: 32_768,
            state: 156_893_184,
            lookup_share: 0.0432,
            ..NONE
        },
    },
    Entry {
        id: "gemma-4-31b",
        name: "Gemma 4 31B",
        maker: "Google",
        page: "google/gemma-4-31B-it",
        repo: "unsloth/gemma-4-31B-it-GGUF",
        license: "Apache 2.0",
        tasks: &[Task::Chat, Task::Reasoning, Task::Vision],
        rank: 78,
        files: &[("Q4_K_M", 18_323_733_440), ("Q8_0", 32_635_677_632)],
        extra: 1_198_957_024,
        about: Key::ai_m_gemma_4_31b,
        model: Model {
            params: 30_697_345_596.0,
            layers: 60,
            embd: 5376,
            heads: 32,
            vocab: 262_144,
            context: 262_144,
            keys: 40_960,
            window_keys: 409_600,
            window: 1024,
            ..NONE
        },
    },
    Entry {
        id: "glm-4.7-flash",
        name: "GLM-4.7 Flash 30B-A3B",
        maker: "Z.ai",
        page: "zai-org/GLM-4.7-Flash",
        repo: "unsloth/GLM-4.7-Flash-GGUF",
        license: "MIT",
        tasks: &[Task::Code, Task::Reasoning, Task::Chat],
        rank: 64,
        files: &[("Q4_K_M", 18_312_339_808), ("Q8_0", 31_842_799_968)],
        extra: 0,
        about: Key::ai_m_glm_47_flash,
        model: Model {
            params: 29_943_393_920.0,
            layers: 47,
            embd: 2048,
            heads: 20,
            vocab: 154_880,
            context: 202_752,
            keys: 51_136,
            experts: 64,
            experts_used: 4,
            active: 3_579_571_840.0,
            expert_share: 0.9162,
            lookup_share: 0.0097,
            ..NONE
        },
    },
    Entry {
        id: "qwen3-coder-30b",
        name: "Qwen3-Coder 30B-A3B",
        maker: "Qwen",
        page: "Qwen/Qwen3-Coder-30B-A3B-Instruct",
        repo: "unsloth/Qwen3-Coder-30B-A3B-Instruct-GGUF",
        license: "Apache 2.0",
        tasks: &[Task::Code],
        rank: 67,
        files: &[("Q4_K_M", 18_556_689_568), ("Q8_0", 32_483_935_392)],
        extra: 0,
        about: Key::ai_m_qwen3_coder_30b,
        model: Model {
            params: 30_532_122_624.0,
            layers: 48,
            embd: 2048,
            heads: 32,
            vocab: 151_936,
            context: 262_144,
            keys: 49_152,
            experts: 128,
            experts_used: 8,
            active: 3_041_867_776.0,
            expert_share: 0.9462,
            lookup_share: 0.0094,
            ..NONE
        },
    },
    Entry {
        id: "qwen4-35b-a3b",
        name: "Qwen4 35B-A3B",
        maker: "Qwen",
        page: "Qwen/Qwen4-35B-A3B",
        repo: "ggml-org/Qwen4-35B-A3B-GGUF",
        license: "Apache 2.0",
        tasks: &[Task::Chat, Task::Reasoning, Task::Code, Task::Vision],
        rank: 84,
        files: &[("Q4_K_M", 32_897_838_496), ("Q8_0", 49_003_965_856)],
        extra: 614_194_208,
        about: Key::ai_m_qwen4_35b_a3b,
        model: Model {
            params: 55_518_065_792.0,
            layers: 40,
            embd: 2048,
            heads: 16,
            vocab: 248_320,
            context: 1_048_576,
            keys: 10_240,
            state: 65_863_680,
            experts: 256,
            experts_used: 8,
            active: 3_323_425_920.0,
            expert_share: 0.551,
            lookup_share: 0.3667,
            ..NONE
        },
    },
    Entry {
        id: "mixtral-8x7b",
        name: "Mixtral 8x7B",
        maker: "Mistral AI",
        page: "mistralai/Mixtral-8x7B-Instruct-v0.1",
        repo: "mradermacher/Mixtral-8x7B-Instruct-v0.1-GGUF",
        license: "Apache 2.0",
        tasks: &[Task::Chat],
        rank: 44,
        files: &[("Q4_K_M", 28_448_468_384), ("Q8_0", 49_626_320_288)],
        extra: 0,
        about: Key::ai_m_mixtral_8x7b,
        model: Model {
            params: 46_702_792_704.0,
            layers: 32,
            embd: 4096,
            heads: 32,
            vocab: 32_000,
            context: 32_768,
            keys: 65_536,
            experts: 8,
            experts_used: 2,
            active: 12_748_853_248.0,
            expert_share: 0.9598,
            lookup_share: 0.0026,
            ..NONE
        },
    },
    Entry {
        id: "llama-3.3-70b",
        name: "Llama 3.3 70B",
        maker: "Meta",
        page: "meta-llama/Llama-3.3-70B-Instruct",
        repo: "unsloth/Llama-3.3-70B-Instruct-GGUF",
        license: "Llama 3.3",
        tasks: &[Task::Chat],
        rank: 70,
        files: &[("Q4_K_M", 42_520_398_432), ("Q8_0", 74_975_054_240)],
        extra: 0,
        about: Key::ai_m_llama_33_70b,
        model: Model {
            params: 70_553_706_560.0,
            layers: 80,
            embd: 8192,
            heads: 64,
            vocab: 128_256,
            context: 131_072,
            keys: 163_840,
            lookup_share: 0.0139,
            ..NONE
        },
    },
    Entry {
        id: "qwen3-coder-next",
        name: "Qwen3-Coder Next 80B-A3B",
        maker: "Qwen",
        page: "Qwen/Qwen3-Coder-Next",
        repo: "unsloth/Qwen3-Coder-Next-GGUF",
        license: "Apache 2.0",
        tasks: &[Task::Code],
        rank: 86,
        files: &[("Q4_K_M", 48_528_320_544), ("Q8_0", 84_812_255_584)],
        extra: 0,
        about: Key::ai_m_qwen3_coder_next,
        model: Model {
            params: 79_674_391_296.0,
            layers: 48,
            embd: 2048,
            heads: 16,
            vocab: 151_936,
            context: 262_144,
            keys: 12_288,
            state: 79_036_416,
            experts: 512,
            experts_used: 10,
            active: 3_563_764_480.0,
            expert_share: 0.9647,
            lookup_share: 0.0036,
            ..NONE
        },
    },
    Entry {
        id: "gpt-oss-120b",
        name: "gpt-oss 120B",
        maker: "OpenAI",
        page: "openai/gpt-oss-120b",
        repo: "ggml-org/gpt-oss-120b-GGUF",
        license: "Apache 2.0",
        tasks: &[Task::Reasoning, Task::Chat, Task::Code],
        rank: 88,
        files: &[("MXFP4", 63_387_346_208)],
        extra: 0,
        about: Key::ai_m_gpt_oss_120b,
        model: Model {
            params: 116_829_156_672.0,
            layers: 36,
            embd: 2880,
            heads: 64,
            vocab: 201_088,
            context: 131_072,
            keys: 18_432,
            window_keys: 18_432,
            window: 128,
            experts: 128,
            experts_used: 4,
            active: 5_132_849_472.0,
            expert_share: 0.9637,
            lookup_share: 0.0097,
            native: true,
            ..NONE
        },
    },
    Entry {
        id: "mistral-small-4",
        name: "Mistral Small 4 119B",
        maker: "Mistral AI",
        page: "mistralai/Mistral-Small-4-119B-2603",
        repo: "bartowski/mistralai_Mistral-Small-4-119B-2603-GGUF",
        license: "Apache 2.0",
        tasks: &[Task::Chat, Task::Reasoning, Task::Code, Task::Vision],
        rank: 89,
        files: &[("Q4_K_M", 72_636_771_776), ("Q8_0", 126_472_990_400)],
        extra: 857_078_016,
        about: Key::ai_m_mistral_small_4,
        model: Model {
            params: 118_972_826_624.0,
            layers: 36,
            embd: 4096,
            heads: 32,
            vocab: 131_072,
            context: 1_048_576,
            keys: 20_736,
            experts: 128,
            experts_used: 4,
            active: 6_095_717_376.0,
            expert_share: 0.9667,
            lookup_share: 0.0042,
            ..NONE
        },
    },
    Entry {
        id: "glm-5.3-flash",
        name: "GLM-5.3 Flash 320B",
        maker: "Z.ai",
        page: "zai-org/GLM-5.3-Flash",
        repo: "unsloth/GLM-5.3-Flash-GGUF",
        license: "MIT",
        tasks: &[Task::Reasoning, Task::Code, Task::Chat, Task::Vision],
        rank: 95,
        files: &[("Q4_K_XL", 199_707_321_472), ("Q8_0", 340_981_966_208)],
        extra: 1_128_047_296,
        about: Key::ai_m_glm_53_flash,
        model: Model {
            params: 320_759_404_382.0,
            layers: 45,
            embd: 4096,
            heads: 64,
            vocab: 154_880,
            context: 1_048_576,
            keys: 11_264,
            experts: 288,
            experts_used: 8,
            active: 17_128_494_942.0,
            expert_share: 0.9507,
            lookup_share: 0.0034,
            ..NONE
        },
    },
    Entry {
        id: "deepseek-v4.1-flash",
        name: "DeepSeek V4.1 Flash",
        maker: "DeepSeek",
        page: "deepseek-ai/DeepSeek-V4.1-Flash",
        repo: "unsloth/DeepSeek-V4.1-Flash-1214-GGUF",
        license: "MIT",
        tasks: &[Task::Reasoning, Task::Code, Task::Chat, Task::Vision],
        rank: 97,
        files: &[("Q4_K_XL", 506_851_760_870)],
        extra: 971_004_064,
        about: Key::ai_m_deepseek_v41_flash,
        model: Model {
            params: 748_494_643_824.0,
            layers: 40,
            embd: 5120,
            heads: 64,
            vocab: 129_280,
            context: 1_048_576,
            keys: 40_960,
            experts: 384,
            experts_used: 6,
            active: 16_130_547_824.0,
            expert_share: 0.5698,
            lookup_share: 0.4135,
            native: true,
            ..NONE
        },
    },
    Entry {
        id: "hy-mt3-1.8b",
        name: "Hy-MT3 1.8B",
        maker: "Tencent",
        page: "tencent/Hy-MT3-1.8B",
        repo: "tencent/Hy-MT3-1.8B-GGUF",
        license: "Apache 2.0",
        tasks: &[Task::Translation, Task::Light],
        rank: 25,
        files: &[("Q4_K_M", 1_348_432_160), ("Q8_0", 1_908_528_448)],
        extra: 0,
        about: Key::ai_m_hy_mt3_18b,
        model: Model {
            params: 1_791_080_448.0,
            layers: 32,
            embd: 2048,
            heads: 16,
            vocab: 120_818,
            context: 262_144,
            keys: 32_768,
            ..NONE
        },
    },
    Entry {
        id: "hy-mt3-7b",
        name: "Hy-MT3 7B",
        maker: "Tencent",
        page: "tencent/Hy-MT3-7B",
        repo: "tencent/Hy-MT3-7B-GGUF",
        license: "Apache 2.0",
        tasks: &[Task::Translation],
        rank: 48,
        files: &[("Q4_K_M", 5_145_531_232), ("Q8_0", 8_725_748_608)],
        extra: 0,
        about: Key::ai_m_hy_mt3_7b,
        model: Model {
            params: 7_504_568_320.0,
            layers: 32,
            embd: 4096,
            heads: 32,
            vocab: 128_167,
            context: 262_144,
            keys: 65_536,
            ..NONE
        },
    },
    Entry {
        id: "translategemma-12b",
        name: "TranslateGemma 12B",
        maker: "Google",
        page: "google/translategemma-12b-it",
        repo: "mradermacher/translategemma-12b-it-GGUF",
        license: "Gemma",
        tasks: &[Task::Translation],
        rank: 56,
        files: &[("Q4_K_M", 7_300_794_112), ("Q8_0", 12_510_228_352)],
        extra: 0,
        about: Key::ai_m_translategemma_12b,
        model: Model {
            params: 11_766_034_176.0,
            layers: 48,
            embd: 3840,
            heads: 16,
            vocab: 262_208,
            context: 131_072,
            keys: 32_768,
            window_keys: 163_840,
            window: 1024,
            ..NONE
        },
    },
    Entry {
        id: "hy-mt3-30b",
        name: "Hy-MT3 30B-A3B",
        maker: "Tencent",
        page: "tencent/Hy-MT3-30B-A3B",
        repo: "tencent/Hy-MT3-30B-A3B-GGUF",
        license: "Apache 2.0",
        tasks: &[Task::Translation],
        rank: 75,
        files: &[("Q4_K_M", 19_502_694_048), ("Q8_0", 32_791_821_792)],
        extra: 0,
        about: Key::ai_m_hy_mt3_30b,
        model: Model {
            params: 30_064_725_888.0,
            layers: 48,
            embd: 2048,
            heads: 32,
            vocab: 120_832,
            context: 262_144,
            keys: 49_152,
            experts: 128,
            experts_used: 8,
            active: 3_204_403_072.0,
            expert_share: 0.8802,
            lookup_share: 0.0254,
            ..NONE
        },
    },
    Entry {
        id: "qwen3-asr-1.7b",
        name: "Qwen3-ASR 1.7B",
        maker: "Qwen",
        page: "Qwen/Qwen3-ASR-1.7B",
        repo: "ggml-org/Qwen3-ASR-1.7B-GGUF",
        license: "Apache 2.0",
        tasks: &[Task::Audio],
        rank: 41,
        files: &[("Q8_0", 2_165_035_232)],
        extra: 355_709_376,
        about: Key::ai_m_qwen3_asr_17b,
        model: Model {
            params: 2_031_739_904.0,
            layers: 28,
            embd: 2048,
            heads: 16,
            vocab: 151_936,
            context: 65_536,
            keys: 57_344,
            lookup_share: 0.1531,
            ..NONE
        },
    },
];

#[cfg(test)]
mod tests {
    use super::super::calc::Target;
    use super::*;
    use crate::core::llm::{quant, Setup};

    #[test]
    fn the_list_is_consistent() {
        let mut ids: Vec<_> = MODELS.iter().map(|m| m.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), MODELS.len(), "repeated id");
        for m in &MODELS {
            let s = &m.model;
            assert!(!m.tasks.is_empty() && (1..=100).contains(&m.rank), "{}", m.id);
            assert!(m.page.split('/').count() == 2 && m.repo.split('/').count() == 2, "{}", m.id);
            assert!(s.layers > 0 && s.embd > 0 && s.heads > 0 && s.keys > 0 && s.context >= 32_768, "{}", m.id);
            assert!(m.files.windows(2).all(|f| f[0].1 < f[1].1), "{}", m.id);
            // The size of each file agrees with its format, except where the format mixes others.
            for (name, bytes) in m.files {
                let bits = *bytes as f64 * 8.0 / s.params;
                let usual = quant(name).map_or(4.4, |q| q.bits);
                assert!((bits / usual - 1.0).abs() < 0.25, "{} {name}: {bits:.2} bits", m.id);
            }
            assert_eq!(s.is_moe(), s.experts > 0, "{}", m.id);
            assert!(s.expert_share + s.lookup_share < 1.0, "{}", m.id);
            // Between a fiftieth and a third of a mixture works on each token; in the others, all of it does.
            let part = s.active / s.params;
            assert!(if s.is_moe() { (0.02..0.34).contains(&part) } else { part == 0.0 }, "{}: {part}", m.id);
            // Every name that the calculator doesn't know belongs to a file that exists.
            assert!(!s.native || m.files.iter().all(|(q, _)| quant(q).is_none()), "{}", m.id);
        }
    }

    #[test]
    fn the_size_comes_from_the_real_file_when_there_is_one() {
        let m = find("llama-3.1-8b").unwrap();
        let t = Target::from(m);
        let (q4, exact) = t.bytes("Q4_K_M").unwrap();
        assert!(exact && (q4 - 4.92e9).abs() < 0.01e9);
        let (q6, exact) = t.bytes("Q6_K").unwrap();
        assert!(!exact && (6.4e9..6.8e9).contains(&q6));
        assert!(t.bytes("Q9_X").is_none() && find("nothing").is_none());
        // 8 GB cards run it whole, with 8K of conversation.
        let need = m.model.need(q4, &Setup::default());
        assert!((6.0e9..7.0e9).contains(&(need.total as f64)), "{need:?}");
    }

    #[test]
    fn a_mixture_says_how_much_of_it_works_on_each_token() {
        // The page of OpenAI: "117B parameters with 5.1B active" and "21B parameters with 3.6B active".
        let of = |id: &str| {
            let m = &find(id).unwrap().model;
            ((m.params / 1e9 * 10.0).round() / 10.0, (m.active / 1e9 * 10.0).round() / 10.0)
        };
        assert_eq!((of("gpt-oss-120b"), of("gpt-oss-20b")), ((116.8, 5.1), (20.9, 3.6)));
        // Mixtral: 12.9 billion of 46.7, as in its paper, without the table that is only looked up.
        assert_eq!(of("mixtral-8x7b"), (46.7, 12.7));
    }

    #[test]
    fn crosses_the_list_with_the_pc() {
        let ram = Room { bytes: 12.0 * GB, gbps: 41.0 };
        let on = |gb: f64| {
            let gpu = (gb > 0.0).then_some(Room { bytes: gb * GB, gbps: 400.0 });
            MODELS.iter().map(|e| card(e, gpu, ram)).collect::<Vec<_>>()
        };
        let fit = |list: &[Card], id: &str| {
            let c = list.iter().find(|c| c.id == id).unwrap();
            (c.files[c.best].quant.clone(), c.files[c.best].plan.fit)
        };
        let (small, large, none) = (on(5.9), on(23.0), on(0.0));
        assert_eq!(fit(&small, "llama-3.2-3b"), ("Q8_0".into(), Fit::Gpu));
        assert_eq!(fit(&small, "llama-3.1-8b"), ("Q4_K_M".into(), Fit::Split));
        assert_eq!(fit(&large, "llama-3.1-8b"), ("Q8_0".into(), Fit::Gpu));
        assert_eq!(fit(&small, "llama-3.3-70b").1, Fit::No);
        assert_eq!(fit(&none, "llama-3.2-3b").1, Fit::Ram);
        // The eyes of the model also take their part of the card.
        let e = find("qwen3-vl-8b").unwrap();
        let room = Some(Room { bytes: 7.0 * GB, gbps: 400.0 });
        assert!(e.cells(true, room, ram)[0].plan.on_gpu < e.cells(false, room, ram)[0].plan.on_gpu + 1);
    }
}
