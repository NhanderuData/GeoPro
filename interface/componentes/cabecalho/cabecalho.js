/* Cabecalho: marca a pagina atual na navegacao e liga os botoes de tema e tela cheia. */
GeoAtlas.Cabecalho = {
  iniciar({ pagina }) {
    document.querySelectorAll("[data-navegacao] [data-pagina]").forEach(a => {
      if (a.dataset.pagina === pagina) a.setAttribute("aria-current", "page");
      else a.removeAttribute("aria-current");
    });
    // Transicao suave: esmaece a pagina atual antes de abrir a outra.
    const SAIDA_MS = matchMedia("(prefers-reduced-motion: reduce)").matches ? 0 : 260;
    document.querySelectorAll("[data-navegacao] [data-pagina]").forEach(a =>
      a.addEventListener("click", e => {
        if (a.dataset.pagina === pagina) return e.preventDefault();
        if (e.ctrlKey || e.metaKey || e.shiftKey || e.button !== 0) return; // nova aba: comportamento normal
        e.preventDefault();
        document.documentElement.classList.add("atlas-saindo");
        setTimeout(() => { location.href = a.href; }, SAIDA_MS);
      })
    );
    // Ao voltar pelo historico (cache do navegador), a pagina nao pode ficar apagada.
    addEventListener("pageshow", () => document.documentElement.classList.remove("atlas-saindo"));

    document.querySelectorAll('[data-acao="tema"]').forEach(b => b.addEventListener("click", () => GeoAtlas.tema.alternar()));
    document.querySelectorAll('[data-acao="tela-cheia"]').forEach(b =>
      b.addEventListener("click", () => {
        if (document.fullscreenElement) document.exitFullscreen();
        else document.documentElement.requestFullscreen?.();
      })
    );
  }
};
