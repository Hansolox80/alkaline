//! Códigos de tela azul em português. Causas e passos seguem a documentação da Microsoft e a prática de suporte.

pub struct Code {
    pub code: u32,
    pub name: &'static str,
    pub what: &'static str,
    pub group: Group,
}

/// Grupos com causas e passos em comum.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Group {
    Memory,
    Driver,
    Video,
    Disk,
    Hardware,
    Latency,
    System,
    Power,
}

impl Group {
    pub fn causes(self) -> &'static [&'static str] {
        match self {
            Self::Memory => &[
                "RAM instável: XMP ou EXPO agressivo demais, módulo com defeito ou mal encaixado",
                "Driver que escreve em memória alheia",
                "Arquivos do Windows corrompidos",
            ],
            Self::Driver => &[
                "Driver com defeito, antigo ou incompatível",
                "Antivírus, anti-cheat ou programa que instala driver",
                "RAM instável",
            ],
            Self::Video => &[
                "Driver de vídeo com defeito ou atualização malsucedida",
                "Overclock ou undervolt instável na GPU",
                "GPU superaquecendo, com alimentação fraca ou mal encaixada",
            ],
            Self::Disk => &[
                "SSD ou HD com erros, cabo SATA solto ou NVMe mal encaixado",
                "Sistema de arquivos corrompido",
                "Firmware do SSD desatualizado",
            ],
            Self::Hardware => &[
                "Overclock ou undervolt instável na CPU",
                "CPU superaquecendo ou alimentação insuficiente",
                "Defeito em CPU, placa-mãe ou dispositivo PCIe",
            ],
            Self::Latency => &[
                "Driver que segura a CPU por tempo demais, em geral de armazenamento, rede ou vídeo",
                "Firmware do SSD ou BIOS desatualizados",
                "CPU travada por overclock instável",
            ],
            Self::System => &["Arquivos do Windows corrompidos", "Atualização interrompida", "Disco com erros"],
            Self::Power => &[
                "Driver que não respondeu ao suspender ou ligar",
                "BIOS desatualizada",
                "Dispositivo USB que não aceita economia de energia",
            ],
        }
    }

    pub fn steps(self) -> &'static [&'static str] {
        match self {
            Self::Memory => &[
                "Desative XMP ou EXPO na BIOS e use o PC por alguns dias",
                "Rode o Teste de RAM do alkaline e, se houver erro, teste um módulo por vez",
                "Execute sfc /scannow em um terminal como Admin",
            ],
            Self::Driver => &[
                "Atualize ou reverta o driver apontado, se houver um",
                "Remova programas instalados pouco antes da primeira falha",
                "Rode o Teste de RAM para descartar memória instável",
            ],
            Self::Video => &[
                "Reinstale o driver de vídeo com a opção de instalação limpa",
                "Volte clocks e tensão da GPU ao padrão",
                "Confira as temperaturas no Stress test e, em PC de mesa, os cabos de energia da placa",
            ],
            Self::Disk => &[
                "Veja a saúde do disco na aba Discos e faça backup se houver alerta",
                "Execute chkdsk C: /scan em um terminal como Admin",
                "Atualize o firmware do SSD pelo programa do fabricante",
            ],
            Self::Hardware => &[
                "Volte a CPU ao padrão de fábrica na BIOS, sem overclock nem undervolt",
                "Atualize a BIOS, principalmente em Intel de 13ª e 14ª geração",
                "Rode o Stress Test observando temperatura e novos registros WHEA",
            ],
            Self::Latency => &[
                "Rode o Detector de latência DPC para achar o driver lento",
                "Atualize os drivers de chipset e armazenamento e o firmware do SSD",
                "Remova dispositivos USB conectados pouco antes da falha",
            ],
            Self::System => &[
                "Execute DISM /Online /Cleanup-Image /RestoreHealth e depois sfc /scannow",
                "Instale as atualizações pendentes do Windows",
                "Verifique a saúde do disco na aba Discos",
            ],
            Self::Power => &[
                "Atualize BIOS, chipset e driver de vídeo",
                "Desative a suspensão seletiva USB no plano de energia",
                "Teste sem dispositivos USB externos",
            ],
        }
    }
}

use Group::*;

