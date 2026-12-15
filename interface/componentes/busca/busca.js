/*
 * Busca (Ctrl+K):
 *   GeoAtlas.Busca({
 *     placeholder,
 *     itens: [{ grupo, nome, detalhe, cor, redondo, chave, abrir }],  // ou funcao que devolve a lista
 *     sugestoes: () => [...]                                         // lista quando o campo esta vazio
 *   })
 * `chave` e o texto pesquisavel (normalizado automaticamente).
 */
GeoAtlas.Busca = ({ placeholder = "Buscar…", itens, sugestoes = () => [] }) => {
  const { esc, norm } = GeoAtlas;
  const modal = document.querySelector("[data-busca]");
  const campo = modal.querySelector("[data-busca-campo]");
  const resultados = modal.querySelector("[data-busca-resultados]");
  campo.placeholder = placeholder;

  let indice = null;
  let achados = [];
  let ativo = 0;

  const lista = () => {
    if (!indice) indice = (typeof itens === "function" ? itens() : itens).map(i => ({ ...i, _chave: norm(`${i.nome} ${i.chave || ""}`) }));
    return indice;
  };

  function render() {
    const q = norm(campo.value.trim());
    achados = (q ? lista().filter(i => i._chave.includes(q)) : sugestoes()).slice(0, 40);
    ativo = Math.min(ativo, Math.max(0, achados.length - 1));
    let html = "";
    let grupo = null;
    achados.forEach((h, i) => {
      if (h.grupo !== grupo) { grupo = h.grupo; html += `<div class="atlas-search-section">${esc(grupo)}</div>`; }
      html += `<div class="atlas-search-item ${i === ativo ? "is-active" : ""}" data-busca-indice="${i}">
        <span class="atlas-swatch ${h.redondo ? "is-round" : ""}" style="background:${h.cor || "var(--text-dim)"}"></span>
        <span><div class="atlas-search-name">${esc(h.nome)}</div><div class="atlas-search-detail">${esc(h.detalhe || "")}</div></span>
        <span class="atlas-search-detail">↵</span></div>`;
    });
    resultados.innerHTML = html || `<div class="atlas-empty">Nada encontrado para “${esc(campo.value)}”</div>`;
  }

  const abrir = () => {
    modal.classList.add("is-open");
    campo.value = "";
    ativo = 0;
    render();
    setTimeout(() => campo.focus(), 0);
  };
  const fechar = () => modal.classList.remove("is-open");
  const escolher = i => { const h = achados[i]; if (h) { fechar(); h.abrir(); } };

  document.querySelectorAll("[data-busca-botao]").forEach(b => b.addEventListener("click", abrir));
  modal.addEventListener("click", e => {
    if (e.target === modal) fechar();
    const item = e.target.closest("[data-busca-indice]");
    if (item) escolher(Number(item.dataset.buscaIndice));
  });
  campo.addEventListener("input", () => { ativo = 0; render(); });
  campo.addEventListener("keydown", e => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      ativo = (ativo + (e.key === "ArrowDown" ? 1 : -1) + achados.length) % Math.max(1, achados.length);
      render();
      resultados.querySelector(".is-active")?.scrollIntoView({ block: "nearest" });
    } else if (e.key === "Enter") {
      escolher(ativo);
    }
  });
  GeoAtlas.atalho(e => (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k", e => { e.preventDefault(); abrir(); });

  return {
    abrir,
    fechar,
    get aberta() { return modal.classList.contains("is-open"); },
    /** Recria o indice (ex.: cores mudaram com o tema). */
    reindexar() { indice = null; }
  };
};
