/*
 * Camadas: popover com caixas de selecao agrupadas.
 *   const camadas = GeoAtlas.Camadas({
 *     estado: { chave: true, ... },
 *     grupos: () => [{ titulo, itens: [{ chave, rotulo, contagem, cor, redondo }] }],
 *       // opcao exclusiva: { radio: "base", valor: "satelite", rotulo } -> estado.base = "satelite"
 *     nota: "texto opcional",
 *     aoMudar: (chave, valor) => ...   // valor: true/false (caixa) ou o valor da opcao (radio)
 *   });
 * `grupos` e uma funcao para que cores acompanhem o tema (camadas.render()).
 */
GeoAtlas.Camadas = ({ estado, grupos, nota = "", aoMudar }) => {
  const popover = document.querySelector("[data-camadas]");
  const botao = document.querySelector("[data-camadas-botao]");
  const { esc } = GeoAtlas;

  function render() {
    popover.innerHTML =
      grupos()
        .map(
          g => `<div class="atlas-popover-title">${esc(g.titulo)}</div>` +
            g.itens
              .map(
                i => `<label class="atlas-toggle-row">
                  ${i.cor ? `<i class="atlas-swatch ${i.redondo ? "is-round" : ""}" style="background:${i.cor}"></i>` : ""}
                  <span>${esc(i.rotulo)}</span>${i.contagem != null ? `<small>${i.contagem}</small>` : ""}
                  ${i.radio
                    ? `<input type="radio" name="camada-${esc(i.radio)}" data-radio="${esc(i.radio)}" value="${esc(i.valor)}" ${estado[i.radio] === i.valor ? "checked" : ""}>`
                    : `<input type="checkbox" data-camada="${esc(i.chave)}" ${estado[i.chave] ? "checked" : ""}>`}
                </label>`
              )
              .join("")
        )
        .join("") + (nota ? `<div class="atlas-note is-warning">${esc(nota)}</div>` : "");
  }

  const abrir = aberto => {
    popover.classList.toggle("is-open", aberto);
    botao.classList.toggle("is-open", aberto);
    botao.setAttribute("aria-expanded", String(aberto));
  };

  botao.addEventListener("click", e => { e.stopPropagation(); abrir(!popover.classList.contains("is-open")); });
  document.addEventListener("click", e => { if (!popover.contains(e.target) && !botao.contains(e.target)) abrir(false); });
  popover.addEventListener("change", e => {
    const { camada, radio } = e.target.dataset;
    if (camada) {
      estado[camada] = e.target.checked;
      aoMudar(camada, e.target.checked);
    } else if (radio) {
      estado[radio] = e.target.value;
      aoMudar(radio, e.target.value);
    }
  });

  render();
  return {
    render,
    get aberto() { return popover.classList.contains("is-open"); },
    fechar: () => abrir(false),
    /** Muda por codigo (ex.: ao abrir um item de uma camada oculta). */
    definir(chave, valor, notificar = true) {
      if (estado[chave] === valor) return;
      estado[chave] = valor;
      render();
      if (notificar) aoMudar(chave, valor);
    }
  };
};