const CODES: &[Code] = &[
    c(0x0A, "IRQL_NOT_LESS_OR_EQUAL", "Um driver acessou memória inválida em um momento proibido.", Driver),
    c(0x18, "REFERENCE_BY_POINTER", "Um driver contou errado as referências a um objeto do sistema.", Driver),
    c(0x19, "BAD_POOL_HEADER", "A memória interna do kernel foi corrompida.", Memory),
    c(0x1A, "MEMORY_MANAGEMENT", "O gerenciador de memória encontrou dados corrompidos.", Memory),
    c(0x1E, "KMODE_EXCEPTION_NOT_HANDLED", "Um programa do kernel gerou um erro que ninguém tratou.", Driver),
    c(0x24, "NTFS_FILE_SYSTEM", "Falha no sistema de arquivos do disco.", Disk),
    c(0x3B, "SYSTEM_SERVICE_EXCEPTION", "Erro ao passar de um programa para o núcleo do Windows.", Driver),
    c(0x3D, "INTERRUPT_EXCEPTION_NOT_HANDLED", "Um driver falhou ao atender uma interrupção.", Driver),
    c(0x44, "MULTIPLE_IRP_COMPLETE_REQUESTS", "Um driver concluiu duas vezes a mesma operação.", Driver),
    c(
        0x50,
        "PAGE_FAULT_IN_NONPAGED_AREA",
        "O sistema procurou dados em um endereço de memória que não existe.",
        Memory,
    ),
    c(0x74, "BAD_SYSTEM_CONFIG_INFO", "O registro do Windows ou os dados de inicialização estão corrompidos.", System),
    c(0x77, "KERNEL_STACK_INPAGE_ERROR", "O Windows não conseguiu ler dados do kernel no arquivo de paginação.", Disk),
    c(0x7A, "KERNEL_DATA_INPAGE_ERROR", "O disco falhou ao entregar dados do kernel.", Disk),
    c(0x7B, "INACCESSIBLE_BOOT_DEVICE", "O Windows perdeu acesso ao disco de inicialização.", Disk),
    c(
        0x7E,
        "SYSTEM_THREAD_EXCEPTION_NOT_HANDLED",
        "Uma tarefa do sistema gerou um erro não tratado, em geral em um driver.",
        Driver,
    ),
    c(0x7F, "UNEXPECTED_KERNEL_MODE_TRAP", "A CPU gerou um erro que o kernel não esperava.", Hardware),
    c(0x80, "NMI_HARDWARE_FAILURE", "O hardware sinalizou uma falha grave.", Hardware),
    c(0x8E, "KERNEL_MODE_EXCEPTION_NOT_HANDLED", "Erro não tratado no kernel.", Driver),
    c(0x9F, "DRIVER_POWER_STATE_FAILURE", "Um driver travou ao suspender, ligar ou economizar energia.", Power),
    c(0xA0, "INTERNAL_POWER_ERROR", "Falha interna no gerenciamento de energia.", Power),
    c(0xBE, "ATTEMPTED_WRITE_TO_READONLY_MEMORY", "Um driver tentou gravar em memória protegida.", Driver),
    c(0xC1, "SPECIAL_POOL_DETECTED_MEMORY_CORRUPTION", "Um driver gravou fora da área de memória dele.", Driver),
    c(0xC2, "BAD_POOL_CALLER", "Um driver usou a memória do kernel de forma incorreta.", Driver),
    c(0xC4, "DRIVER_VERIFIER_DETECTED_VIOLATION", "O verificador de drivers encontrou um driver defeituoso.", Driver),
    c(0xC5, "DRIVER_CORRUPTED_EXPOOL", "Um driver corrompeu a memória do kernel.", Driver),
    c(0xCA, "PNP_DETECTED_FATAL_ERROR", "Erro grave ao reconhecer um dispositivo.", Driver),
    c(
        0xCE,
        "DRIVER_UNLOADED_WITHOUT_CANCELLING_PENDING_OPERATIONS",
        "Um driver foi removido com trabalho pendente.",
        Driver,
    ),
    c(0xD1, "DRIVER_IRQL_NOT_LESS_OR_EQUAL", "Um driver acessou memória inválida em um momento proibido.", Driver),
    c(0xD5, "DRIVER_PAGE_FAULT_IN_FREED_SPECIAL_POOL", "Um driver usou memória que já havia liberado.", Driver),
    c(0xDA, "SYSTEM_PTE_MISUSE", "Um driver usou tabelas de memória de forma incorreta.", Driver),
    c(0xEA, "THREAD_STUCK_IN_DEVICE_DRIVER", "O driver de vídeo entrou em laço infinito.", Video),
    c(0xEF, "CRITICAL_PROCESS_DIED", "Um processo essencial do Windows foi encerrado.", System),
    c(0xF4, "CRITICAL_OBJECT_TERMINATION", "Um processo essencial parou, muitas vezes por falha no disco.", Disk),
    c(0xF7, "DRIVER_OVERRAN_STACK_BUFFER", "Um driver ultrapassou o limite da própria memória.", Driver),
    c(0xFC, "ATTEMPTED_EXECUTE_OF_NOEXECUTE_MEMORY", "Um driver tentou executar dados como se fossem código.", Driver),
    c(0x101, "CLOCK_WATCHDOG_TIMEOUT", "Um núcleo da CPU parou de responder.", Hardware),
    c(0x109, "CRITICAL_STRUCTURE_CORRUPTION", "O Windows detectou alteração indevida no núcleo.", Memory),
    c(0x10D, "WDF_VIOLATION", "Um driver violou as regras da plataforma do Windows.", Driver),
    c(0x10E, "VIDEO_MEMORY_MANAGEMENT_INTERNAL", "Falha no gerenciamento da memória de vídeo.", Video),
    c(0x113, "VIDEO_DXGKRNL_FATAL_ERROR", "Erro grave no núcleo gráfico do Windows.", Video),
    c(0x116, "VIDEO_TDR_FAILURE", "A placa de vídeo travou e não voltou a responder.", Video),
    c(0x117, "VIDEO_TDR_TIMEOUT_DETECTED", "A placa de vídeo demorou demais e foi reiniciada.", Video),
    c(0x119, "VIDEO_SCHEDULER_INTERNAL_ERROR", "O agendador de vídeo encontrou um erro grave.", Video),
    c(0x122, "WHEA_INTERNAL_ERROR", "Falha ao registrar um erro de hardware.", Hardware),
    c(0x124, "WHEA_UNCORRECTABLE_ERROR", "O hardware informou um erro que não pôde ser corrigido.", Hardware),
    c(
        0x12B,
        "FAULTY_HARDWARE_CORRUPTED_PAGE",
        "Foi encontrado um bit alterado na memória, sinal típico de RAM com defeito.",
        Memory,
    ),
    c(0x133, "DPC_WATCHDOG_VIOLATION", "Um driver segurou a CPU por tempo demais.", Latency),
    c(0x139, "KERNEL_SECURITY_CHECK_FAILURE", "O kernel detectou uma estrutura de dados corrompida.", Driver),
    c(0x13A, "KERNEL_MODE_HEAP_CORRUPTION", "A memória dinâmica do kernel foi corrompida.", Driver),
    c(0x141, "VIDEO_ENGINE_TIMEOUT_DETECTED", "Um motor da placa de vídeo parou de responder.", Video),
    c(0x144, "BUGCODE_USB3_DRIVER", "Falha no controlador ou em um dispositivo USB 3.", Driver),
    c(0x14F, "PDC_WATCHDOG_TIMEOUT", "Um componente travou a saída da suspensão.", Power),
    c(0x154, "UNEXPECTED_STORE_EXCEPTION", "O armazenamento de memória falhou, em geral por causa do SSD.", Disk),
    c(0x15F, "CONNECTED_STANDBY_WATCHDOG_TIMEOUT_LIVEDUMP", "Um driver atrapalhou o modo de espera.", Power),
    c(0x16F, "FLTMGR_FILE_SYSTEM", "Falha em um filtro de arquivos, como antivírus ou backup.", Driver),
    c(0x17E, "MICROCODE_REVISION_MISMATCH", "Núcleos da CPU com versões diferentes de microcódigo.", Hardware),
    c(
        0x192,
        "KERNEL_AUTO_BOOST_LOCK_ACQUISITION_WITH_RAISED_IRQL",
        "Um driver usou um bloqueio em momento proibido.",
        Driver,
    ),
    c(0x193, "VIDEO_DXGKRNL_LIVEDUMP", "O núcleo gráfico registrou um problema sem derrubar o sistema.", Video),
    c(0x1A8, "PROCESSOR_DRIVER_INTERNAL", "Falha no driver de energia do processador.", Hardware),
    c(0x1CA, "SYNTHETIC_WATCHDOG_TIMEOUT", "O sistema inteiro parou de responder.", Hardware),
    c(0x1E3, "INVALID_THREAD_AFFINITY_STATE", "Um driver usou os núcleos da CPU de forma incorreta.", Driver),
    c(0xC000021A, "WINLOGON_FATAL_ERROR", "Um componente essencial de logon foi encerrado.", System),
];

const fn c(code: u32, name: &'static str, what: &'static str, group: Group) -> Code {
    Code { code, name, what, group }
}

pub fn lookup(code: u32) -> Option<&'static Code> {
    // 0x1000007E é a variante de minidump de 0x7E.
    let base = if code >> 28 == 1 { code & 0x0FFF_FFFF } else { code };
    CODES.iter().find(|c| c.code == base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sem_codigos_repetidos() {
        for (i, a) in CODES.iter().enumerate() {
            assert!(CODES[i + 1..].iter().all(|b| b.code != a.code), "{:#x}", a.code);
        }
    }

    #[test]
    fn variante_de_minidump() {
        assert_eq!(lookup(0x1000007E).unwrap().name, "SYSTEM_THREAD_EXCEPTION_NOT_HANDLED");
        assert_eq!(lookup(0x116).unwrap().group, Group::Video);
        assert!(lookup(0xDEAD).is_none());
    }
}
