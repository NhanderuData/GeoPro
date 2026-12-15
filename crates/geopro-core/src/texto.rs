//! Limpeza e capitalizacao inteligente de nomes do CNES (maiusculas sem acento) e OSM.

pub fn texto_limpo(valor: &str) -> String {
    valor.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn eh_menor(p: &str) -> bool {
    matches!(p, "de" | "da" | "do" | "das" | "dos" | "e" | "a" | "o" | "em" | "para")
}

fn eh_sigla(p: &str) -> bool {
    matches!(
        p,
        "ubs" | "caps" | "cer" | "samu" | "upa" | "psf" | "esf" | "cs" | "ltda"
            | "me" | "sus" | "go" | "ii" | "iii" | "iv" | "s/n" | "cnes" | "apae"
            | "usb" | "usa" | "ame"
    )
}

fn restaurar_acento(p: &str) -> &str {
    match p {
        "saude" => "saúde",
        "ambulancia" => "ambulância",
        "proteses" => "próteses",
        "neropolis" => "nerópolis",
        "goiania" => "goiânia",
        "goias" => "goiás",
        "basica" => "básica",
        "basico" => "básico",
        "clinica" => "clínica",
        "clinicas" => "clínicas",
        "medico" => "médico",
        "medica" => "médica",
        "medicos" => "médicos",
        "farmacia" => "farmácia",
        "laboratorio" => "laboratório",
        "analises" => "análises",
        "diagnostico" => "diagnóstico",
        "odontologico" => "odontológico",
        "odontologica" => "odontológica",
        "odontologicas" => "odontológicas",
        "odontologicos" => "odontológicos",
        "servico" => "serviço",
        "servicos" => "serviços",
        "nucleo" => "núcleo",
        "pratica" => "prática",
        "familia" => "família",
        "saude/unidade" => "saúde/unidade",
        "fisica" => "física",
        "psicologica" => "psicológica",
        "terapeutico" => "terapêutico",
        "reabilitacao" => "reabilitação",
        "atencao" => "atenção",
        "vigilancia" => "vigilância",
        "sanitaria" => "sanitária",
        "epidemiologica" => "epidemiológica",
        "estetica" => "estética",
        "praca" => "praça",
        "antonio" => "antônio",
        "jose" => "josé",
        "joao" => "joão",
        "sebastiao" => "sebastião",
        "otavia" => "otávia",
        "maximo" => "máximo",
        "pacifico" => "pacífico",
        "conceicao" => "conceição",
        "america" => "américa",
        "getulio" => "getúlio",
        "americas" => "américas",
        "paraiso" => "paraíso",
        outro => outro,
    }
}

fn capitalizar_composto(base: &str) -> String {
    let mut out = String::with_capacity(base.len() + 4);
    let mut inicio_palavra = true;
    for ch in base.chars() {
        if ch.is_alphabetic() {
            if inicio_palavra {
                for up in ch.to_uppercase() {
                    out.push(up);
                }
                inicio_palavra = false;
            } else {
                out.push(ch);
            }
        } else {
            out.push(ch);
            inicio_palavra = true;
        }
    }
    out
}

pub fn nome_proprio(valor: &str) -> String {
    let limpo = texto_limpo(valor).to_lowercase();
    limpo
        .split_whitespace()
        .enumerate()
        .map(|(i, p)| {
            if eh_sigla(p) {
                return p.to_uppercase();
            }
            if eh_menor(p) && i > 0 {
                return p.to_string();
            }
            capitalizar_composto(restaurar_acento(p))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formata_nome_cnes() {
        assert_eq!(
            nome_proprio("CENTRO DE SAUDE DE NEROPOLIS"),
            "Centro de Saúde de Nerópolis"
        );
        assert_eq!(
            nome_proprio("UBS II PRACA ANTONIO DUTRA"),
            "UBS II Praça Antônio Dutra"
        );
    }
}
