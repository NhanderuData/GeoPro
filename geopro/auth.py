"""Autenticacao de usuarios com SQLite e hash criptografico PBKDF2-HMAC-SHA256."""

from __future__ import annotations

from datetime import datetime, timezone
import hashlib
import hmac
import os
from pathlib import Path
import re
import sqlite3

from geopro.config import PASTA_CACHE


BANCO_PADRAO = PASTA_CACHE / "usuarios.db"
ITERACOES_PBKDF2 = 200_000
EMAIL_REGEX = re.compile(r"^[^@\s]+@[^@\s]+\.[^@\s]+$")


def _gerar_hash_senha(senha: str, salt: bytes | None = None) -> tuple[str, str]:
    """Retorna (salt_hex, hash_hex) usando PBKDF2-HMAC-SHA256."""
    salt_bytes = salt or os.urandom(16)
    derivado = hashlib.pbkdf2_hmac(
        "sha256",
        senha.encode("utf-8"),
        salt_bytes,
        ITERACOES_PBKDF2,
    )
    return salt_bytes.hex(), derivado.hex()


def _verificar_senha(senha: str, salt_hex: str, hash_esperado_hex: str) -> bool:
    _, calculado = _gerar_hash_senha(senha, bytes.fromhex(salt_hex))
    return hmac.compare_digest(calculado, hash_esperado_hex)


def _conectar(caminho_banco: Path | None = None) -> sqlite3.Connection:
    alvo = caminho_banco or BANCO_PADRAO
    alvo.parent.mkdir(parents=True, exist_ok=True)
    conn = sqlite3.connect(str(alvo))
    conn.row_factory = sqlite3.Row
    return conn


def inicializar_banco(caminho_banco: Path | None = None) -> None:
    """Cria a tabela de usuarios e garante uma conta inicial de demonstracao."""
    with _conectar(caminho_banco) as conn:
        conn.execute(
            """
            CREATE TABLE IF NOT EXISTS usuarios (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                nome TEXT NOT NULL,
                email TEXT NOT NULL UNIQUE,
                organizacao TEXT DEFAULT '',
                perfil TEXT NOT NULL DEFAULT 'Analista',
                salt TEXT NOT NULL,
                senha_hash TEXT NOT NULL,
                criado_em TEXT NOT NULL,
                ultimo_acesso TEXT
            )
            """
        )
        total = conn.execute("SELECT COUNT(*) FROM usuarios").fetchone()[0]
        if total == 0:
            salt_hex, hash_hex = _gerar_hash_senha("geopro123")
            agora = datetime.now(timezone.utc).isoformat()
            conn.execute(
                """
                INSERT INTO usuarios (nome, email, organizacao, perfil, salt, senha_hash, criado_em)
                VALUES (?, ?, ?, ?, ?, ?, ?)
                """,
                (
                    "Administrador GeoPro",
                    "admin@geopro.br",
                    "GeoPro Territorial",
                    "Administrador",
                    salt_hex,
                    hash_hex,
                    agora,
                ),
            )
        conn.commit()


def cadastrar_usuario(
    nome: str,
    email: str,
    senha: str,
    organizacao: str = "",
    perfil: str = "Analista",
    caminho_banco: Path | None = None,
) -> tuple[bool, str, dict | None]:
    """Valida e cadastra um novo usuario. Retorna (sucesso, mensagem, usuario_dict)."""
    inicializar_banco(caminho_banco)

    nome_limpo = nome.strip()
    email_limpo = email.strip().lower()
    org_limpa = organizacao.strip()

    if len(nome_limpo) < 2:
        return False, "Informe seu nome completo (mínimo 2 caracteres).", None
    if not EMAIL_REGEX.match(email_limpo):
        return False, "Informe um endereço de e-mail válido.", None
    if len(senha) < 6:
        return False, "A senha deve ter pelo menos 6 caracteres.", None

    salt_hex, hash_hex = _gerar_hash_senha(senha)
    agora = datetime.now(timezone.utc).isoformat()

    try:
        with _conectar(caminho_banco) as conn:
            cursor = conn.execute(
                """
                INSERT INTO usuarios (nome, email, organizacao, perfil, salt, senha_hash, criado_em, ultimo_acesso)
                VALUES (?, ?, ?, ?, ?, ?, ?, ?)
                """,
                (nome_limpo, email_limpo, org_limpa, perfil, salt_hex, hash_hex, agora, agora),
            )
            conn.commit()
            novo_id = cursor.lastrowid
    except sqlite3.IntegrityError:
        return False, "Já existe uma conta cadastrada com este e-mail.", None

    return (
        True,
        "Conta criada com sucesso!",
        {
            "id": novo_id,
            "nome": nome_limpo,
            "email": email_limpo,
            "organizacao": org_limpa,
            "perfil": perfil,
        },
    )


def autenticar_usuario(
    email: str,
    senha: str,
    caminho_banco: Path | None = None,
) -> tuple[bool, str, dict | None]:
    """Autentica credenciais e atualiza data de ultimo acesso."""
    inicializar_banco(caminho_banco)

    email_limpo = email.strip().lower()
    if not email_limpo or not senha:
        return False, "Preencha e-mail e senha para entrar.", None

    with _conectar(caminho_banco) as conn:
        linha = conn.execute(
            "SELECT * FROM usuarios WHERE email = ?",
            (email_limpo,),
        ).fetchone()

        if linha is None or not _verificar_senha(senha, linha["salt"], linha["senha_hash"]):
            return False, "E-mail ou senha incorretos.", None

        agora = datetime.now(timezone.utc).isoformat()
        conn.execute(
            "UPDATE usuarios SET ultimo_acesso = ? WHERE id = ?",
            (agora, linha["id"]),
        )
        conn.commit()

    return (
        True,
        "Login realizado com sucesso!",
        {
            "id": int(linha["id"]),
            "nome": str(linha["nome"]),
            "email": str(linha["email"]),
            "organizacao": str(linha["organizacao"] or ""),
            "perfil": str(linha["perfil"]),
        },
    )


def listar_usuarios(caminho_banco: Path | None = None) -> list[dict]:
    """Lista usuarios cadastrados (sem expor salt ou hash de senha)."""
    inicializar_banco(caminho_banco)
    with _conectar(caminho_banco) as conn:
        linhas = conn.execute(
            "SELECT id, nome, email, organizacao, perfil, criado_em, ultimo_acesso FROM usuarios ORDER BY id ASC"
        ).fetchall()
    return [dict(l) for l in linhas]
