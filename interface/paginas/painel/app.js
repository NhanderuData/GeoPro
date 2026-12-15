/*
 * Painel territorial: liga dados, mapa e componentes.
 * Estado unico (modo tematico, selecao, camadas) -> render dos componentes.
 */
(() => {
  "use strict";

  const G = GeoAtlas;
  const { fmt, esc } = G;
  const D = window.GEOPRO_DADOS;
  const R = D.resumo;
  const M = D.municipio;

  // --------------------------------------------------------------- dados
  const setores = D.setores.features.map(f => f.properties);
  const setorPorId = new Map(setores.map(s => [s.id, s]));
  const pontoPorId = new Map(D.pontos.map(p => [p.id, p]));
  const pontosDe = cat => D.pontos.filter(p => p.cat === cat);
  const rankingPop = [...setores].sort((a, b) => b.populacao - a.populacao).map(s => s.id);
  const densidadeMunicipal = R.populacao / M.area_km2;
  const tematica = G.Painel.Tematica(setores);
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

  // Estilos prontos: "geoatlas" (fundo neutro) e "detalhado" (satelite + cores quentes).
  const ESTILOS = {
    geoatlas: { base: "neutro", cores: "geoatlas", mascara: true },
    detalhado: { base: "satelite", cores: "calor", mascara: false }
  };
  let estiloSalvo = null;
  try { estiloSalvo = JSON.parse(localStorage.getItem("geopro-painel-estilo") || "null"); } catch (_) { /* ignore */ }

  const estado = {
    modo: "populacao",
    selecao: null, // { tipo: "setor" | "ponto", id }
    camadas: {
      estilo: "geoatlas", base: "neutro", cores: "geoatlas",
      setores: true, mascara: true,
      hipsometria: false, declividade: false,
      alcance_saude: false, alcance_educacao: false,
      hidrografia: true, nascentes: false, faixa: false,
      vias: false, limite: true,
      prefeitura: true, saude: true, educacao: true, publicos: false, parques: false
    }
  };
  if (estiloSalvo && typeof estiloSalvo === "object") {
    for (const k of ["estilo", "base", "cores", "mascara"]) if (k in estiloSalvo) estado.camadas[k] = estiloSalvo[k];
  }
  const corSetor = s => tematica.corSetor(s, estado.modo, estado.camadas.cores);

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
    nota: "A faixa hídrica é uma triagem de 100 m ao redor dos cursos d'água do OSM, não um mapeamento oficial de risco.",
    grupos: () => [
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
      { titulo: "Temática", itens: [
        { chave: "setores", rotulo: "Setores censitários", contagem: R.setores },
        { chave: "mascara", rotulo: "Escurecer entorno do município" }
      ] },
      ...(T ? [{ titulo: "Terreno (Copernicus GLO-30)", itens: [
        { chave: "hipsometria", rotulo: "Relevo sombreado (altitude)", cor: G.escala(T.rampa, 0.4) },
        { chave: "declividade", rotulo: "Declividade (classes EMBRAPA)", cor: T.classes_declividade[2].cor }
      ] }] : []),
      { titulo: `Cobertura (raio ${raioKm} km)`, itens: [
        { chave: "alcance_saude", rotulo: `Alcance da saúde · ${fmt.pct(C.saude.populacao, 0)} da pop.`, cor: tematica.corCategoria("saude") },
        { chave: "alcance_educacao", rotulo: `Alcance da educação · ${fmt.pct(C.educacao.populacao, 0)} da pop.`, cor: tematica.corCategoria("educacao") }
      ] },
      { titulo: "Hidrografia", itens: [
        { chave: "hidrografia", rotulo: "Rios e córregos", contagem: D.hidrografia.features.length, cor: G.cssVar("--accent-highlight") },
        { chave: "nascentes", rotulo: "Nascentes", contagem: pontosDe("nascentes").length, cor: tematica.corCategoria("nascentes"), redondo: true },
        { chave: "faixa", rotulo: "Faixa de atenção hídrica (100 m)", cor: G.cssVar("--warning") }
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
      else if (["base", "cores", "mascara"].includes(chave)) {
        const atual = estado.camadas;
        const preset = Object.entries(ESTILOS).find(([, e]) => e.base === atual.base && e.cores === atual.cores && e.mascara === atual.mascara);
        atual.estilo = preset ? preset[0] : "personalizado";
        salvarEstilo();
        camadas.render();
      }
      mapa.sincronizar(estado.camadas);
      mapa.estilizar({ estilo: estado.camadas.cores });
      renderLegenda();
      renderFontes();
      renderDiretorio();
    }
  });

  function salvarEstilo() {
    const { estilo, base, cores, mascara } = estado.camadas;
    try { localStorage.setItem("geopro-painel-estilo", JSON.stringify({ estilo, base, cores, mascara })); } catch (_) { /* ignore */ }
  }

  function aplicarEstilo(nome) {
    Object.assign(estado.camadas, ESTILOS[nome], { estilo: nome });
    salvarEstilo();
    camadas.render();
  }

  // Altitude e declividade sob o cursor (grade reduzida do DEM).
  function terrenoEm(lat, lon) {
    if (!T) return null;
    const g = T.grade;
    const lin = Math.floor((g.norte - lat) / g.passo_lat);
    const col = Math.floor((lon - g.oeste) / g.passo_lon);
    const z = g.altitude[lin]?.[col];
    return z == null ? null : { z, decl: g.declividade[lin]?.[col] };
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
      if (tipo === "setor") selecionar({ tipo: "setor", id: obj.id });
      else if (tipo === "ponto") selecionar({ tipo: "ponto", id: obj.id });
      else if (tipo === "vazio") selecionar(null, false);
    },
    aoCursor: (lat, lon) => {
      const t = terrenoEm(lat, lon);
      status.coordenadas(lat, lon, t ? `${fmt.int(t.z)} m · ${fmt.dec(t.decl, 1)}% decl.` : "");
    },
    aoEscala: mpp => status.escala(mpp)
  });

  G.Zoom({ aproximar: mapa.aproximar, afastar: mapa.afastar, restaurar: () => selecionar(null) });

  // --------------------------------------------------------------- dicas
  function conteudoDica(tipo, obj) {
    if (tipo === "setor") {
      return {
        titulo: nomeSetor(obj),
        selo: obj.situacao.toUpperCase(),
        linhas: [
          ["Código IBGE", obj.id],
          ["População", `${fmt.int(obj.populacao)} hab`],
          ["Domicílios", fmt.int(obj.domicilios)],
          ["Moradores / domicílio", obj.domicilios ? fmt.dec(obj.hab_dom, 2) : "—"],
          ["Área", `${area(obj.area_km2)} km²`],
          ["Densidade", `${densidade(obj.densidade)} hab/km²`],
          ["Parcela da população", fmt.pct(obj.populacao / (R.populacao || 1))],
          [`Saúde ≤ ${raioKm} km`, `${fmt.pct(obj.cob_saude, 0)} · ${COB[obj.classe_saude].rotulo}`],
          [`Educação ≤ ${raioKm} km`, `${fmt.pct(obj.cob_educacao, 0)} · ${COB[obj.classe_educacao].rotulo}`],
          ...(obj.alt_media != null ? [["Altitude média", `${fmt.int(obj.alt_media)} m`], ["Declividade média", `${fmt.dec(obj.decl_media, 1)}%`]] : [])
        ]
      };
    }
    if (tipo === "alcance") {
      const c = C[obj];
      return {
        titulo: `Alcance ${obj === "saude" ? "da saúde" : "da educação"}`,
        selo: `${raioKm} km`,
        linhas: [
          ["Área coberta", `${fmt.dec(c.area_km2, 1)} km² (${fmt.pct(c.area_km2 / M.area_km2, 0)})`],
          ["População coberta", fmt.pct(c.populacao, 1)],
          ["Setores atendidos", `${c.classes.atendido || 0} de ${R.setores}`],
          ["Critério", "Distância em linha reta"]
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
    return {
      titulo: "Faixa de atenção hídrica",
      selo: "100 m",
      linhas: [["Área na faixa", `${fmt.dec(R.faixa_km2, 2)} km²`], ["Natureza", "Triagem indicativa"], ["Aviso", "Não é mapa oficial de risco"]]
    };
  }

  // ------------------------------------------------------------ inspetor
  function renderInspetor() {
    const sel = estado.selecao;
    if (!sel) {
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
          { rotulo: "Moradores / domicílio", valor: fmt.dec(R.populacao / (R.domicilios || 1), 2) },
          { rotulo: "População urbana", valor: fmt.pct(R.pop_urbana / (R.populacao || 1)), medidor: R.pop_urbana / (R.populacao || 1) },
          { rotulo: "Unidades de saúde", valor: fmt.int(pontosDe("saude").length) },
          { rotulo: "Pontos de educação", valor: fmt.int(pontosDe("educacao").length) },
          { rotulo: `Cobertura saúde (≤${raioKm} km)`, valor: fmt.pct(C.saude.populacao, 0), unidade: "da pop.", medidor: C.saude.populacao },
          { rotulo: `Cobertura educação (≤${raioKm} km)`, valor: fmt.pct(C.educacao.populacao, 0), unidade: "da pop.", medidor: C.educacao.populacao },
          T && { rotulo: "Altitude", valor: `${fmt.int(T.estatisticas.alt_min)}–${fmt.int(T.estatisticas.alt_max)}`, unidade: "m" },
          T && { rotulo: "Declividade média", valor: fmt.dec(T.estatisticas.decl_media, 1), unidade: "%" },
          { rotulo: "Cursos d'água", valor: fmt.dec(R.hidro_km, 1), unidade: "km" },
          { rotulo: "Vias principais", valor: fmt.dec(R.vias_km, 1), unidade: "km" }
        ],
        extra: `<div class="atlas-note">Perímetro de ${fmt.dec(M.perimetro_km, 1)} km · ${R.urbanos} setores urbanos e ${R.rurais} rurais. Clique em um setor ou equipamento para detalhar.</div>`
      });
    } else if (sel.tipo === "setor") {
      const s = setorPorId.get(sel.id);
      const dentro = D.pontos.filter(p => p.setor === s.id && p.cat !== "prefeitura");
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
          { rotulo: "Moradores / domicílio", valor: s.domicilios ? fmt.dec(s.hab_dom, 2) : "—" },
          { rotulo: "Ranking populacional", valor: `${rankingPop.indexOf(s.id) + 1}º`, unidade: `de ${R.setores}` },
          { rotulo: "Parcela da população", valor: fmt.pct(s.populacao / (R.populacao || 1)), medidor: s.populacao / (tematica.quebras.populacao.max || 1) },
          { rotulo: "Densidade vs. município", valor: `${fmt.dec(s.densidade / densidadeMunicipal, 1)}×` },
          { rotulo: `Saúde ≤ ${raioKm} km`, valor: fmt.pct(s.cob_saude, 0), unidade: COB[s.classe_saude].rotulo.toLowerCase(), medidor: s.cob_saude },
          { rotulo: `Educação ≤ ${raioKm} km`, valor: fmt.pct(s.cob_educacao, 0), unidade: COB[s.classe_educacao].rotulo.toLowerCase(), medidor: s.cob_educacao },
          s.alt_media != null && { rotulo: "Altitude média", valor: fmt.int(s.alt_media), unidade: "m" },
          s.alt_media != null && { rotulo: "Declividade média", valor: fmt.dec(s.decl_media, 1), unidade: "%" }
        ],
        extra: dentro.length
          ? `<div class="atlas-list-header"><span>Equipamentos no setor</span><span class="atlas-directory-meta">${dentro.length}</span></div>
             <div class="atlas-directory-list is-compact">${dentro.map(linhaPonto).join("")}</div>`
          : `<div class="atlas-note">Nenhum equipamento mapeado dentro deste setor.</div>`
      });
    } else {
      const p = pontoPorId.get(sel.id);
      const s = p.setor ? setorPorId.get(p.setor) : null;
      const fonte = p.cat === "saude" ? "CNES / SES-GO" : p.cat === "prefeitura" ? "Prefeitura" : "OpenStreetMap";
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
    return G.Diretorio.linha({
      cor: corSetor(s),
      nome: nomeSetor(s),
      sub: `${s.situacao} · ${area(s.area_km2)} km²`,
      meta: `${METRICAS[m].formatar(s[m])} ${METRICAS[m].unidade}`,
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
      const linhas = setores
        .filter(s => !q || G.norm(`${s.id} setor ${s.id.slice(-4)} ${s.situacao}`).includes(q))
        .sort((a, b) => b[m] - a[m]);
      diretorio.render(`Setores (${linhas.length})`, linhas.map(linhaSetor), "Nenhum setor encontrado");
    }
  }

  function marcarLinha(id, ligado) {
    document.querySelectorAll(`[data-linha-setor="${id}"]`).forEach(r => r.classList.toggle("is-hover", ligado));
  }

  // ------------------------------------------------------------- legenda
  function renderLegenda() {
    const linhas = [];
    if (estado.camadas.setores) {
      if (estado.modo === "situacao") {
        linhas.push(G.Legenda.chaves([
          { cor: tematica.corSituacao("Urbana"), rotulo: `Urbana (${R.urbanos})` },
          { cor: tematica.corSituacao("Rural"), rotulo: `Rural (${R.rurais})` }
        ], "Situação do setor"));
      } else if (tematica.ehCobertura(estado.modo)) {
        const cat = estado.modo === "cob_saude" ? "saude" : "educacao";
        linhas.push(G.Legenda.chaves(Object.entries(COB).map(([k, c]) => ({
          cor: c.cor, rotulo: `${c.rotulo} (${C[cat].classes[k] || 0})`
        })), `${METRICAS[estado.modo].titulo} ≤ ${raioKm} km`));
      } else {
        const m = METRICAS[estado.modo];
        const q = tematica.quebras[estado.modo];
        linhas.push(G.Legenda.rampa(m.titulo, tematica.coresRampa(estado.modo, estado.camadas.cores), `${m.formatar(q.min)} → ${m.formatar(q.max)} ${m.unidade}`));
      }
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
    if (estado.camadas.faixa) chaves.push({ cor: G.cssVar("--warning"), rotulo: "Faixa 100 m" });
    if (estado.camadas.alcance_saude) chaves.push({ cor: tematica.corCategoria("saude"), rotulo: `Alcance saúde ${raioKm} km` });
    if (estado.camadas.alcance_educacao) chaves.push({ cor: tematica.corCategoria("educacao"), rotulo: `Alcance educação ${raioKm} km` });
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
    if (redesenhar) mapa.estilizar({ modo: estado.modo });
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
          detalhe: `${s.id} · ${s.situacao} · ${fmt.int(s.populacao)} hab`, chave: `${s.id} ${s.situacao}`,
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

  // Esc: fecha busca/camadas ou sobe um nivel na hierarquia.
  G.atalho(e => e.key === "Escape", () => {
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
  mapa.estilizar({ modo: estado.modo, estilo: estado.camadas.cores });
  status.coordenadas(M.centro[0], M.centro[1]);
  renderFontes();
  renderLegenda();
  selecionar(null, false);
})();
