/*
 * Simulador Interativo "Onde Construir?" (GeoAtlas.Painel.Simulador):
 * - Executa Dijkstra multi-origem em tempo real sobre o grafo viario exportado pelo Rust
 *   (`D.simulador.grafo`, com tempos Tobler de 15 min a pe e 10 min de ambulancia),
 *   ou por raio euclidiano (1,5 km), para qualquer conjunto de novas UBS / Escolas simuladas!
 * - Recalcula na hora:
 *     * Ganho de populacao atendida (+X moradores, +Y criancas 0-14, +Z idosos 60+);
 *     * Reducao de setores criticos (ex.: de 9 para 3);
 *     * Nova cobertura de cada setor censitario (pintando o mapa ao vivo!);
 *     * Contorno de alcance / ruas alcancadas pelas novas unidades propostas.
 * - Inclui modo "Sugerir Top 3 Locais Ideais" (pre-calculado pelo motor MCLP em Rust ou fallback guloso em JS).
 */
GeoAtlas.Painel = GeoAtlas.Painel || {};

GeoAtlas.Painel.Simulador = D => {
  "use strict";

  const setoresOriginais = D.setores.features.map(f => ({ ...f.properties }));
  const grafo = D.simulador?.grafo || null;
  const sugestoesBackend = D.simulador?.sugestoes || { saude: [], educacao: [] };
  const limiarAtendido = D.cobertura?.limiares?.atendido ?? 0.8;
  const limiarInterm = D.cobertura?.limiares?.intermediario ?? 0.3;
  const raioPadraoM = D.cobertura?.raio_m ?? 1500;

  // Constroi lista de adjacencia rapida a partir de `grafo.nos` e `grafo.arestas`
  const nos = grafo?.nos || []; // [[lon, lat], ...]
  const adj = Array.from({ length: nos.length }, () => []);
  if (grafo?.arestas) {
    for (const [u, v, pe, amb] of grafo.arestas) {
      adj[u].push({ to: v, pe, amb });
      adj[v].push({ to: u, pe, amb });
    }
  }

  // Amostras internas de cada setor censitario (ate 16 vertices/centro por setor) para estimar a fracao coberta ao vivo!
  const amostrasSetor = D.setores.features.map(f => {
    const p = f.properties;
    const pts = [];
    if (p.centro_lon != null && p.centro_lat != null) pts.push([p.centro_lon, p.centro_lat]);
    const polys = f.geometry.type === "Polygon" ? [f.geometry.coordinates] : f.geometry.coordinates;
    for (const poly of polys) {
      const anel = poly[0] || [];
      const passo = Math.max(1, Math.floor(anel.length / 10));
      let sx = 0, sy = 0, cnt = 0;
      for (let i = 0; i < anel.length; i += passo) {
        const [lon, lat] = anel[i];
        sx += lon; sy += lat; cnt++;
        // Puxa 30% na direcao do centroide para ficar bem dentro do poligono do setor
        if (p.centro_lon != null) {
          pts.push([lon * 0.7 + p.centro_lon * 0.3, lat * 0.7 + p.centro_lat * 0.3]);
        } else {
          pts.push([lon, lat]);
        }
      }
      if (cnt > 0 && p.centro_lon == null) pts.unshift([sx / cnt, sy / cnt]);
    }
    return pts.slice(0, 14);
  });

  const M_LAT = 111320;
  const cosLatRef = Math.cos(((D.municipio?.centro?.[0] || -16.4) * Math.PI) / 180);
  const M_LON = M_LAT * cosLatRef;

  const distMetros = (lon1, lat1, lon2, lat2) => {
    const dx = (lon2 - lon1) * M_LON;
    const dy = (lat2 - lat1) * M_LAT;
    return Math.hypot(dx, dy);
  };

  const classificar = f => (f >= limiarAtendido ? "atendido" : f >= limiarInterm ? "intermediario" : "critico");

  // Estado das unidades simuladas pelo usuario
  let ativo = false;
  let aguardandoClique = false;
  let categoriaAlvo = "saude"; // "saude" | "educacao"
  let seqId = 1;
  const propostas = []; // [{ id, cat, rotulo, lat, lon, origem: "clique" | "mclp" }]

  function noMaisProximo(lon, lat, maxM = 900) {
    let best = -1;
    let bestD = maxM;
    for (let i = 0; i < nos.length; i++) {
      const d = distMetros(lon, lat, nos[i][0], nos[i][1]);
      if (d < bestD) {
        bestD = d;
        best = i;
      }
    }
    return best >= 0 ? { idx: best, distM: bestD } : null;
  }

  // Min-heap simples para Dijkstra ultra-rapido em JS (< 3 ms para ~10k nos)
  function dijkstraMultiOrigem(pontosCat, modoAlcance) {
    const usarAmb = modoAlcance === "ambulancia";
    const limiteSeg = usarAmb ? 600 : 900;
    const velAcesso = usarAmb ? 1.1 : 1.0;
    const dist = new Float64Array(nos.length).fill(Infinity);
    const heap = []; // [[custo, no], ...]

    const push = (c, n) => {
      heap.push([c, n]);
      let i = heap.length - 1;
      while (i > 0) {
        const p = (i - 1) >> 1;
        if (heap[p][0] <= heap[i][0]) break;
        const tmp = heap[p]; heap[p] = heap[i]; heap[i] = tmp;
        i = p;
      }
    };
    const pop = () => {
      const top = heap[0];
      const ult = heap.pop();
      if (heap.length > 0) {
        heap[0] = ult;
        let i = 0;
        while (true) {
          let m = i, l = 2 * i + 1, r = 2 * i + 2;
          if (l < heap.length && heap[l][0] < heap[m][0]) m = l;
          if (r < heap.length && heap[r][0] < heap[m][0]) m = r;
          if (m === i) break;
          const tmp = heap[i]; heap[i] = heap[m]; heap[m] = tmp;
          i = m;
        }
      }
      return top;
    };

    for (const p of pontosCat) {
      const snap = noMaisProximo(p.lon, p.lat, 1200);
      if (snap) {
        const c0 = snap.distM / velAcesso;
        if (c0 <= limiteSeg && c0 < dist[snap.idx]) {
          dist[snap.idx] = c0;
          push(c0, snap.idx);
        }
      }
    }

    while (heap.length > 0) {
      const [custo, u] = pop();
      if (custo > dist[u] || custo > limiteSeg) continue;
      const viz = adj[u];
      for (let i = 0; i < viz.length; i++) {
        const a = viz[i];
        const dt = usarAmb ? a.amb : a.pe;
        if (dt < 0) continue;
        const novo = custo + dt;
        if (novo <= limiteSeg && novo < dist[a.to]) {
          dist[a.to] = novo;
          push(novo, a.to);
        }
      }
    }
    return { dist, limiteSeg, velAcesso };
  }

  /**
   * Avalia o impacto das unidades propostas de uma categoria ("saude" | "educacao") na modalidade `modoAlcance`.
   * Atualiza `f.properties` dos setores (ou restaura os originais quando nao houver propostas dessa categoria!)
   * e devolve estatisticas completas do antes vs. depois + feicoes GeoJSON das ruas/raios alcancados pelas novas unidades.
   */
  function recalcularCategoria(cat, modoAlcance) {
    const novas = propostas.filter(p => p.cat === cat);
    const chaveCobBase = `cob_${cat}_${modoAlcance}`;
    const chaveClsBase = `classe_${cat}_${modoAlcance}`;

    // Baseline original (sem nenhuma unidade simulada)
    let popAntes = 0, criAntes = 0, idoAntes = 0, critAntes = 0, atendAntes = 0;
    const popTotal = D.resumo.populacao || 1;

    for (let i = 0; i < setoresOriginais.length; i++) {
      const orig = setoresOriginais[i];
      const fOrig = orig[chaveCobBase] ?? orig[`cob_${cat}`] ?? 0;
      const clsOrig = orig[chaveClsBase] || orig[`classe_${cat}`] || classificar(fOrig);
      popAntes += orig.populacao * fOrig;
      criAntes += (orig.criancas_0_14 || 0) * fOrig;
      idoAntes += (orig.idosos_60_mais || 0) * fOrig;
      if (clsOrig === "critico") critAntes++;
      if (clsOrig === "atendido") atendAntes++;
    }

    if (novas.length === 0) {
      // Restaura propriedades originais nos setores
      for (let i = 0; i < D.setores.features.length; i++) {
        const prop = D.setores.features[i].properties;
        const orig = setoresOriginais[i];
        for (const m of ["raio", "caminhada", "ambulancia"]) {
          prop[`cob_${cat}_${m}`] = orig[`cob_${cat}_${m}`];
          prop[`classe_${cat}_${m}`] = orig[`classe_${cat}_${m}`];
        }
        prop[`cob_${cat}`] = orig[`cob_${cat}`];
        prop[`classe_${cat}`] = orig[`classe_${cat}`];
      }
      return {
        temNovas: false,
        qtdNovas: 0,
        pctAntes: popAntes / popTotal,
        pctDepois: popAntes / popTotal,
        ganhoPop: 0,
        ganhoCriancas: 0,
        ganhoIdosos: 0,
        criticosAntes: critAntes,
        criticosDepois: critAntes,
        atendidosAntes: atendAntes,
        atendidosDepois: atendAntes,
        feicoesAlcanceNovas: []
      };
    }

    let usarGrafo = modoAlcance !== "raio" && nos.length > 0;
    let resDijkstra = null;
    let nosAlcancados = []; // [[lon, lat, t], ...]

    if (usarGrafo) {
      resDijkstra = dijkstraMultiOrigem(novas, modoAlcance);
      for (let i = 0; i < nos.length; i++) {
        if (resDijkstra.dist[i] <= resDijkstra.limiteSeg) {
          nosAlcancados.push([nos[i][0], nos[i][1], resDijkstra.dist[i]]);
        }
      }
      // Se clicou numa fazenda isolada sem rua conectada, cai para raio equivalente local (~1.1 km a pe)
      if (nosAlcancados.length === 0) usarGrafo = false;
    }

    const maxOffM = modoAlcance === "ambulancia" ? 230 : 190;
    const raioEquivM = modoAlcance === "raio" ? raioPadraoM : modoAlcance === "ambulancia" ? 3500 : 1120;

    const pontoCobertoPorNova = (lon, lat) => {
      // Alcance direto no entorno imediato da nova unidade
      for (const n of novas) {
        const d = distMetros(lon, lat, n.lon, n.lat);
        if (!usarGrafo && d <= raioEquivM) return true;
        if (usarGrafo && d <= 165) return true;
      }
      if (!usarGrafo) return false;
      for (let i = 0; i < nosAlcancados.length; i++) {
        const na = nosAlcancados[i];
        const dOff = distMetros(lon, lat, na[0], na[1]);
        if (dOff <= maxOffM && na[2] + dOff / resDijkstra.velAcesso <= resDijkstra.limiteSeg) {
          return true;
        }
      }
      return false;
    };

    let popDepois = 0, criDepois = 0, idoDepois = 0, critDepois = 0, atendDepois = 0;

    for (let i = 0; i < D.setores.features.length; i++) {
      const prop = D.setores.features[i].properties;
      const orig = setoresOriginais[i];
      const fOrig = orig[chaveCobBase] ?? orig[`cob_${cat}`] ?? 0;

      const ams = amostrasSetor[i];
      let hits = 0;
      for (let k = 0; k < ams.length; k++) {
        if (pontoCobertoPorNova(ams[k][0], ams[k][1])) hits++;
      }
      const fNova = ams.length ? hits / ams.length : 0;
      // Uniao da cobertura existente com a nova unidade proposta
      const fComb = Math.min(1, Math.max(fOrig, 1 - (1 - fOrig) * (1 - fNova)));
      const clsComb = classificar(fComb);

      prop[chaveCobBase] = fComb;
      prop[chaveClsBase] = clsComb;
      if (modoAlcance === "raio") {
        prop[`cob_${cat}`] = fComb;
        prop[`classe_${cat}`] = clsComb;
      }

      popDepois += orig.populacao * fComb;
      criDepois += (orig.criancas_0_14 || 0) * fComb;
      idoDepois += (orig.idosos_60_mais || 0) * fComb;
      if (clsComb === "critico") critDepois++;
      if (clsComb === "atendido") atendDepois++;
    }

    // Monta feicoes visuais das ruas alcancadas pelas novas unidades (ou circulos no modo raio)
    const feicoesAlcanceNovas = [];
    if (usarGrafo && grafo?.arestas) {
      const linhas = [];
      for (const [u, v] of grafo.arestas) {
        if (resDijkstra.dist[u] <= resDijkstra.limiteSeg && resDijkstra.dist[v] <= resDijkstra.limiteSeg) {
          linhas.push([nos[u], nos[v]]);
        }
      }
      if (linhas.length) {
        feicoesAlcanceNovas.push({
          type: "Feature",
          properties: { cat, modo: modoAlcance },
          geometry: { type: "MultiLineString", coordinates: linhas }
        });
      }
    }

    return {
      temNovas: true,
      qtdNovas: novas.length,
      pctAntes: popAntes / popTotal,
      pctDepois: popDepois / popTotal,
      ganhoPop: Math.max(0, Math.round(popDepois - popAntes)),
      ganhoCriancas: Math.max(0, Math.round(criDepois - criAntes)),
      ganhoIdosos: Math.max(0, Math.round(idoDepois - idoAntes)),
      criticosAntes: critAntes,
      criticosDepois: critDepois,
      atendidosAntes: atendAntes,
      atendidosDepois: atendDepois,
      raioVisualM: usarGrafo ? 180 : raioEquivM,
      usarGrafo,
      feicoesAlcanceNovas
    };
  }

  // Fallback guloso em JS caso o HTML tenha sido aberto sem sugestoes pre-computadas
  function gerarSugestoesFallback(cat, k = 3) {
    const chave = `cob_${cat}_caminhada`;
    const candidatos = [...setoresOriginais]
      .filter(s => s.centro_lat != null && (s[chave] ?? s[`cob_${cat}`] ?? 0) < 0.85)
      .map(s => {
        const deficit = 1 - (s[chave] ?? s[`cob_${cat}`] ?? 0);
        const alvo = cat === "saude" ? (s.idosos_60_mais || 0) : (s.criancas_0_14 || 0);
        return { s, score: (s.populacao + alvo * 1.8) * deficit };
      })
      .sort((a, b) => b.score - a.score);

    const escolhidos = [];
    for (const c of candidatos) {
      if (escolhidos.length >= k) break;
      const longe = escolhidos.every(e => distMetros(c.s.centro_lon, c.s.centro_lat, e.lon, e.lat) > 700);
      if (longe) {
        escolhidos.push({
          ordem: escolhidos.length + 1,
          categoria: cat,
          rotulo: cat === "saude" ? `Nova UBS Sugerida #${escolhidos.length + 1}` : `Nova Escola / Creche #${escolhidos.length + 1}`,
          lat: c.s.centro_lat,
          lon: c.s.centro_lon
        });
      }
    }
    return escolhidos;
  }

  return {
    get ativo() { return ativo; },
    get aguardandoClique() { return aguardandoClique; },
    get categoria() { return categoriaAlvo; },
    get propostas() { return propostas; },

    definirCategoria(cat) {
      categoriaAlvo = cat === "educacao" ? "educacao" : "saude";
    },

    alternarModoClique(forcar) {
      aguardandoClique = forcar != null ? !!forcar : !aguardandoClique;
      if (aguardandoClique) ativo = true;
      return aguardandoClique;
    },

    adicionarPonto(lat, lon, rotulo = null, origem = "clique", cat = categoriaAlvo) {
      ativo = true;
      const id = `sim_${seqId++}`;
      const nome = rotulo || (cat === "saude" ? `Nova UBS Simulada #${propostas.filter(p => p.cat === "saude").length + 1}` : `Nova Escola Simulada #${propostas.filter(p => p.cat === "educacao").length + 1}`);
      const item = { id, cat, rotulo: nome, lat, lon, origem };
      propostas.push(item);
      return item;
    },

    aplicarSugestoesOtimas(cat = categoriaAlvo) {
      categoriaAlvo = cat;
      // Remove sugestoes anteriores dessa mesma categoria para nao duplicar
      for (let i = propostas.length - 1; i >= 0; i--) {
        if (propostas[i].cat === cat) propostas.splice(i, 1);
      }
      const lista = (sugestoesBackend[cat]?.length ? sugestoesBackend[cat] : gerarSugestoesFallback(cat, 3));
      for (const s of lista) {
        this.adicionarPonto(s.lat, s.lon, s.rotulo, "mclp", cat);
      }
      aguardandoClique = false;
      return lista.length;
    },

    removerProposta(id) {
      const idx = propostas.findIndex(p => p.id === id);
      if (idx >= 0) propostas.splice(idx, 1);
      if (propostas.length === 0 && !aguardandoClique) ativo = false;
    },

    limpar(cat = null) {
      if (cat) {
        for (let i = propostas.length - 1; i >= 0; i--) {
          if (propostas[i].cat === cat) propostas.splice(i, 1);
        }
      } else {
        propostas.length = 0;
      }
      aguardandoClique = false;
      if (propostas.length === 0) ativo = false;
    },

    avaliar(modoAlcance) {
      return {
        saude: recalcularCategoria("saude", modoAlcance),
        educacao: recalcularCategoria("educacao", modoAlcance)
      };
    }
  };
};
