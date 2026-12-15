/*
 * Abas: grupo de botoes [data-valor] com um selecionado.
 *   const abas = GeoAtlas.Abas(elemento, valor => ...);
 *   abas.definir("densidade");
 * Se o elemento estiver vazio, `opcoes` ([{valor, rotulo}]) cria os botoes.
 */
GeoAtlas.Abas = (el, aoMudar, opcoes = null) => {
  if (opcoes) {
    el.innerHTML = opcoes
      .map(o => `<button type="button" role="tab" data-valor="${GeoAtlas.esc(o.valor)}">${GeoAtlas.esc(o.rotulo)}</button>`)
      .join("");
  }
  let valor = null;
  const api = {
    get valor() { return valor; },
    definir(v, notificar = false) {
      valor = String(v);
      el.querySelectorAll("[data-valor]").forEach(b => b.setAttribute("aria-selected", String(b.dataset.valor === valor)));
      if (notificar && aoMudar) aoMudar(valor);
    }
  };
  el.addEventListener("click", e => {
    const b = e.target.closest("[data-valor]");
    if (b && el.contains(b) && b.dataset.valor !== valor) api.definir(b.dataset.valor, true);
  });
  const inicial = el.querySelector('[aria-selected="true"]') || el.querySelector("[data-valor]");
  if (inicial) api.definir(inicial.dataset.valor);
  return api;
};
