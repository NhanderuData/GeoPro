/*
 * Diretorio: lista com abas e filtro.
 *   const dir = GeoAtlas.Diretorio(el, { abas, placeholder, aoMudar });
 *   dir.render(titulo, linhasHtml)   // use GeoAtlas.Diretorio.linha(...) para cada linha
 *   dir.aba / dir.filtro              // estado atual (filtro ja normalizado)
 */
GeoAtlas.Diretorio = (el, { abas = [], placeholder = "Filtrar…", aoMudar = () => {} } = {}) => {
  const parte = nome => el.querySelector(`[data-diretorio-${nome}]`);
  const filtro = parte("filtro");
  filtro.placeholder = placeholder;
  const seletor = GeoAtlas.Abas(parte("abas"), () => aoMudar(), abas);
  parte("abas").hidden = abas.length < 2;
  filtro.addEventListener("input", () => aoMudar());
  return {
    get aba() { return seletor.valor; },
    definirAba(v) { seletor.definir(v); aoMudar(); },
    get filtro() { return GeoAtlas.norm(filtro.value.trim()); },
    get lista() { return parte("lista"); },
    render(titulo, linhas, vazio = "Nada encontrado") {
      parte("titulo").textContent = titulo;
      parte("lista").innerHTML = linhas.join("") || `<div class="atlas-empty">${GeoAtlas.esc(vazio)}</div>`;
    }
  };
};

/** Linha padrao: amostra de cor, nome, subtitulo e metrica. `dados` vira atributos data-*. */
GeoAtlas.Diretorio.linha = ({ cor, redondo = false, nome, sub = "", meta = "", selecionado = false, dados = {} }) => {
  const { esc } = GeoAtlas;
  const attrs = Object.entries(dados).map(([k, v]) => `data-${k}="${esc(v)}"`).join(" ");
  return `<button type="button" class="atlas-directory-row ${selecionado ? "is-selected" : ""}" ${attrs}>
    <span class="atlas-swatch ${redondo ? "is-round" : ""}" style="background:${cor}"></span>
    <span><span class="atlas-directory-name">${esc(nome)}</span>${sub ? `<span class="atlas-directory-sub">${esc(sub)}</span>` : ""}</span>
    <span class="atlas-directory-meta">${esc(meta)}</span>
  </button>`;
};
