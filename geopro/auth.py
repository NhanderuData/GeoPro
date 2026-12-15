"""Contas de acesso do GeoPro: somente entrar, sem cadastro aberto.

As contas ficam em `interface/componentes/login/contas.json`, com a senha
guardada como PBKDF2-HMAC-SHA256 (sal aleatorio por conta). O mesmo arquivo
serve as duas portas de entrada:

- paginas HTML (login.html, painel, relevo): o empacotador embute o JSON e o
  navegador confere a senha com WebCrypto (ver componentes/login/login.js);
- app Streamlit (`app.py`): `autenticar_usuario`.

Contas sao criadas, alteradas e removidas pela linha de comando:

    python -m geopro conta adicionar email@dominio --nome "Nome" [--perfil Administrador]
    python -m geopro conta senha email@dominio
    python -m geopro conta remover email@dominio
    python -m geopro conta listar

Depois de mudar as contas, gere as paginas de novo (`python -m geopro`).
"""

from __future__ import annotations

import hashlib
import hmac
import json
import os
import re
from pathlib import Path

from geopro.config import PASTA_INTERFACE

ARQUIVO_CONTAS = PASTA_INTERFACE / "componentes" / "login" / "contas.json"
ALGORITMO = "PBKDF2-SHA256"
ITERACOES_PBKDF2 = 200_000
SENHA_MINIMA = 8
EMAIL_REGEX = re.compile(r"^[^@\s]+@[^@\s]+\.[^@\s]+$")
PERFIS = ("Analista", "Administrador")


def _derivar(senha: str, sal: bytes, iteracoes: int = ITERACOES_PBKDF2) -> str:
    return hashlib.pbkdf2_hmac("sha256", senha.encode("utf-8"), sal, iteracoes).hex()


def carregar_contas(arquivo: Path = ARQUIVO_CONTAS) -> dict:
    if not arquivo.exists():
        return {"algoritmo": ALGORITMO, "iteracoes": ITERACOES_PBKDF2, "contas": []}
    return json.loads(arquivo.read_text(encoding="utf-8"))


def _salvar(dados: dict, arquivo: Path = ARQUIVO_CONTAS) -> None:
    dados["contas"].sort(key=lambda c: c["email"])
    arquivo.write_text(json.dumps(dados, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def _publico(conta: dict) -> dict:
    """Dados da conta sem sal nem hash."""
    return {k: conta.get(k, "") for k in ("nome", "email", "organizacao", "perfil")}


def definir_conta(
    email: str,
    senha: str,
    nome: str | None = None,
    organizacao: str | None = None,
    perfil: str | None = None,
    arquivo: Path = ARQUIVO_CONTAS,
) -> dict:
    """Cria a conta ou atualiza a existente (senha e, se informados, os demais campos)."""
    email = email.strip().lower()
    if not EMAIL_REGEX.match(email):
        raise ValueError("Informe um endereço de e-mail válido.")
    if len(senha) < SENHA_MINIMA:
        raise ValueError(f"A senha deve ter pelo menos {SENHA_MINIMA} caracteres.")
    if perfil is not None and perfil not in PERFIS:
        raise ValueError(f"Perfil deve ser um de: {', '.join(PERFIS)}.")

    dados = carregar_contas(arquivo)
    conta = next((c for c in dados["contas"] if c["email"] == email), None)
    if conta is None:
        if not nome or len(nome.strip()) < 2:
            raise ValueError("Informe o nome da pessoa (--nome).")
        conta = {"email": email, "nome": "", "organizacao": "", "perfil": "Analista"}
        dados["contas"].append(conta)
    if nome:
        conta["nome"] = nome.strip()
    if organizacao is not None:
        conta["organizacao"] = organizacao.strip()
    if perfil:
        conta["perfil"] = perfil

    sal = os.urandom(16)
    conta["sal"] = sal.hex()
    conta["hash"] = _derivar(senha, sal, dados["iteracoes"])
    _salvar(dados, arquivo)
    return _publico(conta)


def remover_conta(email: str, arquivo: Path = ARQUIVO_CONTAS) -> bool:
    dados = carregar_contas(arquivo)
    antes = len(dados["contas"])
    dados["contas"] = [c for c in dados["contas"] if c["email"] != email.strip().lower()]
    if len(dados["contas"]) == antes:
        return False
    _salvar(dados, arquivo)
    return True


def autenticar_usuario(email: str, senha: str, arquivo: Path = ARQUIVO_CONTAS) -> tuple[bool, str, dict | None]:
    """Confere e-mail e senha. Retorna (sucesso, mensagem, dados_da_conta)."""
    email = (email or "").strip().lower()
    if not email or not senha:
        return False, "Preencha e-mail e senha para entrar.", None

    dados = carregar_contas(arquivo)
    conta = next((c for c in dados["contas"] if c["email"] == email), None)
    # Deriva mesmo sem conta, para o tempo de resposta nao revelar quais e-mails existem.
    sal = bytes.fromhex(conta["sal"]) if conta else b"\0" * 16
    calculado = _derivar(senha, sal, dados["iteracoes"])
    if conta is None or not hmac.compare_digest(calculado, conta["hash"]):
        return False, "E-mail ou senha incorretos.", None
    return True, "Acesso liberado.", _publico(conta)


def listar_usuarios(arquivo: Path = ARQUIVO_CONTAS) -> list[dict]:
    """Contas cadastradas, sem sal nem hash."""
    return [_publico(c) for c in carregar_contas(arquivo)["contas"]]


def contas_para_navegador(arquivo: Path = ARQUIVO_CONTAS) -> dict:
    """O que as paginas HTML precisam para conferir a senha (sem a senha)."""
    dados = carregar_contas(arquivo)
    return {
        "algoritmo": dados["algoritmo"],
        "iteracoes": dados["iteracoes"],
        "contas": [{**_publico(c), "sal": c["sal"], "hash": c["hash"]} for c in dados["contas"]],
    }
