//! Orientação por driver. Casa pelo começo do nome do arquivo, em minúsculas.

const RULES: &[(&[&str], &str)] = &[
    (
        &["nvlddmkm", "nvpcf"],
        "Driver de vídeo NVIDIA. Atualize o driver; se o problema começou depois de uma atualização, volte à versão \
         anterior. No Painel da NVIDIA, teste o modo de energia \"Preferência por desempenho máximo\".",
    ),
    (
        &["amdkmdag", "atikmdag", "amdkmpfd"],
        "Driver de vídeo AMD. Atualize o Adrenalin com a opção de instalação limpa e desative as sobreposições de gravação.",
    ),
    (&["igdkmd", "igfx"], "Driver de vídeo Intel. Atualize pelo site da Intel ou do fabricante do notebook."),
    (
        &["dxgkrnl", "dxgmms", "win32kfull", "win32kbase"],
        "Núcleo gráfico do Windows. Costuma refletir o driver de vídeo: atualize-o e teste com o HAGS ligado e desligado.",
    ),
    (
        &["ndis", "tcpip", "netwtw", "netwbw", "rt640x64", "rtwlan", "e1", "e2", "killer", "bcmwl", "athw", "qcamain", "mtkwl"],
        "Rede. Atualize o driver da placa de rede ou do Wi-Fi. Teste com o Wi-Fi desligado para confirmar a origem.",
    ),
    (
        &["storport", "stornvme", "storahci", "iastor", "iastorac", "iastorvd", "amd_raid", "rcraid"],
        "Armazenamento. Atualize o firmware do SSD e o driver do controlador. Desative a economia de energia PCIe no plano atual.",
    ),
    (
        &["acpi"],
        "Gerenciamento de energia da placa-mãe. Atualize a BIOS e teste o plano de energia Alto Desempenho. Em notebooks, \
         o monitor de bateria também gera essas chamadas.",
    ),
    (
        &["hdaudbus", "portcls", "rtkvhd", "nahimic", "usbaudio", "ctaud", "ks"],
        "Áudio. Atualize o driver de som e remova melhorias de áudio como Nahimic ou Dolby para testar.",
    ),
    (
        &["usbport", "usbxhci", "usbhub", "ucx", "wdf01000", "xusb", "hidusb"],
        "USB. Desconecte dispositivos um por um para achar o responsável e atualize o driver do chipset.",
    ),
    (&["intelppm", "amdppm", "processr"], "Energia do processador. Teste o plano Alto Desempenho, que reduz a troca de estados da CPU."),
    (&["bthport", "bthusb", "ibtusb"], "Bluetooth. Atualize o driver ou desligue o Bluetooth para testar."),
    (
        &["easyanticheat", "vgk", "bedaisy", "faceit"],
        "Anti-cheat em modo kernel. Só pesa com o jogo aberto; não há ajuste além de manter o jogo atualizado.",
    ),
    (
        &["ntoskrnl", "ntkrnlmp", "hal"],
        "Núcleo do Windows. Em geral reflete temporizadores e outros drivers. Se for o pior da lista, atualize BIOS e chipset.",
    ),
];

pub fn hint(name: &str) -> Option<&'static str> {
    let n = name.to_lowercase();
    RULES.iter().find(|(keys, _)| keys.iter().any(|k| n.starts_with(k))).map(|(_, h)| *h)
}
