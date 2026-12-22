/* Relevo 3D Turbinado: liga dados, cena Plotly WebGL, draping 3D, perfil topografico A->B e simulador de cheia. */
(() => {
  "use strict";

  const G = GeoAtlas;
  const { fmt, esc } = G;
  const D = window.GEOPRO_DADOS;
  const E = D.estatisticas;
  const M = D.municipio;
  const S = D.sobreposicoes || {};
  const U3 = D.uso_solo_3d?.disponivel ? D.uso_solo_3d : null;

  const corAltitude = z => G.escala(D.cores.rampa, (z - D.cores.cmin) / (D.cores.cmax - D.cores.cmin || 1));
  const OPCOES_EXAGERO = [1, 2, 4, 8];

  if (!U3) {
    const abaUso = document.getElementById("abaPinturaUso");
    if (abaUso) abaUso.hidden = true;
  }

  // ----------------------------------------------------------- componentes
  G.Cabecalho.iniciar({ pagina: "relevo" });
  const dica = G.Dica();
  const status = G.BarraStatus();
  const legenda = G.Legenda();
  const inspetor = G.Inspetor(document.querySelector("[data-inspetor]"));
  const histograma = document.getElementById("histograma");

  const boxPerfil = document.getElementById("boxPerfil");
  const btnPerfilIniciar = document.getElementById("btnPerfilIniciar");
  const btnPerfilLimpar = document.getElementById("btnPerfilLimpar");
  const perfilStatus = document.getElementById("perfilStatus");
  const perfilResultado = document.getElementById("perfilResultado");

  const sliderCheia = document.getElementById("sliderCheia");
  const cheiaRotulo = document.getElementById("cheiaRotulo");
  const cheiaResumo = document.getElementById("cheiaResumo");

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
      if (info.declividade != null) {
        linhas.splice(1, 0, ["Declividade", `${fmt.dec(info.declividade, 1)}° (${fmt.dec(Math.tan((info.declividade * Math.PI) / 180) * 100, 1)}%)`]);
      }
      if (info.classeUso) linhas.splice(2, 0, ["Uso do solo (10 m)", info.classeUso]);
      if (info.subtipo) linhas.unshift(["Tipo", info.subtipo]);

      const mapaSelo = { prefeitura: "PM", saude: "UBS", educacao: "EDU", notavel: "DEM", terreno: "DEM" };
      const titulo = info.tipo === "prefeitura" ? D.prefeitura.nome : info.rotulo || "Terreno";
      dica.mostrar({ titulo, selo: mapaSelo[info.tipo] || "3D", linhas }, ev);
    },
    aoMover: ev => dica.mover(ev),
    aoSair() {
      dica.esconder();
      G.Histograma.marcar(histograma, null);
    },
    aoPerfil(ev) {
      if (ev.etapa === "aguardando_b") {
        perfilStatus.innerHTML = `Ponto <b>A</b> fixado (${fmt.int(ev.a.z)} m). Agora clique no <b>Ponto B</b> sobre o relevo 3D…`;
      } else if (ev.etapa === "pronto") {
        btnPerfilIniciar.classList.remove("is-active");
        btnPerfilIniciar.textContent = "✂️ Novo corte A → B";
        boxPerfil.classList.remove("is-active");
        btnPerfilLimpar.hidden = false;
        perfilStatus.hidden = true;
        renderGraficoPerfil(ev.perfil);
      }
    }
  });

  const estado = {
    exagero: 4,
    pintura: "altitude",
    cheiaAtiva: false,
    camadas: cena.estadoCamadasInicial()
  };

  const vistas = G.Abas(document.getElementById("vistas"), v => cena.vista(v));
  const pinturaAbas = G.Abas(document.getElementById("pintura3d"), modo => {
    estado.pintura = modo;
    cena.pintura(modo);
    renderLegenda();
  });

  G.Abas(
    document.getElementById("exagero"),
    v => { estado.exagero = Number(v); cena.exagero(estado.exagero); renderExagero(); },
    OPCOES_EXAGERO.map(f => ({ valor: f, rotulo: `${f}×` }))
  ).definir(estado.exagero);

  const camadas = G.Camadas({
    estado: estado.camadas,
    grupos: () => [
      { titulo: "Terreno 3D", itens: [
        { chave: "curvas", rotulo: `Curvas de nível (${D.curvas.passo} m)` },
        { chave: "limite", rotulo: "Limite municipal", cor: G.cssVar("--text-primary"), redondo: false },
        { chave: "eixos", rotulo: "Eixos e grade (km / m)" }
      ] },
      { titulo: "Sobreposições Territoriais (3D Draping)", itens: [
        ...(S.hidrografia?.x?.length ? [{ chave: "hidrografia", rotulo: "Rios e córregos nos vales", contagem: S.hidrografia.quantidade, cor: "#38bdf8" }] : []),
        ...(S.vias?.x?.length ? [{ chave: "vias", rotulo: "Rodovias e vias principais", contagem: S.vias.quantidade, cor: "#94a3b8" }] : []),
        ...(S.saude?.length ? [{ chave: "saude", rotulo: "Unidades de saúde (UBS/CNES)", contagem: S.saude.length, cor: "#f472b6", redondo: true }] : []),
        ...(S.educacao?.length ? [{ chave: "educacao", rotulo: "Escolas e creches", contagem: S.educacao.length, cor: "#a78bfa", redondo: true }] : [])
      ] },
      { titulo: "Referências", itens: [
        { chave: "prefeitura", rotulo: "Prefeitura Municipal", cor: G.cssVar("--danger"), redondo: true },
        { chave: "notaveis", rotulo: "Pontos mais alto e mais baixo", cor: G.cssVar("--accent-highlight"), redondo: true }
      ] }
    ],
    aoMudar: () => {
      cena.camadas(estado.camadas);
      renderLegenda();
    }
  });

  G.Zoom({ aproximar: () => cena.zoom(0.8), afastar: () => cena.zoom(1.25), restaurar: () => cena.restaurar() });

  // ------------------------------------------------ Perfil Topografico SVG
  function renderGraficoPerfil(pf) {
    const W = 286, H = 108, padL = 32, padR = 10, padT = 12, padB = 20;
    const gw = W - padL - padR;
    const gh = H - padT - padB;
    const z0 = Math.min(pf.zMin, pf.a.z, pf.b.z) - 4;
    const z1 = Math.max(pf.zMax, pf.a.z + 4, pf.b.z + 4);
    const dz = Math.max(1, z1 - z0);
    const dMax = Math.max(0.01, pf.distKm);

    const sx = d => (padL + (d / dMax) * gw).toFixed(1);
    const sy = z => (padT + gh - ((z - z0) / dz) * gh).toFixed(1);

    const ptsLinha = pf.amostras.map(a => `${sx(a.dKm)},${sy(a.z)}`).join(" ");
    const ptsArea = `${sx(0)},${(padT + gh).toFixed(1)} ${ptsLinha} ${sx(dMax)},${(padT + gh).toFixed(1)}`;
    const corVisada = pf.visadaLivre ? "#4ade80" : "#f87171";

    perfilResultado.innerHTML = `
      <svg class="relevo-perfil-svg" viewBox="0 0 ${W} ${H}" aria-label="Gráfico de perfil topográfico">
        <defs>
          <linearGradient id="gradPerfil3d" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stop-color="#facc15" stop-opacity="0.42"/>
            <stop offset="100%" stop-color="#facc15" stop-opacity="0.04"/>
          </linearGradient>
        </defs>
        <line x1="${padL}" y1="${padT}" x2="${W - padR}" y2="${padT}" stroke="currentColor" stroke-opacity="0.12" stroke-dasharray="2 2"/>
        <line x1="${padL}" y1="${padT + gh}" x2="${W - padR}" y2="${padT + gh}" stroke="currentColor" stroke-opacity="0.2"/>
        <polygon points="${ptsArea}" fill="url(#gradPerfil3d)"/>
        <line x1="${sx(0)}" y1="${sy(pf.a.z + 2)}" x2="${sx(dMax)}" y2="${sy(pf.b.z + 2)}" stroke="${corVisada}" stroke-width="1.5" stroke-dasharray="4 3"/>
        <polyline points="${ptsLinha}" fill="none" stroke="#facc15" stroke-width="2" stroke-linejoin="round"/>
        <circle cx="${sx(0)}" cy="${sy(pf.a.z)}" r="3.2" fill="#facc15"/>
        <circle cx="${sx(dMax)}" cy="${sy(pf.b.z)}" r="3.2" fill="#facc15"/>
        <text x="4" y="${padT + 8}" fill="currentColor" opacity="0.65" font-size="9" font-family="monospace">${fmt.int(z1)}m</text>
        <text x="4" y="${padT + gh}" fill="currentColor" opacity="0.65" font-size="9" font-family="monospace">${fmt.int(z0)}m</text>
        <text x="${padL}" y="${H - 5}" fill="currentColor" opacity="0.7" font-size="9" font-family="monospace">A (0 km)</text>
        <text x="${W - padR}" y="${H - 5}" text-anchor="end" fill="currentColor" opacity="0.7" font-size="9" font-family="monospace">B (${fmt.dec(dMax, 2)} km)</text>
      </svg>
      <div class="relevo-perfil-kpis">
        <span>Distância: <b>${fmt.dec(pf.distKm, 2)} km</b></span>
        <span>Desnível A→B: <b>${pf.desnivelM >= 0 ? "+" : ""}${fmt.int(pf.desnivelM)} m</b></span>
        <span>Subida / Descida: <b>+${fmt.int(pf.ganhoSubidaM)} / -${fmt.int(pf.perdaDescidaM)} m</b></span>
        <span>Rampa máx.: <b>${fmt.dec(pf.rampaMaxPct, 1)}%</b></span>
      </div>
      <div class="relevo-visada-badge ${pf.visadaLivre ? "is-ok" : "is-blocked"}">
        ${pf.visadaLivre
          ? "👁️ Visada direta livre entre A e B (+2 m)"
          : `⛰️ Visada obstruída em ${fmt.dec(pf.maxObstrucaoM, 0)} m (no km ${fmt.dec(pf.kmObstrucao, 1)})`}
      </div>`;
    perfilResultado.hidden = false;
  }

  btnPerfilIniciar.addEventListener("click", () => {
    if (cena.mirandoPerfil) {
      cena.limparPerfil();
      btnPerfilIniciar.classList.remove("is-active");
      boxPerfil.classList.remove("is-active");
      btnPerfilIniciar.textContent = "✂️ Traçar linha A → B no terreno 3D";
      perfilStatus.hidden = false;
      perfilStatus.textContent = "Clique para escolher dois pontos sobre o relevo e analisar desnível, rampa máxima e visada direta.";
      return;
    }
    cena.iniciarPerfil();
    btnPerfilIniciar.classList.add("is-active");
    boxPerfil.classList.add("is-active");
    btnPerfilLimpar.hidden = true;
    perfilResultado.hidden = true;
    perfilStatus.hidden = false;
    btnPerfilIniciar.textContent = "Cancelar seleção (Esc)";
    perfilStatus.innerHTML = "Clique no <b>Ponto A</b> diretamente sobre a superfície 3D…";
  });

  btnPerfilLimpar.addEventListener("click", () => {
    cena.limparPerfil();
    btnPerfilLimpar.hidden = true;
    perfilResultado.hidden = true;
    perfilStatus.hidden = false;
    btnPerfilIniciar.textContent = "✂️ Traçar linha A → B no terreno 3D";
    perfilStatus.textContent = "Clique para escolher dois pontos sobre o relevo e analisar desnível, rampa máxima e visada direta.";
  });

  // ------------------------------------------------ Simulador de Cheia 3D
  sliderCheia.addEventListener("input", () => {
    const val = Number(sliderCheia.value) || 0;
    const res = cena.definirCheia(val);
    estado.cheiaAtiva = res.ativa;
    if (!res.ativa) {
      cheiaRotulo.textContent = "Desligado";
      cheiaResumo.textContent = "Arraste para simular elevação do nível d'água (+0,5 m a +25 m acima dos fundos de vale).";
    } else {
      cheiaRotulo.textContent = `+${fmt.dec(res.laminaM, 1)} m (cota ${fmt.int(res.cotaM)} m)`;
      cheiaResumo.innerHTML = `Área inundada na cota <b>${fmt.int(res.cotaM)} m</b>: <b style="color:#38bdf8">${fmt.dec(res.areaKm2, 2)} km²</b> (${fmt.pct(res.pct, 1)} do território municipal).`;
    }
    renderLegenda();
  });

  // ------------------------------------------------------------- render
  function renderInspetor() {
    inspetor.render({
      sobretitulo: `Relevo 3D · ${M.estado}`,
      titulo: M.nome,
      subtitulo: `Copernicus GLO-30 · célula de ~${fmt.int(D.grade.resolucao_m)} m`,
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
    const blocos = [];
    if (estado.pintura === "declividade") {
      const cls = D.cores.classes_declividade || [
        { nome: "Plano", cor: "#1a9850" }, { nome: "Suave ond.", cor: "#91cf60" },
        { nome: "Ondulado", cor: "#fee08b" }, { nome: "Forte ond.", cor: "#fc8d59" },
        { nome: "Montanhoso", cor: "#d73027" }
      ];
      blocos.push(G.Legenda.chaves(cls.slice(0, 5).map(c => ({ cor: c.cor, rotulo: c.nome })), "Declividade (EMBRAPA)"));
    } else if (estado.pintura === "uso_solo" && U3) {
      blocos.push(G.Legenda.chaves(
        U3.classes.filter(c => c.fracao >= 0.005).map(c => ({ cor: c.cor, rotulo: `${c.nome.split("/")[0].trim()} ${fmt.pct(c.fracao, 0)}` })),
        "Uso do solo 3D (10 m)"
      ));
    } else {
      const cores = Array.from({ length: 9 }, (_, i) => G.escala(D.cores.rampa, i / 8));
      blocos.push(G.Legenda.rampa("Altitude", cores, `${fmt.int(D.cores.cmin)} → ${fmt.int(D.cores.cmax)} m`));
    }

    const refs = [];
    if (estado.camadas.limite) refs.push({ cor: G.cssVar("--text-primary"), rotulo: "Limite", forma: "linha" });
    if (estado.camadas.hidrografia && S.hidrografia?.x?.length) refs.push({ cor: "#38bdf8", rotulo: "Rios 3D", forma: "linha" });
    if (estado.camadas.vias && S.vias?.x?.length) refs.push({ cor: "#94a3b8", rotulo: "Rodovias 3D", forma: "linha" });
    if (estado.camadas.saude && S.saude?.length) refs.push({ cor: "#f472b6", rotulo: "UBS", forma: "redondo" });
    if (estado.camadas.educacao && S.educacao?.length) refs.push({ cor: "#a78bfa", rotulo: "Escolas", forma: "redondo" });
    if (estado.camadas.prefeitura) refs.push({ cor: G.cssVar("--danger"), rotulo: "Prefeitura", forma: "redondo" });
    if (estado.cheiaAtiva) refs.push({ cor: "#0284c7", rotulo: "Lâmina de cheia" });
    blocos.push(G.Legenda.chaves(refs));
    legenda.render(blocos);
  }

  G.atalho(e => e.key === "Escape", () => {
    if (cena.mirandoPerfil) {
      btnPerfilIniciar.click();
      return;
    }
    if (camadas.aberto) camadas.fechar();
  });
  G.tema.aoMudar(() => { cena.tema(); camadas.render(); renderLegenda(); });

  // --------------------------------------------------------------- inicio
  vistas.definir("perspectiva");
  pinturaAbas.definir("altitude");
  status.semEscala();
  status.texto(`${fmt.dec(E.min, 0)}–${fmt.dec(E.max, 0)} m · passe o cursor sobre o terreno`);
  status.fontes([...D.fontes, "WGS84"]);
  renderInspetor();
  renderExagero();
  renderHistograma();
  renderNotaveis();
  renderLegenda();
})();
