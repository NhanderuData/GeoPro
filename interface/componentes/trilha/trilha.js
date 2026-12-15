/*
 * Trilha: GeoAtlas.Trilha(el).render([{ rotulo, acao }]).
 * O ultimo item e o atual; os demais sao clicaveis quando tem `acao`.
 */
GeoAtlas.Trilha = el => {
  let itens = [];
  el.addEventListener("click", e => {
    const b = e.target.closest("[data-trilha-indice]");
    if (b) itens[Number(b.dataset.trilhaIndice)]?.acao?.();
  });
  return {
    render(novos) {
      itens = novos;
      const { esc } = GeoAtlas;
      el.innerHTML = itens
        .map((item, i) => {
          const atual = i === itens.length - 1;
          const rotulo = item.rotulo.length > 30 ? `${item.rotulo.slice(0, 29)}…` : item.rotulo;
          return `${i ? '<span class="atlas-crumb-sep">›</span>' : ""}<button type="button" class="${atual ? "is-current" : ""}" data-trilha-indice="${i}" title="${esc(item.rotulo)}">${esc(rotulo)}</button>`;
        })
        .join("");
    }
  };
};
