"""Limpeza de textos vindos das fontes (CNES em maiusculas e sem acento, OSM)."""

import re

import pandas as pd

_MENORES = {"de", "da", "do", "das", "dos", "e", "a", "o", "em", "para"}
_SIGLAS = {"ubs", "caps", "cer", "samu", "upa", "psf", "esf", "cs", "ltda", "me", "sus", "go", "ii", "iii", "iv", "s/n", "cnes", "apae", "usb", "usa", "ame", "cer"}

# Palavras frequentes no CNES de Neropolis que chegam sem acento.
_ACENTOS = {
    "saude": "saúde", "ambulancia": "ambulância", "proteses": "próteses", "unidade": "unidade", "neropolis": "nerópolis", "goiania": "goiânia", "goias": "goiás",
    "basica": "básica", "basico": "básico", "clinica": "clínica", "clinicas": "clínicas",
    "medico": "médico", "medica": "médica", "medicos": "médicos", "farmacia": "farmácia",
    "laboratorio": "laboratório", "analises": "análises", "diagnostico": "diagnóstico",
    "odontologico": "odontológico", "odontologica": "odontológica", "odontologicas": "odontológicas",
    "odontologicos": "odontológicos", "servico": "serviço", "servicos": "serviços", "nucleo": "núcleo",
    "pratica": "prática", "familia": "família", "saude/unidade": "saúde/unidade", "fisica": "física",
    "psicologica": "psicológica", "terapeutico": "terapêutico", "reabilitacao": "reabilitação",
    "atencao": "atenção", "vigilancia": "vigilância", "sanitaria": "sanitária", "epidemiologica": "epidemiológica",
    "academia": "academia", "estetica": "estética", "imagem": "imagem", "radiologia": "radiologia",
    "praca": "praça", "antonio": "antônio", "jose": "josé", "joao": "joão", "sebastiao": "sebastião",
    "otavia": "otávia", "maximo": "máximo", "pacifico": "pacífico", "conceicao": "conceição",
    "america": "américa", "getulio": "getúlio", "americas": "américas", "botafogo": "botafogo", "paraiso": "paraíso",
}


def texto(valor) -> str:
    """Texto limpo (sem espacos repetidos); vazio para None/NaN."""
    if valor is None or (not isinstance(valor, str) and pd.isna(valor)):
        return ""
    return " ".join(str(valor).split())


def _palavra(p: str, primeira: bool) -> str:
    base = _ACENTOS.get(p, p)
    if p in _SIGLAS:
        return p.upper()
    if p in _MENORES and not primeira:
        return p
    # Capitaliza cada parte de palavras compostas (ex.: "Saúde/Unidade").
    return re.sub(r"[^\W\d_]+", lambda m: m.group(0).capitalize(), base)


def nome_proprio(valor) -> str:
    """'CENTRO DE SAUDE DE NEROPOLIS' -> 'Centro de Saúde de Nerópolis'."""
    palavras = texto(valor).lower().split()
    return " ".join(_palavra(p, i == 0) for i, p in enumerate(palavras))
