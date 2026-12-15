/*
 * Dica: GeoAtlas.Dica()
 *   dica.mostrar({ titulo, selo, linhas: [[rotulo, valor], ...] }, eventoMouse)
 *   dica.mover(eventoMouse)
 *   dica.esconder()
 */
GeoAtlas.Dica = () => {
  const el = document.querySelector("[data-dica]");
  const { esc } = GeoAtlas;
  let chave = null;

  const mover = ev => {
    if (!ev) return;
    const w = el.offsetWidth || 240;
    const h = el.offsetHeight || 150;
    let x = ev.clientX + 16;
    let y = ev.clientY + 16;
    if (x + w > innerWidth - 16) x = ev.clientX - w - 12;
    if (y + h > innerHeight - 16) y = ev.clientY - h - 12;
    el.style.transform = "";
    el.style.left = `${Math.max(16, x)}px`;
    el.style.top = `${Math.max(16, y)}px`;
  };

  return {
    mostrar({ titulo, selo = "", linhas = [], id = null }, ev) {
      const nova = id ?? `${titulo}|${linhas.map(l => l.join(":")).join("|")}`;
      if (nova !== chave) {
        chave = nova;
        el.innerHTML = `
          <div class="atlas-tooltip-head">
            <span class="atlas-tooltip-title">${esc(titulo)}</span>
            ${selo ? `<span class="atlas-uf-pill">${esc(selo)}</span>` : ""}
          </div>
          ${linhas.length ? `<div class="atlas-tooltip-body is-tabular">${linhas
            .map(([k, v]) => `<div class="atlas-tooltip-line"><span>${esc(k)}</span><b>${esc(v)}</b></div>`)
            .join("")}</div>` : ""}`;
      }
      el.classList.add("is-visible");
      mover(ev);
    },
    mover,
    esconder() { el.classList.remove("is-visible"); chave = null; }
  };
};
