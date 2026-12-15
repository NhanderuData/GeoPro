"""Empacota os componentes de interface/ em uma pagina HTML autocontida.

Estrutura de interface/:
  base/                 tokens.css, base.css e nucleo.js (sempre incluidos)
  componentes/<nome>/   <nome>.css, <nome>.js e trechos .html de cada componente
  paginas/<pagina>/     pagina.json (manifesto), pagina.html (modelo) e arquivos proprios

Marcadores aceitos no modelo da pagina:
  <!--@componente nome-->        insere componentes/nome/nome.html
  <!--@componente nome/trecho--> insere componentes/nome/trecho.html
  <!--@estilos-->                todo o CSS (base + componentes + pagina)
  <!--@scripts-->                bibliotecas, dados (window.GEOPRO_DADOS) e todo o JS
  <!--@marca-->                  a marca do GeoPro (base/marca.svg) em linha

Toda pagina recebe a marca como icone da aba (favicon). Componentes que
precisam de dados proprios os recebem em uma variavel global (ver
DADOS_COMPONENTES), ex.: o login recebe as contas em window.GEOPRO_CONTAS.

O resultado abre direto no navegador (file://), sem servidor nem build de front-end.
"""

import base64
import json
import re
from pathlib import Path

from .config import PASTA_INTERFACE

BASE = PASTA_INTERFACE / "base"
COMPONENTES = PASTA_INTERFACE / "componentes"
PAGINAS = PASTA_INTERFACE / "paginas"

_MARCADOR_COMPONENTE = re.compile(r"<!--@componente ([\w\-/]+)-->")
MARCA = BASE / "marca.svg"


def _contas():
    from .auth import contas_para_navegador

    return contas_para_navegador()


# componente -> (variavel global, funcao que devolve os dados)
DADOS_COMPONENTES = {"login": ("GEOPRO_CONTAS", _contas)}


def icone_aba() -> str:
    """<link> do favicon com a marca embutida (funciona em file://)."""
    svg = base64.b64encode(MARCA.read_bytes()).decode("ascii")
    return f'<link rel="icon" type="image/svg+xml" href="data:image/svg+xml;base64,{svg}">'


def _bibliotecas(nomes: list[str]) -> list[str]:
    codigos = []
    for nome in nomes:
        if nome == "plotly":
            from plotly.offline import get_plotlyjs

            codigos.append(get_plotlyjs())
        else:
            raise ValueError(f"Biblioteca desconhecida: {nome}")
    return codigos


def json_para_script(dados) -> str:
    """JSON seguro para ficar dentro de <script>."""
    texto = json.dumps(dados, ensure_ascii=False, separators=(",", ":"), allow_nan=False)
    return texto.replace("</", "<\\/").replace("\u2028", "\\u2028").replace("\u2029", "\\u2029")


def _ler(caminho: Path) -> str:
    return caminho.read_text(encoding="utf-8")


def _arquivos_componente(nome: str, extensao: str) -> list[Path]:
    caminho = COMPONENTES / nome / f"{nome}.{extensao}"
    return [caminho] if caminho.exists() else []


def montar_pagina(pagina: str, dados, saida: Path) -> Path:
    pasta = PAGINAS / pagina
    manifesto = json.loads(_ler(pasta / "pagina.json"))
    componentes = manifesto.get("componentes", [])
    for nome in componentes:
        if not (COMPONENTES / nome).is_dir():
            raise FileNotFoundError(f"Componente inexistente: {nome}")

    def incluir(m: re.Match) -> str:
        alvo = m.group(1)
        nome, _, trecho = alvo.partition("/")
        if nome not in componentes:
            raise ValueError(f"A pagina '{pagina}' usa o componente '{nome}' sem lista-lo em pagina.json")
        return _ler(COMPONENTES / nome / f"{trecho or nome}.html")

    html = _MARCADOR_COMPONENTE.sub(incluir, _ler(pasta / manifesto.get("modelo", "pagina.html")))

    css = [BASE / "tokens.css", BASE / "base.css"]
    css += [c for nome in componentes for c in _arquivos_componente(nome, "css")]
    css += [pasta / nome for nome in manifesto.get("estilos", [])]

    js = [BASE / "nucleo.js"]
    js += [j for nome in componentes for j in _arquivos_componente(nome, "js")]
    js += [pasta / nome for nome in manifesto.get("scripts", [])]

    def bloco(arquivos: list[Path]) -> str:
        return "\n".join(f"/* ---- {a.relative_to(PASTA_INTERFACE).as_posix()} ---- */\n{_ler(a)}" for a in arquivos)

    estilos = f"<style>\n{bloco(css)}\n</style>"
    scripts = "".join(f"<script>{codigo}</script>\n" for codigo in _bibliotecas(manifesto.get("bibliotecas", [])))
    scripts += f"<script>window.GEOPRO_DADOS = {json_para_script(dados)};</script>\n"
    for nome in componentes:
        if nome in DADOS_COMPONENTES:
            variavel, obter = DADOS_COMPONENTES[nome]
            scripts += f"<script>window.{variavel} = {json_para_script(obter())};</script>\n"
    scripts += f"<script>\n{bloco(js)}\n</script>"

    # Substituicao literal (sem regex) para nao interpretar barras do conteudo.
    html = html.replace("<!--@estilos-->", estilos, 1).replace("<!--@scripts-->", scripts, 1)
    html = html.replace("<!--@marca-->", _ler(MARCA).strip())
    if 'rel="icon"' not in html:
        html = html.replace("</head>", f"  {icone_aba()}\n</head>", 1)
    saida.write_text(html, encoding="utf-8")
    return saida
