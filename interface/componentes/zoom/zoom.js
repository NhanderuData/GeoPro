/* Zoom: GeoAtlas.Zoom({ aproximar, afastar, restaurar }) liga botoes e atalhos + - 0. */
GeoAtlas.Zoom = acoes => {
  document.querySelectorAll("[data-zoom]").forEach(b => b.addEventListener("click", () => acoes[b.dataset.zoom]?.()));
  const teclas = { "+": "aproximar", "=": "aproximar", "-": "afastar", "0": "restaurar" };
  GeoAtlas.atalho((e, digitando) => !digitando && !e.ctrlKey && !e.metaKey && teclas[e.key], e => acoes[teclas[e.key]]?.());
};
