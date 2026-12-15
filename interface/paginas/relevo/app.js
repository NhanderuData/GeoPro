/* Relevo 3D: liga dados, cena Plotly e componentes. */
(() => {
  "use strict";

  const G = GeoAtlas;
  const { fmt, esc } = G;
  const D = window.GEOPRO_DADOS;
  const E = D.estatisticas;
  const M = D.municipio;

  const corAltitude = z => G.escala(D.cores.rampa, (z - D.cores.cmin) / (D.cores.cmax - D.cores.cmin || 1));
  const OPCOES_EXAGERO = [1, 2, 4, 8];
  const estado = {
    exagero: 4,
    camadas: { curvas: true, limite: true, prefeitura: true, notaveis: true, eixos: true }
  };

  // ----------------------------------------------------------- componentes
  G.Cabecalho.iniciar({ pagina: "relevo" });
  const dica = G.Dica();
  const status = G.BarraStatus();
  const legenda = G.Legenda();
  const inspetor = G.Inspetor(document.querySelector("[data-inspetor]"));
  const histograma = document.getElementById("histograma");

  const cena = G.Relevo.Cena("cena", D, {
    aoPassar(info, ev) {
      status.coordenadas(info.lat, info.lon, `${fmt.dec(info.z, 1)} m`);
      G.Histograma.marcar(histograma, info.z);
      const linhas = [
        ["Altitude", `${fmt.dec(info.z, 1)} m`],
        ["Acima do ponto mais baixo", `${fmt.dec(info.z - E.min, 0)} m`],
        ["Latitude", fmt.dec(info.lat, 5)],
        ["Longitude", fmt.dec(info.lon, 5)]
      ];
      if (info.declividade != null) linhas.splice(1, 0, ["Declividade", `${fmt.dec(info.declividade, 1)}° (${fmt.dec(Math.tan((info.declividade * Math.PI) / 180) * 100, 1)}%)`]);
      const titulo = info.tipo === "prefeitura" ? D.prefeitura.nome : info.tipo === "notavel" ? info.rotulo : "Terreno";
      dica.mostrar({ titulo, selo: info.tipo === "prefeitura" ? "PM" : "DEM", linhas }, ev);
    },
    aoMover: ev => dica.mover(ev),
    aoSair() {
      dica.esconder();
      G.Histograma.marcar(histograma, null);
    }
  });

  const vistas = G.Abas(document.getElementById("vistas"), v => cena.vista(v));

  G.Abas(
    document.getElementById("exagero"),
    v => { estado.exagero = Number(v); cena.exagero(estado.exagero); renderExagero(); },
    OPCOES_EXAGERO.map(f => ({ valor: f, rotulo: `${f}×` }))
  ).definir(estado.exagero);

  const camadas = G.Camadas({
    estado: estado.camadas,
    grupos: () => [
      { titulo: "Terreno", itens: [
        { chave: "curvas", rotulo: `Curvas de nível (${D.curvas.passo} m)` },
        { chave: "limite", rotulo: "Limite municipal", cor: G.cssVar("--text-primary"), redondo: false }
      ] },
      { titulo: "Referências", itens: [
        { chave: "prefeitura", rotulo: "Prefeitura Municipal", cor: G.cssVar("--danger"), redondo: true },
        { chave: "notaveis", rotulo: "Pontos mais alto e mais baixo", cor: G.cssVar("--accent-highlight"), redondo: true },
        { chave: "eixos", rotulo: "Eixos e grade (km / m)" }
      ] }
    ],
    aoMudar: () => cena.camadas(estado.camadas)
  });

  G.Zoom({ aproximar: () => cena.zoom(0.8), afastar: () => cena.zoom(1.25), restaurar: () => cena.restaurar() });

  // ------------------------------------------------------------- render
  function renderInspetor() {
    inspetor.render({
      sobretitulo: `Relevo · ${M.estado}`,
      titulo: M.nome,
      subtitulo: `Modelo de superfície Copernicus GLO-30 · célula de ~${fmt.int(D.grade.resolucao_m)} m`,
      selo: M.uf,
      indicadores: [
        { rotulo: "Altitude mínima", valor: fmt.dec(E.min, 0), unidade: "m" },
        { rotulo: "Altitude máxima", valor: fmt.dec(E.max, 0), unidade: "m" },
        { rotulo: "Altitude média", valor: fmt.dec(E.media, 0), unidade: "m" },
        { rotulo: "Amplitude", valor: fmt.dec(E.amplitude, 0), unidade: "m" },
        { rotulo: "Declividade média", valor: fmt.dec(E.declividade_media, 1), unidade: "°" },
        { rotulo: "Declividade (P90)", valor: fmt.dec(E.declividade_p90, 1), unidade: "°" },
        { rotulo: "Área do município", valor: fmt.dec(M.area_km2, 1), unidade: "km²" },
        { rotulo: "Prefeitura (altitude)", valor: fmt.dec(D.prefeitura.z, 0), unidade: "m", medidor: (D.prefeitura.z - E.min) / (E.amplitude || 1) }
      ]
    });
  }

  function renderExagero() {
    document.getElementById("exageroRotulo").textContent = estado.exagero === 1 ? "escala real" : `${estado.exagero}× a escala real`;
  }

  function renderHistograma() {
    const h = D.histograma;
    histograma.innerHTML = G.Histograma({ contagem: h.contagem, bordas: h.bordas, cor: corAltitude, unidade: "m", rotulo: "da área" });
    document.getElementById("histogramaRotulo").textContent = `mediana ${fmt.int(E.mediana)} m`;
  }

  function renderNotaveis() {
    const itens = [
      { nome: "Ponto mais alto", p: E.ponto_mais_alto },
      { nome: "Prefeitura Municipal", p: { lat: D.prefeitura.lat, lon: D.prefeitura.lon, z: D.prefeitura.z } },
      { nome: "Ponto mais baixo", p: E.ponto_mais_baixo }
    ];
    document.getElementById("notaveis").innerHTML = itens
      .map(({ nome, p }) => G.Diretorio.linha({
        cor: corAltitude(p.z), nome, sub: fmt.coord(p.lat, p.lon), meta: `${fmt.int(p.z)} m`
      }).replace("atlas-directory-row", "atlas-directory-row is-static"))
      .join("");
  }

  function renderLegenda() {
    const cores = Array.from({ length: 9 }, (_, i) => G.escala(D.cores.rampa, i / 8));
    legenda.render([
      G.Legenda.rampa("Altitude", cores, `${fmt.int(D.cores.cmin)} → ${fmt.int(D.cores.cmax)} m`),
      G.Legenda.chaves([
        { cor: G.cssVar("--text-primary"), rotulo: "Limite municipal", forma: "linha" },
        { cor: G.cssVar("--danger"), rotulo: "Prefeitura", forma: "redondo" },
        { cor: G.cssVar("--accent-highlight"), rotulo: "Extremos", forma: "redondo" }
      ])
    ]);
  }

  G.atalho(e => e.key === "Escape", () => camadas.aberto && camadas.fechar());
  G.tema.aoMudar(() => { cena.tema(); camadas.render(); renderLegenda(); });

  // --------------------------------------------------------------- inicio
  vistas.definir("perspectiva");
  status.semEscala();
  status.texto(`${fmt.dec(E.min, 0)}–${fmt.dec(E.max, 0)} m · passe o cursor sobre o terreno`);
  status.fontes([...D.fontes, "WGS84"]);
  renderInspetor();
  renderExagero();
  renderHistograma();
  renderNotaveis();
  renderLegenda();
})();
