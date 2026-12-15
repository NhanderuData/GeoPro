/* Tela de entrada: relevo do municipio como arte, numeros-chave e tema. */
(() => {
  const D = window.GEOPRO_DADOS;
  const { fmt, esc } = GeoAtlas;
  const N = D.numeros;
  const A = D.arte;

  document.getElementById("tag").textContent = `${D.municipio.nome} · ${D.municipio.uf}`;

  // Relevo sombreado + contorno do municipio, na mesma escala (viewBox em pixels da imagem).
  document.getElementById("arte").innerHTML = `
    <svg viewBox="0 0 ${A.largura} ${A.altura}" preserveAspectRatio="xMidYMid meet">
      <defs>
        <filter id="entrada-brilho" x="-20%" y="-20%" width="140%" height="140%">
          <feGaussianBlur stdDeviation="10"/>
        </filter>
      </defs>
      <path class="entrada-arte-halo" d="${A.contorno}" filter="url(#entrada-brilho)"/>
      <image href="${A.imagem}" width="${A.largura}" height="${A.altura}"/>
      <path class="entrada-arte-contorno" d="${A.contorno}"/>
    </svg>`;

  const numeros = [
    [fmt.int(N.populacao), "habitantes"],
    [fmt.int(N.setores), "setores censitários"],
    [`${fmt.dec(N.area_km2, 0)} km²`, "de território"],
    [`${fmt.int(N.alt_min)}–${fmt.int(N.alt_max)} m`, "de altitude"]
  ];
  document.getElementById("numeros").innerHTML = numeros
    .map(([valor, rotulo]) => `<div><dt>${esc(valor)}</dt><dd>${esc(rotulo)}</dd></div>`)
    .join("");

  document.querySelectorAll('[data-acao="tema"]').forEach(b => b.addEventListener("click", () => GeoAtlas.tema.alternar()));
})();
