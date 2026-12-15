/*
 * Login do GeoPro: somente entrar (as contas sao criadas pelo administrador
 * com `python -m geopro conta adicionar`). O empacotador embute a lista de
 * contas em window.GEOPRO_CONTAS, com a senha como PBKDF2-SHA256 + sal; aqui
 * o navegador deriva a senha digitada com WebCrypto e compara.
 *
 * Dois modos:
 *   - sobreposto (painel, relevo): cobre a pagina ate entrar;
 *   - pagina (<body data-login-modo="pagina">, login.html): ao entrar vai para
 *     o portal (data-login-destino, padrao index.html).
 *
 * A sessao fica em localStorage/sessionStorage ("geopro_sessao_v1"), a mesma
 * chave que o portal index.html confere.
 *
 * Atencao: em paginas estaticas isso e uma porta de entrada, nao uma protecao
 * forte; os dados ja estao no HTML. Ver README.
 */
GeoAtlas.Login = (() => {
  "use strict";

  const CHAVE_SESSAO = "geopro_sessao_v1";
  const CHAVE_LEGADO = "geopro_usuarios_v1"; // cadastro local antigo, descontinuado
  const CONTAS = window.GEOPRO_CONTAS || { iteracoes: 200000, contas: [] };
  const SAL_VAZIO = "00".repeat(16);

  const hexParaBytes = hex => new Uint8Array(hex.match(/../g).map(h => parseInt(h, 16)));
  const bytesParaHex = buf => Array.from(new Uint8Array(buf), b => b.toString(16).padStart(2, "0")).join("");

  async function derivar(senha, salHex) {
    const chave = await crypto.subtle.importKey("raw", new TextEncoder().encode(senha), "PBKDF2", false, ["deriveBits"]);
    const bits = await crypto.subtle.deriveBits(
      { name: "PBKDF2", hash: "SHA-256", salt: hexParaBytes(salHex), iterations: CONTAS.iteracoes },
      chave,
      256
    );
    return bytesParaHex(bits);
  }

  // Comparacao em tempo constante (nao para no primeiro caractere diferente).
  function iguais(a, b) {
    if (a.length !== b.length) return false;
    let dif = 0;
    for (let i = 0; i < a.length; i++) dif |= a.charCodeAt(i) ^ b.charCodeAt(i);
    return dif === 0;
  }

  const contaPorEmail = email => CONTAS.contas.find(c => c.email === email) || null;

  async function verificar(email, senha) {
    const conta = contaPorEmail(email);
    // Deriva mesmo sem conta: o tempo de resposta nao revela quais e-mails existem.
    const calculado = await derivar(senha, conta ? conta.sal : SAL_VAZIO);
    return conta && iguais(calculado, conta.hash) ? conta : null;
  }

  function lerSessao() {
    let bruto = null;
    try { bruto = localStorage.getItem(CHAVE_SESSAO) || sessionStorage.getItem(CHAVE_SESSAO); } catch (_) { /* sem storage */ }
    if (!bruto) return null;
    try {
      const sessao = JSON.parse(bruto);
      // So vale sessao de conta que ainda existe (ex.: contas de demonstracao/cadastro antigos caem aqui).
      return sessao && contaPorEmail(sessao.email) ? sessao : null;
    } catch (_) {
      return null;
    }
  }

  function gravarSessao(conta, lembrar) {
    const dados = {
      nome: conta.nome,
      email: conta.email,
      organizacao: conta.organizacao || "",
      perfil: conta.perfil || "Analista",
      loginEm: new Date().toISOString()
    };
    try {
      limparSessao();
      (lembrar ? localStorage : sessionStorage).setItem(CHAVE_SESSAO, JSON.stringify(dados));
    } catch (_) { /* sem storage: vale so nesta pagina */ }
    return dados;
  }

  function limparSessao() {
    try {
      localStorage.removeItem(CHAVE_SESSAO);
      sessionStorage.removeItem(CHAVE_SESSAO);
    } catch (_) { /* ignore */ }
  }

  function iniciar() {
    const modal = document.getElementById("atlasLogin");
    if (!modal) return;
    try { localStorage.removeItem(CHAVE_LEGADO); } catch (_) { /* ignore */ }

    const modoPagina = document.body.dataset.loginModo === "pagina";
    const destino = document.body.dataset.loginDestino || "index.html";
    const form = document.getElementById("atlasLoginForm");
    const campoEmail = document.getElementById("atlasLoginEmail");
    const campoSenha = document.getElementById("atlasLoginSenha");
    const lembrar = document.getElementById("atlasLoginLembrar");
    const alerta = document.getElementById("atlasLoginAlerta");
    const caps = document.getElementById("atlasLoginCaps");
    const botaoEntrar = document.getElementById("atlasLoginEntrar");
    const olho = modal.querySelector("[data-mostrar-senha]");
    const btnUsuario = document.getElementById("atlasUsuarioBtn");

    function mostrarAlerta(msg) {
      alerta.textContent = msg;
      alerta.hidden = false;
      form.classList.remove("is-erro");
      void form.offsetWidth; // reinicia a animacao de "nao"
      form.classList.add("is-erro");
    }

    function atualizarCabecalho(sessao) {
      if (!btnUsuario) return;
      const nome = String(sessao.nome || "Usuário").trim();
      const partes = nome.split(/\s+/);
      document.getElementById("atlasUsuarioAvatar").textContent = ((partes[0]?.[0] || "U") + (partes[1]?.[0] || "")).toUpperCase();
      document.getElementById("atlasUsuarioNome").textContent = partes[0];
      btnUsuario.title = `${nome} (${sessao.email}) · clique para sair`;
      btnUsuario.hidden = false;
    }

    function liberar(sessao, imediato = false) {
      if (modoPagina) {
        location.replace(destino);
        return;
      }
      atualizarCabecalho(sessao);
      document.documentElement.classList.remove("atlas-bloqueado");
      modal.classList.add("is-saindo");
      setTimeout(() => {
        modal.hidden = true;
        modal.classList.remove("is-saindo");
      }, imediato ? 0 : 320);
      setTimeout(() => dispatchEvent(new Event("resize")), 60);
    }

    function exibir() {
      alerta.hidden = true;
      form.reset();
      lembrar.checked = true;
      modal.hidden = false;
      if (!modoPagina) document.documentElement.classList.add("atlas-bloqueado");
      if (btnUsuario) btnUsuario.hidden = true;
      requestAnimationFrame(() => campoEmail.focus());
    }

    const sessao = lerSessao();
    if (sessao) liberar(sessao, true);
    else exibir();

    olho.addEventListener("click", () => {
      const mostrar = campoSenha.type === "password";
      campoSenha.type = mostrar ? "text" : "password";
      olho.setAttribute("aria-pressed", String(mostrar));
      olho.setAttribute("aria-label", mostrar ? "Ocultar senha" : "Mostrar senha");
      campoSenha.focus();
    });

    const conferirCaps = e => { if (e.getModifierState) caps.hidden = !e.getModifierState("CapsLock"); };
    campoSenha.addEventListener("keydown", conferirCaps);
    campoSenha.addEventListener("keyup", conferirCaps);
    campoSenha.addEventListener("blur", () => { caps.hidden = true; });
    [campoEmail, campoSenha].forEach(c => c.addEventListener("input", () => { alerta.hidden = true; }));

    form.addEventListener("submit", async e => {
      e.preventDefault();
      if (botaoEntrar.disabled) return;
      const email = campoEmail.value.trim().toLowerCase();
      const senha = campoSenha.value;
      if (!email || !senha) {
        mostrarAlerta("Informe e-mail e senha.");
        (email ? campoSenha : campoEmail).focus();
        return;
      }
      if (!window.crypto?.subtle) {
        mostrarAlerta("Este navegador bloqueou a verificação de senha. Abra o GeoPro por https ou pelo arquivo local.");
        return;
      }

      botaoEntrar.disabled = true;
      form.classList.add("is-verificando");
      try {
        const conta = await verificar(email, senha);
        if (!conta) {
          mostrarAlerta("E-mail ou senha incorretos.");
          campoSenha.select();
          return;
        }
        liberar(gravarSessao(conta, lembrar.checked));
      } catch (_) {
        mostrarAlerta("Não foi possível verificar a senha. Tente novamente.");
      } finally {
        botaoEntrar.disabled = false;
        form.classList.remove("is-verificando");
      }
    });

    btnUsuario?.addEventListener("click", () => {
      limparSessao();
      // Dentro do portal (iframe), sair leva todo o portal para a tela de entrada.
      if (window.self !== window.top) {
        try { window.top.location.replace(new URL("../../login.html", location.href).href); return; } catch (_) { /* outro dominio */ }
      }
      exibir();
    });
  }

  iniciar();
  return { lerSessao, limparSessao };
})();
