/*
 * Histograma: GeoAtlas.Histograma({ contagem, bordas, cor: centro => css, unidade, rotulo })
 * devolve HTML; GeoAtlas.Histograma.marcar(raiz, valor) realca a classe do valor.
 */
GeoAtlas.Histograma = ({ contagem, bordas, cor, unidade = "", rotulo = "" }) => {
  const max = Math.max(...contagem, 1);
  const total = contagem.reduce((a, b) => a + b, 0) || 1;
  const { fmt } = GeoAtlas;
  const barras = contagem
    .map((n, i) => {
      const centro = (bordas[i] + bordas[i + 1]) / 2;
      const titulo = `${fmt.int(bordas[i])}–${fmt.int(bordas[i + 1])} ${unidade}: ${fmt.pct(n / total)} ${rotulo}`;
      return `<i data-de="${bordas[i]}" data-ate="${bordas[i + 1]}" title="${GeoAtlas.esc(titulo)}" style="height:${((n / max) * 100).toFixed(1)}%;background:${cor(centro)}"></i>`;
    })
    .join("");
  return `<div class="atlas-histogram" data-histograma>${barras}</div>
    <div class="atlas-histogram-axis"><span>${fmt.int(bordas[0])} ${unidade}</span><span>${fmt.int(bordas[bordas.length - 1])} ${unidade}</span></div>`;
};

GeoAtlas.Histograma.marcar = (raiz, valor) => {
  raiz.querySelectorAll("[data-histograma] i").forEach(i => {
    i.classList.toggle("is-marked", valor != null && valor >= Number(i.dataset.de) && valor < Number(i.dataset.ate));
  });
};
