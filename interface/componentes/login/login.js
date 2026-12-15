/* Componente GeoAtlas.Login: autenticacao imediata ao abrir qualquer pagina */
GeoAtlas.Login = (() => {
  "use strict";

  const CHAVE_USUARIOS = "geopro_usuarios_v1";
  const CHAVE_SESSAO = "geopro_sessao_v1";
  let memoriaSessao = null;

  function lerStorage(chave) {
    try {
      return localStorage.getItem(chave) || sessionStorage.getItem(chave);
    } catch (_) {
      return null;
    }
  }

  async function hashSenha(senha) {
    const texto = "geopro_salt_v1:" + senha;
    if (window.crypto && window.crypto.subtle) {
      const bytes = new TextEncoder().encode(texto);
      const buf = await window.crypto.subtle.digest("SHA-256", bytes);
      return Array.from(new Uint8Array(buf)).map(b => b.toString(16).padStart(2, "0")).join("");
    }
    let h = 2166136261;
    for (let i = 0; i < texto.length; i++) {
      h ^= texto.charCodeAt(i);
      h = Math.imul(h, 16777619);
    }
    return (h >>> 0).toString(16);
  }

  async function obterUsuarios() {
    let lista = [];
    try {
      lista = JSON.parse(localStorage.getItem(CHAVE_USUARIOS) || "[]");
    } catch (_) {
      lista = [];
    }
    if (!Array.isArray(lista) || lista.length === 0) {
      lista = [
        {
          nome: "Administrador GeoPro",
          email: "admin@geopro.br",
          organizacao: "GeoPro Territorial",
          perfil: "Administrador",
          senhaHash: await hashSenha("geopro123")
        }
      ];
      try { localStorage.setItem(CHAVE_USUARIOS, JSON.stringify(lista)); } catch (_) { /* ignore */ }
    }
    return lista;
  }

  function lerSessao() {
    if (memoriaSessao) return memoriaSessao;
    const bruto = lerStorage(CHAVE_SESSAO);
    if (!bruto) return null;
    try {
      return JSON.parse(bruto);
    } catch (_) {
      return null;
    }
  }

  function gravarSessao(usuario, lembrar) {
    const dados = {
      nome: usuario.nome,
      email: usuario.email,
      organizacao: usuario.organizacao || "",
      perfil: usuario.perfil || "Analista",
      loginEm: new Date().toISOString()
    };
    memoriaSessao = dados;
    const json = JSON.stringify(dados);
    try {
      if (lembrar) localStorage.setItem(CHAVE_SESSAO, json);
      else sessionStorage.setItem(CHAVE_SESSAO, json);
    } catch (_) { /* fallback em memoria */ }
    return dados;
  }

  function limparSessao() {
    memoriaSessao = null;
    try {
      localStorage.removeItem(CHAVE_SESSAO);
      sessionStorage.removeItem(CHAVE_SESSAO);
    } catch (_) { /* ignore */ }
  }

  function iniciar() {
    const modal = document.getElementById("atlasLogin");
    if (!modal) return;

    const btnUsuario = document.getElementById("atlasUsuarioBtn");
    const elAvatar = document.getElementById("atlasUsuarioAvatar");
    const elNome = document.getElementById("atlasUsuarioNome");
    const alerta = document.getElementById("atlasLoginAlerta");
    const formEntrar = document.getElementById("atlasFormEntrar");
    const formCadastrar = document.getElementById("atlasFormCadastrar");

    function mostrarAlerta(msg, tipo = "is-erro") {
      alerta.textContent = msg;
      alerta.className = "atlas-login-alerta " + tipo;
      alerta.hidden = false;
    }

    function atualizarCabecalho(usuario) {
      if (!btnUsuario || !usuario) return;
      const nome = String(usuario.nome || "Usuário").trim();
      const partes = nome.split(/\s+/);
      const iniciais = ((partes[0]?.[0] || "U") + (partes[1]?.[0] || "")).toUpperCase();
      if (elAvatar) elAvatar.textContent = iniciais;
      if (elNome) elNome.textContent = partes[0];
      btnUsuario.title = `${nome} (${usuario.email || ""}) — Clique para sair`;
    }

    function liberarAcesso(usuario, imediato = false) {
      atualizarCabecalho(usuario);
      if (imediato) {
        modal.hidden = true;
        modal.classList.add("is-autenticado");
      } else {
        modal.classList.add("is-autenticado");
        setTimeout(() => { modal.hidden = true; }, 240);
      }
      setTimeout(() => window.dispatchEvent(new Event("resize")), 60);
    }

    function exibirTelaLogin() {
      alerta.hidden = true;
      modal.hidden = false;
      requestAnimationFrame(() => modal.classList.remove("is-autenticado"));
    }

    // Verifica sessao logo ao iniciar
    const sessao = lerSessao();
    if (sessao) {
      liberarAcesso(sessao, true);
    } else {
      exibirTelaLogin();
    }

    // Alternar abas Entrar / Criar conta
    modal.querySelectorAll("[data-login-aba]").forEach(btn => {
      btn.addEventListener("click", () => {
        const alvo = btn.dataset.loginAba;
        modal.querySelectorAll("[data-login-aba]").forEach(b => {
          const ativo = b === btn;
          b.classList.toggle("is-ativo", ativo);
          b.setAttribute("aria-selected", ativo ? "true" : "false");
        });
        formEntrar.hidden = alvo !== "entrar";
        formCadastrar.hidden = alvo !== "cadastrar";
        alerta.hidden = true;
      });
    });

    // Mostrar/ocultar senha
    modal.querySelectorAll("[data-mostrar-senha]").forEach(btn => {
      btn.addEventListener("click", () => {
        const campo = document.getElementById(btn.dataset.mostrarSenha);
        if (!campo) return;
        const oculto = campo.type === "password";
        campo.type = oculto ? "text" : "password";
        btn.textContent = oculto ? "Ocultar" : "Mostrar";
      });
    });

    // Submit Login
    formEntrar.addEventListener("submit", async e => {
      e.preventDefault();
      const email = document.getElementById("atlasLoginEmail").value.trim().toLowerCase();
      const senha = document.getElementById("atlasLoginSenha").value;
      const lembrar = document.getElementById("atlasLoginLembrar").checked;

      if (!email || !senha) {
        mostrarAlerta("Preencha e-mail e senha para entrar.");
        return;
      }

      const usuarios = await obterUsuarios();
      const hash = await hashSenha(senha);
      const encontrado = usuarios.find(u => u.email === email && u.senhaHash === hash);
      if (!encontrado) {
        mostrarAlerta("E-mail ou senha incorretos.");
        return;
      }

      const dados = gravarSessao(encontrado, lembrar);
      liberarAcesso(dados);
    });

    // Acesso rapido demo
    document.getElementById("atlasLoginDemo")?.addEventListener("click", async () => {
      const usuarios = await obterUsuarios();
      const dados = gravarSessao(usuarios[0], true);
      liberarAcesso(dados);
    });

    // Submit Cadastro
    formCadastrar.addEventListener("submit", async e => {
      e.preventDefault();
      const nome = document.getElementById("atlasCadNome").value.trim();
      const email = document.getElementById("atlasCadEmail").value.trim().toLowerCase();
      const org = document.getElementById("atlasCadOrg").value.trim();
      const senha = document.getElementById("atlasCadSenha").value;
      const confirma = document.getElementById("atlasCadConfirma").value;

      if (nome.length < 2) return mostrarAlerta("Informe seu nome (mínimo 2 caracteres).");
      if (!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(email)) return mostrarAlerta("Informe um e-mail válido.");
      if (senha.length < 6) return mostrarAlerta("A senha deve ter pelo menos 6 caracteres.");
      if (senha !== confirma) return mostrarAlerta("A confirmação de senha não confere.");

      const usuarios = await obterUsuarios();
      if (usuarios.some(u => u.email === email)) {
        return mostrarAlerta("Já existe uma conta cadastrada com este e-mail.");
      }

      const novo = {
        nome,
        email,
        organizacao: org,
        perfil: "Analista",
        senhaHash: await hashSenha(senha)
      };
      usuarios.push(novo);
      try { localStorage.setItem(CHAVE_USUARIOS, JSON.stringify(usuarios)); } catch (_) { /* ignore */ }
      const dados = gravarSessao(novo, true);
      liberarAcesso(dados);
    });

    // Botao Sair no cabecalho
    btnUsuario?.addEventListener("click", () => {
      limparSessao();
      if (window.self !== window.top) {
        try { window.top.location.replace("../../login.html"); return; } catch (_) { /* ignore */ }
      }
      exibirTelaLogin();
    });
  }

  iniciar();
  return { iniciar, lerSessao, limparSessao };
})();
