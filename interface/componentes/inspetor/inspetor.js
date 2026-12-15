/*
 * Inspetor: GeoAtlas.Inspetor(el).render({
 *   sobretitulo, titulo, subtitulo, selo,
 *   indicadores: [{ rotulo, valor, unidade, medidor (0..1) }],
 *   extra: html
 * })
 * `valor` e inserido como HTML ja formatado; textos livres devem passar por GeoAtlas.esc.
 */
GeoAtlas.Inspetor = el => {
  const parte = nome => el.querySelector(`[data-inspetor-${nome}]`);
  const indicador = ({ rotulo, valor, unidade = "", medidor = null }) => `
    <div class="atlas-stat-item">
      <span class="atlas-stat-label">${GeoAtlas.esc(rotulo)}</span>
      <span class="atlas-stat-value is-tabular">${valor}${unidade ? `<small>${GeoAtlas.esc(unidade)}</small>` : ""}</span>
      ${medidor != null ? `<div class="atlas-meter"><i style="width:${Math.max(2, Math.min(100, medidor * 100)).toFixed(1)}%"></i></div>` : ""}
    </div>`;
  return {
    render({ sobretitulo = "", titulo = "", subtitulo = "", selo = "", indicadores = [], extra = "" }) {
      parte("sobretitulo").textContent = sobretitulo;
      parte("titulo").textContent = titulo;
      parte("subtitulo").textContent = subtitulo;
      parte("selo").textContent = selo;
      parte("selo").hidden = !selo;
      parte("indicadores").innerHTML = indicadores.filter(Boolean).map(indicador).join("");
      parte("extra").innerHTML = extra;
    }
  };
};
