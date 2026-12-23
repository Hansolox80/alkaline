//! Códigos de problema do Gerenciador de Dispositivos, com o que fazer em cada caso.

/// `(o que houve, o que fazer)`.
pub fn explain(code: u32) -> (&'static str, &'static str) {
    match code {
        1 => ("Sem driver configurado", "Instale o driver do fabricante."),
        3 => (
            "Driver corrompido ou falta de memória",
            "Feche programas e, se continuar, reinstale o driver do fabricante.",
        ),
        9 => (
            "O dispositivo se identifica de forma inválida",
            "Costuma ser defeito do aparelho ou da placa. Teste em outra porta ou outro PC.",
        ),
        10 => ("O dispositivo não iniciou", "Atualize o driver. Se for USB, troque a porta e o cabo."),
        12 | 16 | 34 | 36 => {
            ("Conflito de recursos com outro dispositivo", "Atualize a BIOS e o chipset, ou mude a placa de slot.")
        }
        14 => ("Falta reiniciar o PC", "Reinicie o Windows para concluir a instalação."),
        18 | 37 | 39 | 40 | 41 => ("O driver está danificado", "Reinstale o driver baixado do site do fabricante."),
        19 => (
            "O registro deste dispositivo está danificado",
            "No Gerenciador de Dispositivos, desinstale e procure alterações de hardware.",
        ),
        21 | 47 => ("O dispositivo está sendo removido", "Desconecte e conecte de novo, ou reinicie o PC."),
        22 => ("Desativado", "Alguém desativou este dispositivo. Ative no Gerenciador de Dispositivos se fizer falta."),
        24 => ("O dispositivo não respondeu", "Confira o encaixe e o cabo. Se foi retirado, não há o que corrigir."),
        28 => {
            ("Sem driver instalado", "Instale o driver do fabricante ou procure em Atualizações opcionais do Windows.")
        }
        29 => ("Desligado na BIOS", "Ative o dispositivo na BIOS se quiser usá-lo."),
        31 => ("O Windows não conseguiu carregar o driver", "Reinstale o driver do fabricante."),
        32 => ("O serviço do driver está desativado", "Reinstale o driver do fabricante."),
        33 | 35 => ("A BIOS não informa os recursos do dispositivo", "Atualize a BIOS da placa-mãe."),
        38 | 42 | 44 | 54 => ("O driver travou ou ficou duplicado", "Reinicie o PC."),
        43 => (
            "O dispositivo relatou uma falha",
            "Reinicie o PC. Se continuar, reinstale o driver; em USB, troque a porta e o cabo.",
        ),
        46 => ("O Windows está desligando", "Não há o que corrigir."),
        48 => ("Driver bloqueado pelo Windows", "Esta versão tem falhas conhecidas. Instale uma versão mais nova."),
        49 => ("O registro do Windows está cheio", "Remova dispositivos antigos em USB e COM e reinicie."),
        50 | 56 => ("O Windows ainda está configurando o dispositivo", "Espere um pouco. Se continuar, reinicie o PC."),
        51 => ("Esperando outro dispositivo", "Corrija primeiro os outros dispositivos com erro."),
        52 => (
            "Driver sem assinatura digital",
            "O Windows não carrega drivers sem assinatura. Baixe a versão oficial do fabricante.",
        ),
        53 => ("Reservado para depuração do Windows", "Não há o que corrigir em um PC de uso comum."),
        55 => ("Bloqueado enquanto a sessão está travada", "Desbloqueie o Windows."),
        _ => ("O Windows relatou um erro", "Reinstale o driver do fabricante."),
    }
}

pub const SOFTWARE: &str =
    "Foi criado por um programa, não é uma peça do PC. Reinstale o programa ou remova no Gerenciador de Dispositivos.";

/// Situações que passam sozinhas ou não são erro.
pub fn harmless(code: u32) -> bool {
    matches!(code, 0 | 45 | 46 | 53 | 55)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn todo_codigo_tem_orientacao() {
        for c in 0..70 {
            let (what, fix) = explain(c);
            assert!(!what.is_empty() && fix.ends_with('.'), "{c}");
        }
        assert!(explain(28).0.contains("Sem driver"));
        assert!(harmless(45) && !harmless(43) && !harmless(22));
    }
}
