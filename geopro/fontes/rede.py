"""Acesso a rede, usado so para atualizar os arquivos locais."""

from pathlib import Path

import requests

from ..config import USER_AGENT


def baixar(url: str, destino: Path, timeout: int = 180) -> Path:
    """Baixa `url` para `destino` se o arquivo ainda nao existir."""
    if destino.exists():
        return destino
    destino.parent.mkdir(parents=True, exist_ok=True)
    temporario = destino.with_suffix(destino.suffix + ".parcial")
    with requests.get(url, stream=True, timeout=timeout, headers={"User-Agent": USER_AGENT}) as resposta:
        resposta.raise_for_status()
        with temporario.open("wb") as arquivo:
            for bloco in resposta.iter_content(1024 * 1024):
                arquivo.write(bloco)
    temporario.replace(destino)
    return destino


def post_primeiro_disponivel(urls: list[str], dados: dict, timeout: int = 180) -> dict:
    """POST no primeiro servidor que responder; devolve o JSON."""
    ultimo_erro = None
    for url in urls:
        try:
            resposta = requests.post(url, data=dados, headers={"User-Agent": USER_AGENT}, timeout=timeout)
            resposta.raise_for_status()
            conteudo = resposta.json()
            if conteudo.get("error"):
                raise requests.RequestException(conteudo["error"])
            return conteudo
        except (requests.RequestException, ValueError) as erro:
            ultimo_erro = erro
    raise requests.RequestException(f"Nenhum servidor respondeu: {ultimo_erro}")
