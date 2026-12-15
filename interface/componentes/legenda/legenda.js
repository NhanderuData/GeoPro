/*
 * Legenda: GeoAtlas.Legenda().render([linha, ...]) com as linhas montadas por:
 *   GeoAtlas.Legenda.rampa(titulo, cores, rotuloFaixa)
 *   GeoAtlas.Legenda.chaves([{ cor, rotulo, forma: "quadrado" | "redondo" | "linha" }])
 */
GeoAtlas.Legenda = () => {
  const el = document.querySelector("[data-legenda]");
  return {
    render(linhas) {
      const visiveis = linhas.filter(Boolean);
      el.innerHTML = visiveis.join("");
      el.hidden = visiveis.length === 0;
    }
  };
};

GeoAtlas.Legenda.rampa = (titulo, cores, faixa) => {
  const { esc } = GeoAtlas;
  return `<div class="atlas-legend-row"><span class="atlas-legend-title">${esc(titulo)}</span>
    <span class="atlas-ramp-swatches">${cores.map(c => `<i style="background:${c}"></i>`).join("")}</span>
    <span class="is-tabular">${esc(faixa)}</span></div>`;
};

GeoAtlas.Legenda.chaves = (chaves, titulo = "") => {
  if (!chaves.length) return "";
  const { esc } = GeoAtlas;
  const forma = { redondo: "is-round", linha: "is-line" };
  return `<div class="atlas-legend-row">${titulo ? `<span class="atlas-legend-title">${esc(titulo)}</span>` : ""}${chaves
    .map(k => `<span class="atlas-legend-key"><i class="atlas-swatch ${forma[k.forma] || ""}" style="background:${k.cor}"></i>${esc(k.rotulo)}</span>`)
    .join("")}</div>`;
};
