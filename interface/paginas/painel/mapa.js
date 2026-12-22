/*
 * Mapa do painel (Leaflet): cria as camadas, aplica estilos e emite eventos.
 * Suporta:
 *   - Cobertura dinamica por Raio Linear (1,5 km), Isocrona 15 min a pe (Tobler) e Isocrona 10 min Ambulancia;
 *   - Camada raster de Uso e Cobertura do Solo (ESA WorldCover 10 m) alem de Relevo e Declividade.
 */
GeoAtlas.Painel.Mapa = (elementoId, D, tematica, eventos) => {
  const { cssVar, tema } = GeoAtlas;

  const map = L.map(elementoId, {
    zoomControl: false,
    attributionControl: false,
    zoomSnap: 0.25,
    zoomDelta: 0.5,
    wheelPxPerZoomLevel: 90,
    minZoom: 9,
    maxZoom: 18
  });

  // Ordem de empilhamento das camadas.
  ["fundo", "terreno", "uso_solo", "mascara", "setores", "alcance", "faixa", "hidrografia", "vias", "limite", "simulacao", "pontos"].forEach((nome, i) => {
    map.createPane(`p_${nome}`).style.zIndex = String(200 + i * 20 + (nome === "pontos" || nome === "simulacao" ? 300 : 0));
  });

  let vista = { modo: "populacao", selecao: null, estilo: "geoatlas", base: "neutro", modoAlcance: "caminhada" };
  const comFundo = () => vista.base !== "neutro";
  let realcado = null;
  const cor = {
    linha: () => (tema.atual() === "light" ? "rgba(17,16,16,0.55)" : "rgba(250,250,249,0.55)"),
    bordaSetor: () =>
      comFundo() ? "rgba(255,255,255,0.85)" : tema.atual() === "light" ? "rgba(17,16,16,0.28)" : "rgba(250,250,249,0.22)"
  };

  const interativo = (tipo, objeto, extra = {}) => ({
    mouseover: e => eventos.aoPassar(tipo, objeto, e.originalEvent),
    mousemove: e => eventos.aoMover(e.originalEvent),
    mouseout: () => eventos.aoSair(tipo, objeto),
    click: e => {
      if (modoCliqueSimulador) {
        L.DomEvent.stop(e);
        eventos.aoClicar("mapa_simulacao", e.latlng);
        return;
      }
      L.DomEvent.stop(e);
      eventos.aoClicar(tipo, objeto);
    },
    ...extra
  });

  // ------------------------------------------------------------- camadas
  const ESRI = servico => `https://server.arcgisonline.com/ArcGIS/rest/services/${servico}/MapServer/tile/{z}/{y}/{x}`;
  const BASES = {
    satelite: { url: () => ESRI("World_Imagery"), atribuicao: "Imagens © Esri, Maxar, Earthstar Geographics" },
    topografico: { url: () => ESRI("World_Topo_Map"), atribuicao: "Mapa topográfico © Esri" },
    cinza: {
      url: () => ESRI(tema.atual() === "light" ? "Canvas/World_Light_Gray_Base" : "Canvas/World_Dark_Gray_Base"),
      atribuicao: "Mapa cinza © Esri", maxNativeZoom: 16
    },
    ruas: { url: () => "https://tile.openstreetmap.org/{z}/{x}/{y}.png", atribuicao: "Ruas © OpenStreetMap" },
    carto: {
      url: () => `https://{s}.basemaps.cartocdn.com/${tema.atual() === "light" ? "light_all" : "dark_all"}/{z}/{x}/{y}{r}.png`,
      atribuicao: "Mapa © CARTO"
    }
  };
  const fundo = L.tileLayer("", { pane: "p_fundo", subdomains: "abcd", maxZoom: 19, maxNativeZoom: 18 });
  const atualizarFundo = () => {
    const base = BASES[vista.base];
    if (!base) return;
    fundo.options.maxNativeZoom = base.maxNativeZoom || 18;
    fundo.setUrl(base.url());
  };

  // Terreno (Copernicus GLO-30) + Uso do Solo (ESA WorldCover 10 m)
  const T = D.terreno;
  const U = D.uso_solo;
  const hipsometria = T ? L.imageOverlay(T.hipsometria, T.limites, { pane: "p_terreno", opacity: 0.9 }) : L.layerGroup();
  const declividade = T ? L.imageOverlay(T.declividade, T.limites, { pane: "p_terreno", opacity: 0.78 }) : L.layerGroup();
  const usoSolo = U && U.imagem ? L.imageOverlay(U.imagem, U.limites, { pane: "p_uso_solo", opacity: 0.84 }) : L.layerGroup();

  // Areas de alcance / isocronas de saude e educacao (atualizaveis ao trocar entre Raio / 15 min a pe / 10 min ambulancia)
  const obterGeoAlcance = (cat, modoAlc) => {
    const m = D.cobertura?.modos?.[modoAlc]?.[cat];
    return m ? m.area : D.cobertura[cat].area;
  };

  const estiloAlcance = cat => ({
    color: tematica.corCategoria(cat),
    weight: vista.modoAlcance === "raio" ? 1.4 : 2.0,
    dashArray: vista.modoAlcance === "raio" ? "5 4" : null,
    fillColor: tematica.corCategoria(cat),
    fillOpacity: vista.modoAlcance === "raio" ? 0.12 : 0.18
  });

  const criarAlcance = cat => {
    const grupo = L.geoJSON(obterGeoAlcance(cat, vista.modoAlcance), {
      pane: "p_alcance",
      style: () => estiloAlcance(cat),
      onEachFeature: (_, camada) => camada.on(interativo("alcance", cat))
    });
    grupo.recarregarModo = modoAlc => {
      grupo.clearLayers();
      grupo.addData(obterGeoAlcance(cat, modoAlc));
      grupo.setStyle(estiloAlcance(cat));
    };
    return grupo;
  };
  const alcanceSaude = criarAlcance("saude");
  const alcanceEducacao = criarAlcance("educacao");

  // Mascara: escurece o entorno para destacar o municipio.
  const furos = D.limite.features.flatMap(f =>
    (f.geometry.type === "Polygon" ? [f.geometry.coordinates] : f.geometry.coordinates).map(p => p[0].map(([lon, lat]) => [lat, lon]))
  );
  const mascara = L.polygon([[[-90, -360], [-90, 360], [90, 360], [90, -360]], ...furos], {
    pane: "p_mascara", interactive: false, stroke: false
  });

  const comRaster = () => map.hasLayer(usoSolo) || map.hasLayer(hipsometria) || map.hasLayer(declividade);

  const estiloSetor = s => {
    const sel = vista.selecao?.tipo === "setor" && vista.selecao.id === s.id;
    const hov = realcado === s.id;
    const translucido = comFundo() || comRaster();
    return {
      fillColor: tematica.corSetor(s, vista.modo, vista.estilo, vista.modoAlcance),
      fillOpacity: translucido ? (sel ? 0.76 : hov ? 0.7 : 0.45) : sel ? 0.95 : hov ? 0.92 : 0.8,
      color: sel || hov ? cssVar("--accent-highlight") : cor.bordaSetor(),
      weight: sel ? 2.6 : hov ? 2 : 0.8,
      opacity: 1
    };
  };

  const porSetor = new Map();
  const setores = L.geoJSON(D.setores, {
    pane: "p_setores",
    style: f => estiloSetor(f.properties),
    onEachFeature: (f, camada) => {
      porSetor.set(f.properties.id, camada);
      camada.on(interativo("setor", f.properties));
    }
  });

  const faixa = L.geoJSON(D.faixa_hidrica, {
    pane: "p_faixa",
    style: () => ({ color: cssVar("--warning"), weight: 1, dashArray: "3 3", fillColor: cssVar("--warning"), fillOpacity: 0.2 }),
    onEachFeature: (_, camada) => camada.on(interativo("faixa", null))
  });

  const hidrografia = L.geoJSON(D.hidrografia, {
    pane: "p_hidrografia",
    style: f => ({
      color: cssVar("--accent-highlight"),
      weight: f.properties.tipo === "river" ? 2.6 : f.properties.tipo === "stream" ? 1.3 : 1,
      opacity: 0.75,
      lineCap: "round"
    }),
    onEachFeature: (f, camada) => camada.on(interativo("hidrografia", f.properties))
  });

  const PESO_VIA = { motorway: 3.4, trunk: 3, primary: 2.6, secondary: 1.8, tertiary: 1.2 };
  const vias = L.geoJSON(D.vias, {
    pane: "p_vias",
    style: f => ({ color: cor.linha(), weight: PESO_VIA[f.properties.tipo] || 1.2, opacity: 1, lineCap: "round" }),
    onEachFeature: (f, camada) => camada.on(interativo("via", f.properties))
  });

  const limiteHalo = L.geoJSON(D.limite, { pane: "p_limite", interactive: false, style: () => ({ color: cssVar("--surface-bg"), weight: 6, opacity: 0.7, fill: false }) });
  const limiteLinha = L.geoJSON(D.limite, { pane: "p_limite", interactive: false, style: () => ({ color: cssVar("--text-primary"), weight: 1.8, opacity: 0.95, fill: false }) });
  const limite = L.layerGroup([limiteHalo, limiteLinha]);
  const limiteBounds = limiteLinha.getBounds();

  const marcadores = new Map();
  const pontos = {};
  for (const cat of Object.keys(tematica.CATEGORIAS)) pontos[cat] = L.layerGroup();
  for (const p of D.pontos) {
    const m = p.cat === "prefeitura"
      ? L.marker([p.lat, p.lon], {
          pane: "p_pontos",
          icon: L.divIcon({ className: "", html: '<div class="geopro-pin">PM</div><div class="geopro-pin-label">Prefeitura</div>', iconSize: [26, 26], iconAnchor: [13, 13] })
        })
      : L.circleMarker([p.lat, p.lon], { pane: "p_pontos", radius: 5.5, weight: 1.6, fillOpacity: 1 });
    m.on(interativo("ponto", p));
    m.addTo(pontos[p.cat]);
    marcadores.set(p.id, { marcador: m, ponto: p });
  }

  const camadas = {
    fundo, hipsometria, declividade, uso_solo: usoSolo, mascara, setores,
    alcance_saude: alcanceSaude, alcance_educacao: alcanceEducacao,
    faixa, hidrografia, vias, limite, ...pontos
  };

  function estilizarPontos() {
    for (const { marcador, ponto } of marcadores.values()) {
      if (!marcador.setStyle) continue;
      const sel = vista.selecao?.tipo === "ponto" && vista.selecao.id === ponto.id;
      marcador.setStyle({
        fillColor: tematica.corCategoria(ponto.cat),
        color: sel ? cssVar("--text-primary") : cssVar("--surface-bg"),
        radius: sel ? 8 : 5.5,
        weight: sel ? 2.4 : 1.6
      });
      if (sel) marcador.bringToFront();
    }
  }

  function trazerSelecao() {
    if (vista.selecao?.tipo === "setor") porSetor.get(vista.selecao.id)?.bringToFront();
  }

  function margens() {
    if (innerWidth <= 640) return { paddingTopLeft: [24, 70], paddingBottomRight: [24, innerHeight * 0.45] };
    const lateral = parseFloat(cssVar("--sidebar-w")) || 340;
    return { paddingTopLeft: [Math.min(innerWidth * 0.45, lateral + 48), 80], paddingBottomRight: [70, 70] };
  }

  function centroCompensado(latlng, zoom) {
    const m = margens();
    const desloc = L.point((m.paddingTopLeft[0] - m.paddingBottomRight[0]) / 2, (m.paddingTopLeft[1] - m.paddingBottomRight[1]) / 2);
    return map.unproject(map.project(latlng, zoom).subtract(desloc), zoom);
  }

  let modoCliqueSimulador = false;
  const grupoSimulacao = L.layerGroup().addTo(map);

  map.on("mousemove", e => eventos.aoCursor(e.latlng.lat, e.latlng.lng));
  map.on("zoomend moveend", () => {
    const c = map.getCenter();
    eventos.aoEscala((40075016.686 * Math.cos((c.lat * Math.PI) / 180)) / Math.pow(2, map.getZoom() + 8));
  });
  map.on("click", e => {
    if (modoCliqueSimulador) eventos.aoClicar("mapa_simulacao", e.latlng);
    else eventos.aoClicar("vazio", null);
  });

  return {
    map,
    sincronizar(estado) {
      vista.base = estado.base || "neutro";
      if (estado.modo_alcance && estado.modo_alcance !== vista.modoAlcance) {
        vista.modoAlcance = estado.modo_alcance;
        alcanceSaude.recarregarModo(vista.modoAlcance);
        alcanceEducacao.recarregarModo(vista.modoAlcance);
      }
      atualizarFundo();
      const ligados = { ...estado, fundo: comFundo() };
      for (const [chave, camada] of Object.entries(camadas)) {
        const ligado = !!ligados[chave];
        if (ligado && !map.hasLayer(camada)) camada.addTo(map);
        if (!ligado && map.hasLayer(camada)) map.removeLayer(camada);
      }
      mascara.setStyle({ fillColor: cssVar("--surface-bg"), fillOpacity: comFundo() ? 0.55 : 0 });
      setores.setStyle(f => estiloSetor(f.properties));
      trazerSelecao();
    },
    estilizar(novaVista = {}) {
      const mudouAlcance = novaVista.modoAlcance && novaVista.modoAlcance !== vista.modoAlcance;
      vista = { ...vista, ...novaVista };
      if (mudouAlcance) {
        alcanceSaude.recarregarModo(vista.modoAlcance);
        alcanceEducacao.recarregarModo(vista.modoAlcance);
      }
      setores.setStyle(f => estiloSetor(f.properties));
      faixa.setStyle({ color: cssVar("--warning"), fillColor: cssVar("--warning") });
      hidrografia.setStyle({ color: cssVar("--accent-highlight") });
      vias.setStyle({ color: cor.linha() });
      limiteHalo.setStyle({ color: cssVar("--surface-bg") });
      limiteLinha.setStyle({ color: cssVar("--text-primary") });
      alcanceSaude.setStyle(estiloAlcance("saude"));
      alcanceEducacao.setStyle(estiloAlcance("educacao"));
      atualizarFundo();
      estilizarPontos();
      trazerSelecao();
    },
    realcarSetor(id, ligado) {
      realcado = ligado ? id : realcado === id ? null : realcado;
      const camada = porSetor.get(id);
      if (!camada) return;
      camada.setStyle(estiloSetor(camada.feature.properties));
      if (ligado) camada.bringToFront();
      else trazerSelecao();
    },
    enquadrarMunicipio(animar = true) {
      if (animar) map.flyToBounds(limiteBounds, { ...margens(), duration: 0.8 });
      else map.fitBounds(limiteBounds, margens());
    },
    enquadrarSetor(id) {
      const camada = porSetor.get(id);
      if (camada) map.flyToBounds(camada.getBounds(), { ...margens(), maxZoom: 16, duration: 0.8 });
    },
    enquadrarPonto(p, zoom = 16) {
      map.flyTo(centroCompensado([p.lat, p.lon], zoom), zoom, { duration: 0.8 });
    },
    enquadrarFeicoes(feicoes) {
      map.flyToBounds(L.geoJSON({ type: "FeatureCollection", features: feicoes }).getBounds(), { ...margens(), maxZoom: 15, duration: 0.8 });
    },
    atribuicaoBase: () => BASES[vista.base]?.atribuicao || "",
    aproximar: () => map.zoomIn(),
    afastar: () => map.zoomOut(),
    definirCursorSimulacao(ligado) {
      modoCliqueSimulador = !!ligado;
      map.getContainer().classList.toggle("is-simulando-clique", modoCliqueSimulador);
    },
    desenharSimulacao(propostas, resumoSim) {
      grupoSimulacao.clearLayers();
      if (!propostas || !propostas.length) return;

      for (const cat of ["saude", "educacao"]) {
        const res = resumoSim?.[cat];
        if (!res?.temNovas) continue;
        const corCat = tematica.corCategoria(cat);
        if (res.feicoesAlcanceNovas?.length) {
          L.geoJSON({ type: "FeatureCollection", features: res.feicoesAlcanceNovas }, {
            pane: "p_simulacao",
            interactive: false,
            style: () => ({ color: corCat, weight: 3.2, opacity: 0.85, dashArray: "6 4", lineCap: "round" })
          }).addTo(grupoSimulacao);
        }
      }

      propostas.forEach((p, idx) => {
        const corCat = tematica.corCategoria(p.cat);
        const res = resumoSim?.[p.cat];
        if (res && !res.usarGrafo && res.raioVisualM) {
          L.circle([p.lat, p.lon], {
            pane: "p_simulacao",
            interactive: false,
            radius: res.raioVisualM,
            color: corCat,
            weight: 1.8,
            dashArray: "6 4",
            fillColor: corCat,
            fillOpacity: 0.14
          }).addTo(grupoSimulacao);
        }
        const sigla = p.cat === "saude" ? "UBS+" : "EDU+";
        const icone = L.divIcon({
          className: "",
          html: `<div class="geopro-sim-pin" style="--sim-cor:${corCat}"><span>${sigla}</span></div><div class="geopro-sim-label">${GeoAtlas.esc(p.rotulo)}</div>`,
          iconSize: [30, 30],
          iconAnchor: [15, 15]
        });
        const mk = L.marker([p.lat, p.lon], { pane: "p_simulacao", icon: icone });
        mk.on("click", e => {
          L.DomEvent.stop(e);
          eventos.aoClicar("remover_simulacao", p);
        });
        mk.bindTooltip(`${GeoAtlas.esc(p.rotulo)} · clique para remover`, { direction: "top", offset: [0, -14] });
        mk.addTo(grupoSimulacao);
      });
    }
  };
};
