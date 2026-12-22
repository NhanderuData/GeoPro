/*
 * Painel territorial: liga dados, mapa e componentes.
 * Inclui:
 *   - Isocronas Reais pela Malha Viaria (15 min a pe com declividade Tobler / 10 min de ambulancia / Raio 1,5 km);
 *   - Indicadores expandidos do Censo 2022 (Piramide Etaria por setor/municipio, Criancas 0-14, Idosos 60+ e Saneamento);
 *   - Uso e Cobertura do Solo por Satelite (ESA WorldCover 10 m) + preservacao de APP na faixa hidrica de 100 m.
 */
(() => {
  "use strict";

  const G = GeoAtlas;
  const { fmt, esc } = G;
  const D = window.GEOPRO_DADOS;
  const R = D.resumo;
  const M = D.municipio;
  const CEN = D.censo || null;
  const U = D.uso_solo || null;

  // --------------------------------------------------------------- dados
  const setores = D.setores.features.map(f => f.properties);
  const setorPorId = new Map(setores.map(s => [s.id, s]));
  const pontoPorId = new Map(D.pontos.map(p => [p.id, p]));
  const pontosDe = cat => D.pontos.filter(p => p.cat === cat);
  const rankingPop = [...setores].sort((a, b) => b.populacao - a.populacao).map(s => s.id);
  const densidadeMunicipal = R.populacao / M.area_km2;
  const tematica = G.Painel.Tematica(setores);
  const simulador = G.Painel.Simulador(D);
  G.Exportar?.registrarExtrasSimulados(() => simulador.propostas);
  let resumoSim = simulador.avaliar("caminhada");
  const { CATEGORIAS, METRICAS } = tematica;
  const COB = tematica.COBERTURA;

  const TIPO_AGUA = { river: "Rio", stream: "Córrego", canal: "Canal", drain: "Dreno" };
  const TIPO_VIA = { motorway: "Rodovia expressa", trunk: "Rodovia troncal", primary: "Via primária", secondary: "Via secundária", tertiary: "Via terciária" };
  const nomeSetor = s => `Setor ${s.id.slice(-4)}`;
  const area = v => fmt.dec(v, v < 10 ? 2 : 1);
  const densidade = v => fmt.dec(v, v < 100 ? 1 : 0);

  const C = D.cobertura;
  const T = D.terreno;
  const raioKm = fmt.dec(C.raio_m / 1000, 1);
  const temIsocronas = !!C.modos?.caminhada;
  const classeUsoPorCod = new Map((U?.classes || []).map(c => [c.codigo, c.nome]));

  const ESTILOS = {
    geoatlas: { base: "neutro", cores: "geoatlas", mascara: true },
    detalhado: { base: "satelite", cores: "calor", mascara: false }
  };
  let estiloSalvo = null;
  try { estiloSalvo = JSON.parse(localStorage.getItem("geopro-painel-estilo") || "null"); } catch (_) { /* ignore */ }

  const estado = {
    modo: "populacao",
    selecao: null,
    camadas: {
      estilo: "geoatlas", base: "neutro", cores: "geoatlas",
      modo_alcance: temIsocronas ? "caminhada" : "raio",
      setores: true, mascara: true,
      hipsometria: false, declividade: false, uso_solo: false,
      alcance_saude: false, alcance_educacao: false,
      hidrografia: true, nascentes: false, faixa: false,
      vias: false, limite: true,
      prefeitura: true, saude: true, educacao: true, publicos: false, parques: false
    }
  };
  if (estiloSalvo && typeof estiloSalvo === "object") {
    for (const k of ["estilo", "base", "cores", "mascara", "modo_alcance"]) {
      if (k in estiloSalvo) estado.camadas[k] = estiloSalvo[k];
    }
    if (!temIsocronas) estado.camadas.modo_alcance = "raio";
  }

  // Helpers dinamicos para a modalidade de alcance ativa ("caminhada" | "ambulancia" | "raio")
  const modoAlc = () => estado.camadas.modo_alcance || "raio";
  const metaModoAlc = () => C.modos?.[modoAlc()] || {
    rotulo: `Raio linear (${raioKm} km)`,
    curto: `≤ ${raioKm} km`,
    criterio: `Distância em linha reta (${raioKm} km)`,
    saude: C.saude,
    educacao: C.educacao
  };
  const dadosAlcance = cat => metaModoAlc()[cat] || C[cat];
  const rotuloCurtoAlc = () => {
    const m = modoAlc();
    return m === "caminhada" ? "15 min a pé" : m === "ambulancia" ? "10 min amb." : `≤ ${raioKm} km`;
  };
  const cobSetor = (s, cat) => {
    const k = `cob_${cat}_${modoAlc()}`;
    return s[k] != null ? s[k] : s[`cob_${cat}`];
  };
  const clsSetor = (s, cat) => {
    const k = `classe_${cat}_${modoAlc()}`;
    return s[k] || s[`classe_${cat}`] || "critico";
  };
  const tempoSetor = (s, cat) => {
    const m = modoAlc();
    if (m === "caminhada") return cat === "saude" ? s.tempo_saude_pe_min : s.tempo_edu_pe_min;
    if (m === "ambulancia") return cat === "saude" ? s.tempo_saude_amb_min : s.tempo_edu_amb_min;
    return null;
  };

  const corSetor = s => tematica.corSetor(s, estado.modo, estado.camadas.cores, modoAlc());

  // Oculta abas se o municipio por algum motivo nao tiver o dado correspondente
  if (!CEN?.tem_demografia) {
    document.querySelectorAll('[data-valor="pct_criancas"],[data-valor="pct_idosos"]').forEach(b => { b.hidden = true; });
  }
  if (!CEN?.tem_saneamento) {
    document.querySelectorAll('[data-valor="indice_saneamento"]').forEach(b => { b.hidden = true; });
  }
  if (!U) {
    document.querySelectorAll('[data-valor="pct_vegetacao"]').forEach(b => { b.hidden = true; });
  }

  // ----------------------------------------------------------- componentes
  G.Cabecalho.iniciar({ pagina: "painel" });
  const dica = G.Dica();
  const status = G.BarraStatus();
  const legenda = G.Legenda();
  const inspetor = G.Inspetor(document.querySelector("[data-inspetor]"));
  const trilha = G.Trilha(document.querySelector("[data-trilha]"));
  const modos = G.Abas(document.getElementById("modosTematicos"), modo => { estado.modo = modo; atualizar({ mapa: true }); });

  const diretorio = G.Diretorio(document.querySelector("[data-diretorio]"), {
    abas: [{ valor: "setores", rotulo: "Setores" }, { valor: "equipamentos", rotulo: "Equipamentos" }],
    placeholder: "Filtrar por código, nome ou tipo…",
    aoMudar: () => renderDiretorio()
  });

  const camadas = G.Camadas({
    estado: estado.camadas,
    nota: "As isócronas usam a malha viária OSM + declividade Copernicus (Tobler). A faixa hídrica de 100 m é uma triagem indicativa de APP.",
    grupos: () => [
      ...(temIsocronas ? [{ titulo: "Modalidade de alcance (Isócronas)", itens: [
        { radio: "modo_alcance", valor: "caminhada", rotulo: "Caminhada pelas ruas (15 min + ladeira)" },
        { radio: "modo_alcance", valor: "ambulancia", rotulo: "Ambulância / Veículo (10 min viário)" },
        { radio: "modo_alcance", valor: "raio", rotulo: `Raio linear clássico (${raioKm} km)` }
      ] }] : []),
      { titulo: `Manchas de cobertura (${rotuloCurtoAlc()})`, itens: [
        { chave: "alcance_saude", rotulo: `Alcance da saúde · ${fmt.pct(dadosAlcance("saude").populacao, 0)} da pop.`, cor: tematica.corCategoria("saude") },
        { chave: "alcance_educacao", rotulo: `Alcance da educação · ${fmt.pct(dadosAlcance("educacao").populacao, 0)} da pop.`, cor: tematica.corCategoria("educacao") }
      ] },
      ...(U ? [{ titulo: "Uso e cobertura do solo (Satélite 10 m)", itens: [
        { chave: "uso_solo", rotulo: `Mapa de uso do solo (${fmt.pct(U.resumo.pct_vegetacao, 0)} veg. nativa)`, cor: "#15803d" }
      ] }] : []),
      ...(T ? [{ titulo: "Terreno (Copernicus GLO-30)", itens: [
        { chave: "hipsometria", rotulo: "Relevo sombreado (altitude)", cor: G.escala(T.rampa, 0.4) },
        { chave: "declividade", rotulo: "Declividade (classes EMBRAPA)", cor: T.classes_declividade[2].cor }
      ] }] : []),
      { titulo: "Temática", itens: [
        { chave: "setores", rotulo: "Setores censitários", contagem: R.setores },
        { chave: "mascara", rotulo: "Escurecer entorno do município" }
      ] },
      { titulo: "Estilo", itens: [
        { radio: "estilo", valor: "geoatlas", rotulo: "GeoAtlas (fundo neutro)" },
        { radio: "estilo", valor: "detalhado", rotulo: "Detalhado (satélite)" }
      ] },
      { titulo: "Mapa base", itens: [
        { radio: "base", valor: "neutro", rotulo: "Fundo neutro" },
        { radio: "base", valor: "satelite", rotulo: "Satélite (Esri World Imagery)" },
        { radio: "base", valor: "topografico", rotulo: "Topográfico (Esri)" },
        { radio: "base", valor: "cinza", rotulo: "Cinza minimalista (Esri)" },
        { radio: "base", valor: "ruas", rotulo: "Ruas (OpenStreetMap)" },
        { radio: "base", valor: "carto", rotulo: "CARTO (acompanha o tema)" }
      ] },
      { titulo: "Cores dos setores", itens: [
        { radio: "cores", valor: "geoatlas", rotulo: "GeoAtlas (sóbrias)", cor: tematica.coresRampa("populacao", "geoatlas")[5] },
        { radio: "cores", valor: "calor", rotulo: "Calor (amarelo → vermelho)", cor: tematica.coresRampa("populacao", "calor")[4] }
      ] },
      { titulo: "Hidrografia & APP", itens: [
        { chave: "hidrografia", rotulo: "Rios e córregos", contagem: D.hidrografia.features.length, cor: G.cssVar("--accent-highlight") },
        { chave: "nascentes", rotulo: "Nascentes", contagem: pontosDe("nascentes").length, cor: tematica.corCategoria("nascentes"), redondo: true },
        { chave: "faixa", rotulo: "Faixa hídrica / APP indicativa (100 m)", cor: G.cssVar("--warning") }
      ] },
      { titulo: "Infraestrutura", itens: [
        { chave: "vias", rotulo: "Vias principais", contagem: D.vias.features.length },
        { chave: "limite", rotulo: "Limite municipal" }
      ] },
      { titulo: "Equipamentos", itens: ["prefeitura", "saude", "educacao", "publicos", "parques"].map(cat => ({
        chave: cat, rotulo: CATEGORIAS[cat].longo, contagem: pontosDe(cat).length, cor: tematica.corCategoria(cat), redondo: true
      })) }
    ],
    aoMudar: (chave, valor) => {
      if (chave === "estilo") aplicarEstilo(valor);
      else if (["base", "cores", "mascara", "modo_alcance"].includes(chave)) {
        const atual = estado.camadas;
        const preset = Object.entries(ESTILOS).find(([, e]) => e.base === atual.base && e.cores === atual.cores && e.mascara === atual.mascara);
        atual.estilo = preset ? preset[0] : "personalizado";
        salvarEstilo();
        camadas.render();
      }
      mapa.sincronizar(estado.camadas);
      resumoSim = simulador.avaliar(modoAlc());
      mapa.desenharSimulacao(simulador.propostas, resumoSim);
      mapa.estilizar({ estilo: estado.camadas.cores, modoAlcance: modoAlc() });
      renderInspetor();
      renderLegenda();
      renderFontes();
      renderDiretorio();
    }
  });

  function salvarEstilo() {
    const { estilo, base, cores, mascara, modo_alcance } = estado.camadas;
    try { localStorage.setItem("geopro-painel-estilo", JSON.stringify({ estilo, base, cores, mascara, modo_alcance })); } catch (_) { /* ignore */ }
  }

  function aplicarEstilo(nome) {
    Object.assign(estado.camadas, ESTILOS[nome], { estilo: nome });
    salvarEstilo();
    camadas.render();
  }

  function definirModoAlcance(novoModo, ligarMancha = false) {
    if (!temIsocronas) return;
    estado.camadas.modo_alcance = novoModo;
    if (ligarMancha && !estado.camadas.alcance_saude && !estado.camadas.alcance_educacao) {
      if (estado.modo === "cob_educacao") estado.camadas.alcance_educacao = true;
      else estado.camadas.alcance_saude = true;
    }
    salvarEstilo();
    camadas.render();
    resumoSim = simulador.avaliar(novoModo);
    mapa.sincronizar(estado.camadas);
    mapa.desenharSimulacao(simulador.propostas, resumoSim);
    mapa.estilizar({ modoAlcance: novoModo });
    renderInspetor();
    renderLegenda();
    renderDiretorio();
  }

  // Altitude, declividade e uso do solo sob o cursor.
  function terrenoEm(lat, lon) {
    const out = {};
    if (T) {
      const g = T.grade;
      const lin = Math.floor((g.norte - lat) / g.passo_lat);
      const col = Math.floor((lon - g.oeste) / g.passo_lon);
      const z = g.altitude[lin]?.[col];
      if (z != null) { out.z = z; out.decl = g.declividade[lin]?.[col]; }
    }
    if (U?.grade) {
      const u = U.grade;
      const lin = Math.floor((u.norte - lat) / u.passo_lat);
      const col = Math.floor((lon - u.oeste) / u.passo_lon);
      const cod = u.codigo[lin]?.[col];
      if (cod != null) out.uso = classeUsoPorCod.get(cod) || null;
    }
    return Object.keys(out).length ? out : null;
  }

  const mapa = G.Painel.Mapa("mapa", D, tematica, {
    aoPassar(tipo, obj, ev) {
      if (tipo === "setor") { mapa.realcarSetor(obj.id, true); marcarLinha(obj.id, true); }
      dica.mostrar(conteudoDica(tipo, obj), ev);
    },
    aoMover: ev => dica.mover(ev),
    aoSair(tipo, obj) {
      if (tipo === "setor") { mapa.realcarSetor(obj.id, false); marcarLinha(obj.id, false); }
      dica.esconder();
    },
    aoClicar(tipo, obj) {
      if (tipo === "mapa_simulacao") {
        simulador.adicionarPonto(obj.lat, obj.lng);
        aplicarMudancaSimulador(true);
        return;
      }
      if (tipo === "remover_simulacao") {
        simulador.removerProposta(obj.id);
        aplicarMudancaSimulador(false);
        return;
      }
      if (tipo === "setor") selecionar({ tipo: "setor", id: obj.id });
      else if (tipo === "ponto") selecionar({ tipo: "ponto", id: obj.id });
      else if (tipo === "vazio") selecionar(null, false);
    },
    aoCursor: (lat, lon) => {
      const t = terrenoEm(lat, lon);
      const partes = [];
      if (t?.z != null) partes.push(`${fmt.int(t.z)} m · ${fmt.dec(t.decl, 1)}% decl.`);
      if (t?.uso && estado.camadas.uso_solo) partes.push(t.uso);
      status.coordenadas(lat, lon, partes.join(" · "));
    },
    aoEscala: mpp => status.escala(mpp)
  });

  G.Zoom({ aproximar: mapa.aproximar, afastar: mapa.afastar, restaurar: () => selecionar(null) });

  function aplicarMudancaSimulador(trocarAbaCobertura = false) {
    resumoSim = simulador.avaliar(modoAlc());
    mapa.definirCursorSimulacao(simulador.aguardandoClique);
    mapa.desenharSimulacao(simulador.propostas, resumoSim);
    if (trocarAbaCobertura) {
      const abaCob = simulador.categoria === "educacao" ? "cob_educacao" : "cob_saude";
      if (estado.modo !== abaCob) {
        estado.modo = abaCob;
        modos.definir(abaCob);
      }
    }
    mapa.estilizar({ modo: estado.modo, modoAlcance: modoAlc() });
    renderInspetor();
    renderLegenda();
    renderDiretorio();
  }

  function htmlSimuladorCard() {
    const cat = simulador.categoria;
    const armado = simulador.aguardandoClique;
    const res = resumoSim[cat];
    const propsCat = simulador.propostas.filter(p => p.cat === cat);
    const todasProps = simulador.propostas;
    const corCat = tematica.corCategoria(cat);
    const nomeUnid = cat === "saude" ? "UBS" : "Escola";
    const alvoExtra = cat === "saude"
      ? (res.ganhoIdosos > 0 ? ` (incl. <b>+${fmt.int(res.ganhoIdosos)} idosos 60+</b>)` : "")
      : (res.ganhoCriancas > 0 ? ` (incl. <b>+${fmt.int(res.ganhoCriancas)} crianças 0–14</b>)` : "");

    return `
      <div class="geopro-sim-card ${armado ? "is-armed" : ""}">
        <div class="geopro-iso-head">
          <span>🏗️ Simulador "Onde Construir?"</span>
          ${todasProps.length ? `<button type="button" class="geopro-sim-del" data-sim-acao="limpar" title="Limpar todas as unidades simuladas">Limpar (${todasProps.length})</button>` : `<small style="color:var(--text-dim)">MCLP + Isócrona</small>`}
        </div>
        <div class="geopro-iso-pills" style="grid-template-columns:1fr 1fr;">
          <button type="button" class="geopro-iso-pill ${cat === "saude" ? "is-active" : ""}" data-sim-cat="saude">🏥 Nova UBS (Saúde)</button>
          <button type="button" class="geopro-iso-pill ${cat === "educacao" ? "is-active" : ""}" data-sim-cat="educacao">🏫 Nova Escola / Creche</button>
        </div>
        <div class="geopro-sim-actions">
          <button type="button" class="geopro-sim-btn ${armado ? "is-active" : ""}" data-sim-acao="clicar">
            ${armado ? "📍 Clique no mapa…" : `➕ Clicar local (${nomeUnid})`}
          </button>
          <button type="button" class="geopro-sim-btn is-magic" data-sim-acao="sugerir" title="Algoritmo Maximal Covering Location Problem ponderando ${cat === "saude" ? "idosos 60+" : "crianças 0–14"}">
            🎯 Sugerir Top 3 (IA)
          </button>
        </div>
        ${armado ? `<div style="font-size:10.5px;color:var(--accent-highlight);">Clique em qualquer ponto do mapa para implantar uma nova ${nomeUnid} e recalcular a cobertura ao vivo (Esc para sair).</div>` : ""}
        ${res.temNovas ? `
          <div class="geopro-sim-gain">
            <div>Cobertura (${rotuloCurtoAlc()}): de <b>${fmt.pct(res.pctAntes, 1)}</b> para <b>${fmt.pct(res.pctDepois, 1)}</b></div>
            <div>Impacto: <b>+${fmt.int(res.ganhoPop)} moradores</b> atendidos${alvoExtra}</div>
            <div>Setores críticos: de <b>${res.criticosAntes}</b> para <b>${res.criticosDepois}</b></div>
          </div>` : ""}
        ${propsCat.length ? `
          <div class="geopro-sim-list">
            ${propsCat.map(p => `
              <div class="geopro-sim-item">
                <span style="display:inline-flex;align-items:center;gap:5px;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">
                  <i class="atlas-swatch is-round" style="background:${corCat}"></i>${esc(p.rotulo)}
                </span>
                <button type="button" class="geopro-sim-del" data-sim-remover="${esc(p.id)}" title="Remover unidade">✕</button>
              </div>`).join("")}
          </div>` : ""}
      </div>`;
  }

  // --------------------------------------------------- widgets do inspetor
  function htmlSeletorIsocrona() {
    if (!temIsocronas) return "";
    const m = modoAlc();
    const cs = dadosAlcance("saude");
    const ce = dadosAlcance("educacao");
    return `
      <div class="geopro-iso-box">
        <div class="geopro-iso-head">
          <span>Alcance & Isócronas Viárias</span>
          <small style="color:var(--text-dim);font-weight:500;">${fmt.dec(C.rede_viaria?.km_mapeados || R.vias_km, 0)} km de ruas</small>
        </div>
        <div class="geopro-iso-pills">
          <button type="button" class="geopro-iso-pill ${m === "caminhada" ? "is-active" : ""}" data-modo-alcance="caminhada" title="Cidade de 15 minutos: caminhada pelas ruas reais com penalidade de ladeira (Tobler)">🚶 15 min a pé</button>
          <button type="button" class="geopro-iso-pill ${m === "ambulancia" ? "is-active" : ""}" data-modo-alcance="ambulancia" title="Resposta viária em 10 min respeitando classe da via e mão única">🚑 10 min viário</button>
          <button type="button" class="geopro-iso-pill ${m === "raio" ? "is-active" : ""}" data-modo-alcance="raio" title="Raio euclidiano clássico em linha reta (${raioKm} km)">⭕ Raio ${raioKm} km</button>
        </div>
        <div style="display:flex;justify-content:space-between;font-size:11px;color:var(--text-muted);">
          <span>Saúde: <b style="color:var(--text-primary)">${fmt.pct(cs.populacao, 0)}</b> (${fmt.int(cs.populacao_abs ?? Math.round(cs.populacao * R.populacao))} hab)</span>
          <span>Educação: <b style="color:var(--text-primary)">${fmt.pct(ce.populacao, 0)}</b></span>
        </div>
      </div>`;
  }

  function htmlPiramide(mascArr, femArr, subtitulo) {
    if (!mascArr || !femArr || !CEN?.faixas_piramide) return "";
    const tot = mascArr.reduce((a, b) => a + b, 0) + femArr.reduce((a, b) => a + b, 0);
    if (tot <= 0) return "";
    const maxVal = Math.max(1, ...mascArr, ...femArr);
    const faixas = CEN.faixas_piramide;
    let linhas = "";
    for (let i = faixas.length - 1; i >= 0; i--) {
      const wm = ((mascArr[i] / maxVal) * 100).toFixed(1);
      const wf = ((femArr[i] / maxVal) * 100).toFixed(1);
      linhas += `
        <div class="geopro-pir-row" title="${faixas[i]} anos · Homens: ${fmt.int(mascArr[i])} | Mulheres: ${fmt.int(femArr[i])}">
          <div class="geopro-pir-side is-masc"><i class="geopro-pir-bar" style="width:${wm}%"></i></div>
          <span class="geopro-pir-lbl">${esc(faixas[i])}</span>
          <div class="geopro-pir-side is-fem"><i class="geopro-pir-bar" style="width:${wf}%"></i></div>
        </div>`;
    }
    const totM = mascArr.reduce((a, b) => a + b, 0);
    const totF = femArr.reduce((a, b) => a + b, 0);
    return `
      <div class="geopro-sec-card">
        <div class="geopro-sec-title"><span>Pirâmide Etária (Censo 2022)</span><small>${esc(subtitulo)}</small></div>
        <div class="geopro-piramide">${linhas}</div>
        <div class="geopro-pir-leg">
          <span><i class="atlas-swatch" style="background:#38bdf8;width:8px;height:8px"></i> Homens ${fmt.pct(totM / tot, 0)}</span>
          <span>Mulheres ${fmt.pct(totF / tot, 0)} <i class="atlas-swatch" style="background:#f472b6;width:8px;height:8px"></i></span>
        </div>
      </div>`;
  }

  function htmlUsoSoloCard() {
    if (!U) return "";
    const ur = U.resumo;
    const app = ur.app_100m;
    const barras = U.classes
      .filter(c => c.fracao >= 0.005)
      .map(c => `<i style="width:${(c.fracao * 100).toFixed(1)}%;background:${c.cor}" title="${esc(c.nome)}: ${fmt.pct(c.fracao, 1)} (${fmt.dec(c.area_km2, 1)} km²)"></i>`)
      .join("");
    return `
      <div class="geopro-sec-card">
        <div class="geopro-sec-title">
          <span>Uso do Solo & APP (Satélite 10 m)</span>
          <small>Sentinel-1/2</small>
        </div>
        <div class="geopro-stack-bar">${barras}</div>
        <div class="geopro-uso-tags">
          <span><i class="atlas-swatch" style="background:#15803d"></i> Veg. nativa <b>${fmt.pct(ur.pct_vegetacao, 1)}</b></span>
          <span><i class="atlas-swatch" style="background:#f59e0b"></i> Agropecuária <b>${fmt.pct(ur.pct_agro, 1)}</b></span>
          <span><i class="atlas-swatch" style="background:#ef4444"></i> Mancha urbana <b>${fmt.pct(ur.pct_urbano, 1)}</b></span>
        </div>
        ${app && app.area_km2 > 0 ? `<div style="font-size:10.5px;color:var(--text-muted);padding-top:3px;border-top:1px solid var(--border-subtle);">
          Faixa hídrica 100 m (${fmt.dec(app.area_km2, 1)} km²): <b style="color:#22c55e">${fmt.pct(app.pct_preservada, 0)} preservada</b> · <b style="color:var(--warning)">${fmt.pct(app.pct_antropizada, 0)} antropizada</b>
        </div>` : ""}
      </div>`;
  }

  // --------------------------------------------------------------- dicas
  function conteudoDica(tipo, obj) {
    if (tipo === "setor") {
      const cs = cobSetor(obj, "saude");
      const ce = cobSetor(obj, "educacao");
      const clS = clsSetor(obj, "saude");
      const clE = clsSetor(obj, "educacao");
      const ts = tempoSetor(obj, "saude");
      const te = tempoSetor(obj, "educacao");
      const rotAlc = rotuloCurtoAlc();
      return {
        titulo: nomeSetor(obj),
        selo: obj.situacao.toUpperCase(),
        linhas: [
          ["Código IBGE", obj.id],
          ["População", `${fmt.int(obj.populacao)} hab`],
          ...(CEN?.tem_demografia ? [
            ["Crianças (0–14) / Idosos (60+)", `${fmt.pct(obj.pct_criancas, 1)} · ${fmt.pct(obj.pct_idosos, 1)}`]
          ] : []),
          ...(CEN?.tem_saneamento ? [
            ["Saneamento (água / esg. / lixo)", `${fmt.pct(obj.pct_agua_rede, 0)} · ${fmt.pct(obj.pct_esgoto_rede, 0)} · ${fmt.pct(obj.pct_coleta_lixo, 0)}`]
          ] : []),
          ["Densidade", `${densidade(obj.densidade)} hab/km² (${area(obj.area_km2)} km²)`],
          [`Saúde (${rotAlc})`, `${fmt.pct(cs, 0)} · ${COB[clS].rotulo}${ts != null ? ` (~${fmt.dec(ts, 1)} min)` : ""}`],
          [`Educação (${rotAlc})`, `${fmt.pct(ce, 0)} · ${COB[clE].rotulo}${te != null ? ` (~${fmt.dec(te, 1)} min)` : ""}`],
          ...(U && obj.uso_dominante ? [["Uso predominante", `${obj.uso_dominante} (${fmt.pct(obj.pct_vegetacao, 0)} veg.)`]] : []),
          ...(obj.alt_media != null ? [["Altitude / Declividade", `${fmt.int(obj.alt_media)} m · ${fmt.dec(obj.decl_media, 1)}%`]] : [])
        ]
      };
    }
    if (tipo === "alcance") {
      const c = dadosAlcance(obj);
      const meta = metaModoAlc();
      return {
        titulo: `Isócrona / Alcance ${obj === "saude" ? "da saúde" : "da educação"}`,
        selo: rotuloCurtoAlc(),
        linhas: [
          ["Área alcançável", `${fmt.dec(c.area_km2, 1)} km² (${fmt.pct(c.area_km2 / M.area_km2, 0)})`],
          ["População atendida", fmt.pct(c.populacao, 1)],
          ["Setores atendidos", `${c.classes.atendido || 0} de ${R.setores}`],
          ["Critério", meta.criterio]
        ]
      };
    }
    if (tipo === "ponto") {
      const linhas = [["Categoria", CATEGORIAS[obj.cat].rotulo]];
      if (obj.tipo) linhas.push(["Tipo", obj.tipo]);
      if (obj.endereco) linhas.push(["Endereço", obj.endereco]);
      if (obj.cnes) linhas.push(["CNES", obj.cnes]);
      if (obj.setor) linhas.push(["Setor censitário", obj.setor.slice(-4)]);
      return { titulo: obj.nome, selo: CATEGORIAS[obj.cat].curto, linhas };
    }
    if (tipo === "hidrografia") {
      return {
        titulo: obj.nome || "Curso d'água sem nome",
        selo: TIPO_AGUA[obj.tipo] || "Água",
        linhas: [["Trecho no município", `${fmt.dec(obj.comprimento_km, 2)} km`], ["Fonte", "OpenStreetMap"]]
      };
    }
    if (tipo === "via") {
      return {
        titulo: obj.nome || obj.ref || "Via sem nome",
        selo: obj.ref || "VIA",
        linhas: [["Classe", TIPO_VIA[obj.tipo] || obj.tipo], ["Trecho no município", `${fmt.dec(obj.comprimento_km, 2)} km`]]
      };
    }
    const app = U?.resumo?.app_100m;
    return {
      titulo: "Faixa de atenção hídrica (APP 100 m)",
      selo: "100 m",
      linhas: [
        ["Área na faixa", `${fmt.dec(R.faixa_km2, 2)} km²`],
        ...(app && app.area_km2 > 0 ? [
          ["Vegetação nativa preservada", fmt.pct(app.pct_preservada, 1)],
          ["Uso antrópico na faixa", fmt.pct(app.pct_antropizada, 1)]
        ] : []),
        ["Natureza", "Triagem indicativa (Sentinel 10 m)"]
      ]
    };
  }

  // ------------------------------------------------------------ inspetor
  function renderInspetor() {
    const sel = estado.selecao;
    const rotAlc = rotuloCurtoAlc();
    if (!sel) {
      const cs = dadosAlcance("saude");
      const ce = dadosAlcance("educacao");
      const san = CEN?.saneamento;
      inspetor.render({
        sobretitulo: `Município · ${M.estado} · IBGE ${M.codigo}`,
        titulo: M.nome,
        subtitulo: `${R.setores} setores censitários · Censo Demográfico 2022`,
        selo: M.uf,
        indicadores: [
          { rotulo: "População residente", valor: fmt.int(R.populacao), unidade: "hab" },
          { rotulo: "Domicílios", valor: fmt.int(R.domicilios) },
          { rotulo: "Área territorial", valor: fmt.dec(M.area_km2, 1), unidade: "km²" },
          { rotulo: "Densidade", valor: fmt.dec(densidadeMunicipal, 1), unidade: "hab/km²" },
          CEN?.tem_demografia && { rotulo: "Crianças (0–14 anos)", valor: fmt.pct(CEN.pct_criancas, 1), unidade: `(${fmt.int(CEN.criancas_0_14)})`, medidor: CEN.pct_criancas },
          CEN?.tem_demografia && { rotulo: "Idosos (60+ anos)", valor: fmt.pct(CEN.pct_idosos, 1), unidade: `(${fmt.int(CEN.idosos_60_mais)})`, medidor: CEN.pct_idosos },
          san && CEN?.tem_saneamento && { rotulo: "Água via rede geral", valor: fmt.pct(san.pct_agua_rede, 1), medidor: san.pct_agua_rede },
          san && CEN?.tem_saneamento && { rotulo: "Esgotamento adequado", valor: fmt.pct(san.pct_esgoto_rede, 1), medidor: san.pct_esgoto_rede },
          san && CEN?.tem_saneamento && { rotulo: "Coleta de lixo", valor: fmt.pct(san.pct_coleta_lixo, 1), medidor: san.pct_coleta_lixo },
          { rotulo: "População urbana", valor: fmt.pct(R.pop_urbana / (R.populacao || 1)), medidor: R.pop_urbana / (R.populacao || 1) },
          { rotulo: `Saúde (${rotAlc})`, valor: fmt.pct(cs.populacao, 0), unidade: `(${pontosDe("saude").length} un.)`, medidor: cs.populacao },
          { rotulo: `Educação (${rotAlc})`, valor: fmt.pct(ce.populacao, 0), unidade: `(${pontosDe("educacao").length} un.)`, medidor: ce.populacao },
          T && { rotulo: "Altitude", valor: `${fmt.int(T.estatisticas.alt_min)}–${fmt.int(T.estatisticas.alt_max)}`, unidade: "m" },
          T && { rotulo: "Declividade média", valor: fmt.dec(T.estatisticas.decl_media, 1), unidade: "%" }
        ],
        extra:
          htmlSimuladorCard() +
          htmlSeletorIsocrona() +
          htmlUsoSoloCard() +
          (CEN?.tem_demografia ? htmlPiramide(CEN.piramide_masc, CEN.piramide_fem, `Índice envelhec.: ${fmt.dec(CEN.indice_envelhecimento, 0)}`) : "") +
          `<div class="atlas-note">Malha viária mapeada: ${fmt.dec(R.malha_viaria_km || R.vias_km, 1)} km · ${R.urbanos} setores urbanos e ${R.rurais} rurais. Clique em um setor para detalhar sua pirâmide, saneamento e isócrona.</div>`
      });
    } else if (sel.tipo === "setor") {
      const s = setorPorId.get(sel.id);
      const dentro = D.pontos.filter(p => p.setor === s.id && p.cat !== "prefeitura");
      const cs = cobSetor(s, "saude");
      const ce = cobSetor(s, "educacao");
      const clS = clsSetor(s, "saude");
      const clE = clsSetor(s, "educacao");
      const ts = tempoSetor(s, "saude");
      const te = tempoSetor(s, "educacao");
      inspetor.render({
        sobretitulo: `Setor censitário · ${s.situacao}`,
        titulo: nomeSetor(s),
        subtitulo: `Código ${s.id} · Distrito ${s.distrito || M.nome}`,
        selo: s.situacao === "Urbana" ? "URB" : "RUR",
        indicadores: [
          { rotulo: "População", valor: fmt.int(s.populacao), unidade: "hab" },
          { rotulo: "Domicílios", valor: fmt.int(s.domicilios) },
          { rotulo: "Área", valor: area(s.area_km2), unidade: "km²" },
          { rotulo: "Densidade", valor: densidade(s.densidade), unidade: "hab/km²" },
          CEN?.tem_demografia && { rotulo: "Crianças (0–14)", valor: fmt.pct(s.pct_criancas, 1), unidade: `(${fmt.int(s.criancas_0_14)})`, medidor: s.pct_criancas },
          CEN?.tem_demografia && { rotulo: "Idosos (60+)", valor: fmt.pct(s.pct_idosos, 1), unidade: `(${fmt.int(s.idosos_60_mais)})`, medidor: s.pct_idosos },
          CEN?.tem_saneamento && { rotulo: "Água de rede", valor: fmt.pct(s.pct_agua_rede, 1), medidor: s.pct_agua_rede },
          CEN?.tem_saneamento && { rotulo: "Esgoto adequado", valor: fmt.pct(s.pct_esgoto_rede, 1), medidor: s.pct_esgoto_rede },
          CEN?.tem_saneamento && { rotulo: "Coleta de lixo", valor: fmt.pct(s.pct_coleta_lixo, 1), medidor: s.pct_coleta_lixo },
          U && { rotulo: "Vegetação nativa", valor: fmt.pct(s.pct_vegetacao, 0), unidade: s.uso_dominante ? `· ${s.uso_dominante.split("/")[0].trim().toLowerCase()}` : "", medidor: s.pct_vegetacao },
          { rotulo: `Saúde (${rotAlc})`, valor: fmt.pct(cs, 0), unidade: ts != null ? `~${fmt.dec(ts, 1)} min` : COB[clS].rotulo.toLowerCase(), medidor: cs },
          { rotulo: `Educação (${rotAlc})`, valor: fmt.pct(ce, 0), unidade: te != null ? `~${fmt.dec(te, 1)} min` : COB[clE].rotulo.toLowerCase(), medidor: ce },
          s.alt_media != null && { rotulo: "Altitude média", valor: fmt.int(s.alt_media), unidade: "m" },
          s.alt_media != null && { rotulo: "Declividade média", valor: fmt.dec(s.decl_media, 1), unidade: "%" }
        ],
        extra:
          htmlSimuladorCard() +
          htmlSeletorIsocrona() +
          (CEN?.tem_demografia ? htmlPiramide(s.piramide_masc, s.piramide_fem, `${rankingPop.indexOf(s.id) + 1}º em pop.`) : "") +
          (dentro.length
            ? `<div class="atlas-list-header"><span>Equipamentos no setor</span><span class="atlas-directory-meta">${dentro.length}</span></div>
               <div class="atlas-directory-list is-compact">${dentro.map(linhaPonto).join("")}</div>`
            : `<div class="atlas-note">Nenhum equipamento mapeado dentro deste setor.</div>`)
      });
    } else {
      const p = pontoPorId.get(sel.id);
      const s = p.setor ? setorPorId.get(p.setor) : null;
      const fonte = p.cat === "saude" ? (M.uf === "GO" ? "CNES / SES-GO" : "OpenStreetMap") : p.cat === "prefeitura" ? "Prefeitura" : "OpenStreetMap";
      inspetor.render({
        sobretitulo: CATEGORIAS[p.cat].longo,
        titulo: p.nome,
        subtitulo: p.endereco || "Endereço não informado na fonte",
        selo: CATEGORIAS[p.cat].curto,
        indicadores: [
          { rotulo: "Tipo", valor: esc(p.tipo || CATEGORIAS[p.cat].rotulo) },
          p.cnes ? { rotulo: "Código CNES", valor: esc(p.cnes) } : { rotulo: "Fonte", valor: fonte },
          { rotulo: "Latitude", valor: fmt.dec(p.lat, 5) },
          { rotulo: "Longitude", valor: fmt.dec(p.lon, 5) },
          s && { rotulo: "Setor censitário", valor: s.id.slice(-4), unidade: s.situacao.toLowerCase() },
          s && { rotulo: "População do setor", valor: fmt.int(s.populacao), unidade: "hab" }
        ],
        extra: s ? `<button class="atlas-btn is-block" data-abrir-setor="${s.id}">Ver ${esc(nomeSetor(s))}</button>` : ""
      });
    }
  }

  function renderTrilha() {
    const itens = [{ rotulo: M.estado, acao: () => selecionar(null) }, { rotulo: M.nome, acao: () => selecionar(null) }];
    const sel = estado.selecao;
    if (sel?.tipo === "setor") itens.push({ rotulo: nomeSetor(setorPorId.get(sel.id)) });
    if (sel?.tipo === "ponto") {
      const p = pontoPorId.get(sel.id);
      if (p.setor) itens.push({ rotulo: `Setor ${p.setor.slice(-4)}`, acao: () => selecionar({ tipo: "setor", id: p.setor }) });
      itens.push({ rotulo: p.nome });
    }
    trilha.render(itens);
  }

  // ----------------------------------------------------------- diretorio
  const metricaLista = () => (estado.modo === "situacao" ? "populacao" : estado.modo);

  function linhaSetor(s) {
    const m = metricaLista();
    const val = tematica.valorMetrica(s, m, modoAlc());
    return G.Diretorio.linha({
      cor: corSetor(s),
      nome: nomeSetor(s),
      sub: `${s.situacao} · ${area(s.area_km2)} km²`,
      meta: `${METRICAS[m].formatar(val)} ${METRICAS[m].unidade}`,
      selecionado: estado.selecao?.tipo === "setor" && estado.selecao.id === s.id,
      dados: { "abrir-setor": s.id, "linha-setor": s.id }
    });
  }

  function linhaPonto(p) {
    return G.Diretorio.linha({
      cor: tematica.corCategoria(p.cat),
      redondo: true,
      nome: p.nome,
      sub: p.tipo || CATEGORIAS[p.cat].rotulo,
      meta: CATEGORIAS[p.cat].curto,
      selecionado: estado.selecao?.tipo === "ponto" && estado.selecao.id === p.id,
      dados: { "abrir-ponto": p.id }
    });
  }

  function renderDiretorio() {
    const q = diretorio.filtro;
    if (diretorio.aba === "equipamentos") {
      const ordem = Object.keys(CATEGORIAS);
      const linhas = D.pontos
        .filter(p => !q || G.norm(`${p.nome} ${p.tipo} ${CATEGORIAS[p.cat].rotulo} ${p.endereco}`).includes(q))
        .sort((a, b) => ordem.indexOf(a.cat) - ordem.indexOf(b.cat) || a.nome.localeCompare(b.nome, "pt-BR"));
      diretorio.render(`Equipamentos (${linhas.length})`, linhas.map(linhaPonto), "Nenhum equipamento encontrado");
    } else {
      const m = metricaLista();
      const ma = modoAlc();
      const linhas = setores
        .filter(s => !q || G.norm(`${s.id} setor ${s.id.slice(-4)} ${s.situacao} ${s.uso_dominante || ""}`).includes(q))
        .sort((a, b) => tematica.valorMetrica(b, m, ma) - tematica.valorMetrica(a, m, ma));
      diretorio.render(`Setores (${linhas.length})`, linhas.map(linhaSetor), "Nenhum setor encontrado");
    }
  }

  function marcarLinha(id, ligado) {
    document.querySelectorAll(`[data-linha-setor="${id}"]`).forEach(r => r.classList.toggle("is-hover", ligado));
  }

  // ------------------------------------------------------------- legenda
  function renderLegenda() {
    const linhas = [];
    const rotAlc = rotuloCurtoAlc();
    if (estado.camadas.setores) {
      if (estado.modo === "situacao") {
        linhas.push(G.Legenda.chaves([
          { cor: tematica.corSituacao("Urbana"), rotulo: `Urbana (${R.urbanos})` },
          { cor: tematica.corSituacao("Rural"), rotulo: `Rural (${R.rurais})` }
        ], "Situação do setor"));
      } else if (tematica.ehCobertura(estado.modo)) {
        const cat = estado.modo === "cob_saude" ? "saude" : "educacao";
        const dAlc = dadosAlcance(cat);
        linhas.push(G.Legenda.chaves(Object.entries(COB).map(([k, c]) => ({
          cor: c.cor, rotulo: `${c.rotulo} (${dAlc.classes[k] || 0})`
        })), `${METRICAS[estado.modo].titulo} · ${rotAlc}`));
      } else {
        const m = METRICAS[estado.modo];
        const q = tematica.quebras[estado.modo];
        linhas.push(G.Legenda.rampa(m.titulo, tematica.coresRampa(estado.modo, estado.camadas.cores), `${m.formatar(q.min)} → ${m.formatar(q.max)} ${m.unidade}`));
      }
    }
    if (U && estado.camadas.uso_solo) {
      linhas.push(G.Legenda.chaves(
        U.classes.filter(c => c.fracao >= 0.005).map(c => ({ cor: c.cor, rotulo: `${c.nome.split("/")[0].trim()} ${fmt.pct(c.fracao, 0)}` })),
        "Uso do solo (10 m)"
      ));
    }
    if (T && estado.camadas.hipsometria) {
      const cores = Array.from({ length: 9 }, (_, i) => G.escala(T.rampa, i / 8));
      linhas.push(G.Legenda.rampa("Altitude", cores, `${fmt.int(T.estatisticas.cmin)} → ${fmt.int(T.estatisticas.cmax)} m`));
    }
    if (T && estado.camadas.declividade) {
      linhas.push(G.Legenda.chaves(
        T.classes_declividade.filter(c => c.fracao > 0).map(c => ({ cor: c.cor, rotulo: `${c.nome} ${fmt.pct(c.fracao, 0)}` })),
        "Declividade"
      ));
    }
    const chaves = Object.keys(CATEGORIAS)
      .filter(cat => estado.camadas[cat] && pontosDe(cat).length)
      .map(cat => ({ cor: tematica.corCategoria(cat), rotulo: CATEGORIAS[cat].rotulo, forma: "redondo" }));
    if (estado.camadas.hidrografia) chaves.push({ cor: G.cssVar("--accent-highlight"), rotulo: "Hidrografia", forma: "linha" });
    if (estado.camadas.vias) chaves.push({ cor: G.cssVar("--text-muted"), rotulo: "Vias", forma: "linha" });
    if (estado.camadas.faixa) chaves.push({ cor: G.cssVar("--warning"), rotulo: "APP 100 m" });
    if (estado.camadas.alcance_saude) chaves.push({ cor: tematica.corCategoria("saude"), rotulo: `Saúde (${rotAlc})` });
    if (estado.camadas.alcance_educacao) chaves.push({ cor: tematica.corCategoria("educacao"), rotulo: `Educação (${rotAlc})` });
    linhas.push(G.Legenda.chaves(chaves));
    legenda.render(linhas);
  }

  function renderFontes() {
    status.fontes([...D.fontes, mapa.atribuicaoBase(), "SIRGAS 2000 / WGS84"].filter(Boolean));
  }

  // ------------------------------------------------------------- selecao
  function selecionar(sel, enquadrar = true) {
    estado.selecao = sel;
    if (sel?.tipo === "ponto") camadas.definir(pontoPorId.get(sel.id).cat, true);
    mapa.estilizar({ selecao: sel });
    if (enquadrar) {
      if (!sel) mapa.enquadrarMunicipio();
      else if (sel.tipo === "setor") mapa.enquadrarSetor(sel.id);
      else mapa.enquadrarPonto(pontoPorId.get(sel.id));
    }
    renderInspetor();
    renderTrilha();
    renderDiretorio();
  }

  function atualizar({ mapa: redesenhar = false } = {}) {
    if (redesenhar) mapa.estilizar({ modo: estado.modo, modoAlcance: modoAlc() });
    renderLegenda();
    renderDiretorio();
  }

  // --------------------------------------------------------------- busca
  const busca = G.Busca({
    placeholder: "Buscar setor, unidade de saúde, escola, rio…",
    itens: () => {
      const rios = {};
      for (const f of D.hidrografia.features) {
        const { nome, tipo, comprimento_km } = f.properties;
        if (!nome) continue;
        (rios[nome] ||= { nome, tipo, km: 0, feicoes: [] });
        rios[nome].km += comprimento_km;
        rios[nome].feicoes.push(f);
      }
      return [
        ...setores.map(s => ({
          grupo: "Setores censitários", nome: nomeSetor(s), cor: corSetor(s),
          detalhe: `${s.id} · ${s.situacao} · ${fmt.int(s.populacao)} hab`, chave: `${s.id} ${s.situacao} ${s.uso_dominante || ""}`,
          abrir: () => selecionar({ tipo: "setor", id: s.id })
        })),
        ...D.pontos.map(p => ({
          grupo: CATEGORIAS[p.cat].longo, nome: p.nome, cor: tematica.corCategoria(p.cat), redondo: true,
          detalhe: [p.tipo, p.endereco].filter(Boolean).join(" · "), chave: `${p.tipo} ${p.endereco} ${p.cnes}`,
          abrir: () => selecionar({ tipo: "ponto", id: p.id })
        })),
        ...Object.values(rios).map(r => ({
          grupo: "Cursos d'água", nome: r.nome, cor: G.cssVar("--accent-highlight"),
          detalhe: `${TIPO_AGUA[r.tipo] || "Curso d'água"} · ${fmt.dec(r.km, 2)} km no município`,
          abrir: () => { camadas.definir("hidrografia", true); mapa.enquadrarFeicoes(r.feicoes); }
        }))
      ];
    },
    sugestoes: () => [
      ...rankingPop.slice(0, 6).map(id => setorPorId.get(id)).map(s => ({
        grupo: "Setores mais populosos", nome: nomeSetor(s), cor: corSetor(s),
        detalhe: `${fmt.int(s.populacao)} hab · ${s.situacao}`, abrir: () => selecionar({ tipo: "setor", id: s.id })
      })),
      ...pontosDe("prefeitura").map(p => ({
        grupo: "Atalhos", nome: p.nome, cor: tematica.corCategoria("prefeitura"), redondo: true,
        detalhe: p.endereco, abrir: () => selecionar({ tipo: "ponto", id: p.id })
      }))
    ]
  });

  // ------------------------------------------------------------- eventos
  document.addEventListener("click", e => {
    const btnSimCat = e.target.closest("[data-sim-cat]");
    if (btnSimCat) {
      simulador.definirCategoria(btnSimCat.dataset.simCat);
      renderInspetor();
      return;
    }
    const btnSimAcao = e.target.closest("[data-sim-acao]");
    if (btnSimAcao) {
      const acao = btnSimAcao.dataset.simAcao;
      if (acao === "clicar") {
        simulador.alternarModoClique();
        mapa.definirCursorSimulacao(simulador.aguardandoClique);
        renderInspetor();
      } else if (acao === "sugerir") {
        simulador.aplicarSugestoesOtimas(simulador.categoria);
        aplicarMudancaSimulador(true);
      } else if (acao === "limpar") {
        simulador.limpar();
        aplicarMudancaSimulador(false);
      }
      return;
    }
    const btnSimRem = e.target.closest("[data-sim-remover]");
    if (btnSimRem) {
      simulador.removerProposta(btnSimRem.dataset.simRemover);
      aplicarMudancaSimulador(false);
      return;
    }
    const btnIso = e.target.closest("[data-modo-alcance]");
    if (btnIso) {
      definirModoAlcance(btnIso.dataset.modoAlcance, true);
      return;
    }
    const alvo = e.target.closest("[data-abrir-setor],[data-abrir-ponto]");
    if (!alvo) return;
    if (alvo.dataset.abrirSetor) selecionar({ tipo: "setor", id: alvo.dataset.abrirSetor });
    else selecionar({ tipo: "ponto", id: alvo.dataset.abrirPonto });
  });

  diretorio.lista.addEventListener("mouseover", e => {
    const r = e.target.closest("[data-linha-setor]");
    if (r) mapa.realcarSetor(r.dataset.linhaSetor, true);
  });
  diretorio.lista.addEventListener("mouseout", e => {
    const r = e.target.closest("[data-linha-setor]");
    if (r && !r.contains(e.relatedTarget)) mapa.realcarSetor(r.dataset.linhaSetor, false);
  });

  G.atalho(e => e.key === "Escape", () => {
    if (simulador.aguardandoClique) {
      simulador.alternarModoClique(false);
      mapa.definirCursorSimulacao(false);
      renderInspetor();
      return;
    }
    if (busca.aberta) return busca.fechar();
    if (camadas.aberto) return camadas.fechar();
    const sel = estado.selecao;
    if (sel?.tipo === "ponto" && pontoPorId.get(sel.id).setor) selecionar({ tipo: "setor", id: pontoPorId.get(sel.id).setor });
    else if (sel) selecionar(null);
  });

  G.tema.aoMudar(() => {
    mapa.estilizar();
    mapa.sincronizar(estado.camadas);
    camadas.render();
    busca.reindexar();
    renderLegenda();
    renderDiretorio();
  });

  // --------------------------------------------------------------- inicio
  modos.definir(estado.modo);
  mapa.enquadrarMunicipio(false);
  mapa.sincronizar(estado.camadas);
  mapa.estilizar({ modo: estado.modo, estilo: estado.camadas.cores, modoAlcance: modoAlc() });
  status.coordenadas(M.centro[0], M.centro[1]);
  renderFontes();
  renderLegenda();
  selecionar(null, false);
})();
