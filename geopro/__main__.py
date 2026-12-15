"""Linha de comando do GeoPro.

  python -m geopro                 gera entrada (login), painel e relevo com os dados locais
  python -m geopro painel          gera so o painel territorial
  python -m geopro relevo          gera so o relevo 3D
  python -m geopro entrada         gera so a tela de entrada (login.html)
  python -m geopro atualizar       baixa novamente os dados de Neropolis (web)

  python -m geopro conta listar
  python -m geopro conta adicionar EMAIL --nome "Nome" [--organizacao X] [--perfil Administrador]
  python -m geopro conta senha EMAIL
  python -m geopro conta remover EMAIL
"""

import argparse
import getpass
import sys


def _pedir_senha() -> str:
    senha = getpass.getpass("Senha: ")
    if senha != getpass.getpass("Repita a senha: "):
        sys.exit("As senhas não conferem.")
    return senha


def _conta(args) -> None:
    from . import auth

    if args.acao == "listar":
        for c in auth.listar_usuarios():
            org = f" | {c['organizacao']}" if c["organizacao"] else ""
            print(f"{c['email']:<34} {c['perfil']:<14} {c['nome']}{org}")
        return
    if not args.email:
        sys.exit("Informe o e-mail da conta.")
    try:
        if args.acao == "remover":
            if not auth.remover_conta(args.email):
                sys.exit("Conta não encontrada.")
            print(f"Conta removida: {args.email}")
        elif args.acao == "adicionar":
            if any(c["email"] == args.email.strip().lower() for c in auth.listar_usuarios()):
                sys.exit("Essa conta já existe; para trocar a senha use: conta senha EMAIL")
            conta = auth.definir_conta(args.email, _pedir_senha(), args.nome, args.organizacao, args.perfil)
            print(f"Conta criada: {conta['email']} ({conta['perfil']})")
        elif args.acao == "senha":
            if not any(c["email"] == args.email.strip().lower() for c in auth.listar_usuarios()):
                sys.exit("Conta não encontrada.")
            conta = auth.definir_conta(args.email, _pedir_senha(), args.nome, args.organizacao, args.perfil)
            print(f"Senha atualizada: {conta['email']}")
    except ValueError as erro:
        sys.exit(str(erro))
    print("Gere as páginas de novo para valer no navegador: python -m geopro")


def main() -> None:
    parser = argparse.ArgumentParser(prog="geopro", description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("comando", nargs="?", default="tudo", choices=["tudo", "painel", "relevo", "entrada", "atualizar", "conta"])
    parser.add_argument("acao", nargs="?", choices=["listar", "adicionar", "senha", "remover"], help="(conta) o que fazer")
    parser.add_argument("email", nargs="?", help="(conta) e-mail da conta")
    parser.add_argument("--nome")
    parser.add_argument("--organizacao")
    parser.add_argument("--perfil", choices=["Analista", "Administrador"])
    args = parser.parse_args()

    if args.comando == "conta":
        if not args.acao:
            parser.error("informe a ação: listar, adicionar, senha ou remover")
        _conta(args)
        return

    if args.comando == "atualizar":
        from . import fontes, geo

        fontes.atualizar_malhas()
        limite = geo.uniao(fontes.ler_limite())
        for etapa in (fontes.atualizar_populacao, lambda: fontes.atualizar_saude(limite), lambda: fontes.atualizar_osm(limite)):
            try:
                etapa()
            except Exception as erro:  # mantem os arquivos locais anteriores
                print(f"Aviso: atualizacao falhou ({erro}); arquivo local mantido.")
        return

    if args.comando in ("tudo", "entrada"):
        from . import entrada

        entrada.gerar()
    if args.comando in ("tudo", "painel"):
        from . import painel

        painel.gerar()
    if args.comando in ("tudo", "relevo"):
        from . import relevo

        relevo.gerar()


if __name__ == "__main__":
    main()
