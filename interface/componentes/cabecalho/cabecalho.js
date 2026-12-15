/* Cabecalho: marca a pagina atual na navegacao e liga os botoes de tema e tela cheia. */
GeoAtlas.Cabecalho = {
  iniciar({ pagina }) {
    document.querySelectorAll("[data-navegacao] [data-pagina]").forEach(a => {
      if (a.dataset.pagina === pagina) a.setAttribute("aria-current", "page");
      else a.removeAttribute("aria-current");
    });
    document.querySelectorAll('[data-acao="tema"]').forEach(b => b.addEventListener("click", () => GeoAtlas.tema.alternar()));
    document.querySelectorAll('[data-acao="tela-cheia"]').forEach(b =>
      b.addEventListener("click", () => {
        if (document.fullscreenElement) document.exitFullscreen();
        else document.documentElement.requestFullscreen?.();
      })
    );
  }
};
