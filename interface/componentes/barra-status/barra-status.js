/*
 * Barra de status:
 *   const status = GeoAtlas.BarraStatus();
 *   status.coordenadas(lat, lon, extra)  // ex.: extra = "812 m"
 *   status.escala(metrosPorPixel)       // escolhe um passo "redondo" de 24 a 150 px
 *   status.semEscala()                  // esconde a regua (cenas 3D)
 *   status.fontes(["IBGE", ...])
 */
GeoAtlas.BarraStatus = () => {
  const q = nome => document.querySelector(`[data-status-${nome}]`);
  const passos = [10, 20, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000, 50000];
  return {
    texto(t) { q("leitura").textContent = t; },
    coordenadas(lat, lon, extra = "") {
      q("leitura").textContent = GeoAtlas.fmt.coord(lat, lon) + (extra ? `  ·  ${extra}` : "");
    },
    escala(mpp) {
      const alvo = mpp * 90;
      let escolhido = passos[0];
      for (const s of passos) if (s <= alvo * 1.35) escolhido = s;
      q("regua").style.width = `${Math.max(24, Math.min(150, Math.round(escolhido / mpp)))}px`;
      q("valor").textContent = escolhido >= 1000 ? `${GeoAtlas.fmt.int(escolhido / 1000)} km` : `${escolhido} m`;
    },
    semEscala() { q("escala").hidden = true; q("divisor").hidden = true; },
    fontes(lista) { q("fontes").textContent = lista.join(" · "); }
  };
};
