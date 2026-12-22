/*
 * Tematica do painel: rampas de cor, classes por quantis, cobertura (raio ou isocronas viarias) e categorias.
 * GeoAtlas.Painel.Tematica(setores) -> { corSetor(setor, modo, estilo, modoAlcance), corCategoria, coresRampa, ... }
 *
 * estilo "geoatlas": rampas sobrias do GeoAtlas (uma por metrica, escura/clara).
 * estilo "calor":    rampa YlOrRd unica, pensada para ficar sobre satelite/mapas base.
 */
GeoAtlas.Painel = GeoAtlas.Painel || {};

GeoAtlas.Painel.Tematica = setores => {
  const { fmt, rampa, tema } = GeoAtlas;

  const RAMPAS = {
    populacao: {
      dark: [[26, 33, 41], [30, 62, 84], [36, 103, 138], [56, 156, 196], [125, 211, 252]],
      light: [[232, 237, 242], [158, 202, 225], [66, 146, 198], [33, 113, 181], [8, 69, 148]]
    },
    densidade: {
      dark: [[38, 30, 22], [84, 56, 28], [146, 92, 34], [214, 140, 52], [253, 196, 120]],
      light: [[246, 239, 228], [246, 208, 160], [236, 160, 86], [204, 106, 36], [140, 62, 14]]
    },
    domicilios: {
      dark: [[24, 33, 28], [29, 61, 45], [40, 102, 68], [58, 153, 98], [110, 214, 148]],
      light: [[237, 242, 235], [186, 218, 179], [116, 196, 118], [49, 163, 84], [0, 109, 44]]
    },
    pct_criancas: {
      dark: [[36, 25, 48], [76, 41, 114], [126, 58, 182], [176, 102, 234], [228, 181, 255]],
      light: [[245, 238, 252], [216, 188, 245], [172, 122, 228], [126, 62, 196], [76, 24, 138]]
    },
    pct_idosos: {
      dark: [[42, 24, 32], [96, 38, 62], [156, 54, 96], [216, 88, 136], [251, 168, 198]],
      light: [[252, 237, 243], [245, 190, 212], [226, 122, 164], [184, 56, 112], [122, 20, 66]]
    },
    indice_saneamento: {
      dark: [[24, 36, 40], [24, 74, 84], [24, 124, 136], [42, 178, 184], [128, 236, 232]],
      light: [[235, 247, 247], [174, 226, 226], [96, 192, 196], [28, 144, 152], [12, 88, 96]]
    },
    pct_vegetacao: {
      dark: [[24, 34, 24], [34, 68, 34], [48, 112, 48], [74, 168, 72], [148, 228, 132]],
      light: [[239, 247, 236], [194, 230, 180], [126, 198, 112], [58, 152, 56], [18, 94, 24]]
    }
  };
  // YlOrRd (ColorBrewer), usada no estilo "calor".
  const CALOR = [[255, 255, 204], [254, 217, 118], [253, 141, 60], [227, 26, 28], [128, 0, 38]];

  const SITUACAO = {
    dark: { Urbana: "#3a6e8f", Rural: "#3f6b47" },
    light: { Urbana: "#9cc3dc", Rural: "#b9d8a9" }
  };

  const COBERTURA = {
    atendido: { rotulo: "Atendido", cor: "#22c55e" },
    intermediario: { rotulo: "Intermediário", cor: "#f59e0b" },
    critico: { rotulo: "Crítico", cor: "#ef4444" }
  };

  const CATEGORIAS = {
    prefeitura: { rotulo: "Prefeitura", longo: "Prefeitura Municipal", curto: "PM", dark: "#f87171", light: "#dc2626" },
    saude: { rotulo: "Saúde", longo: "Unidades de saúde (CNES)", curto: "CNES", dark: "#f472b6", light: "#db2777" },
    educacao: { rotulo: "Educação", longo: "Educação (OSM)", curto: "EDU", dark: "#a78bfa", light: "#7c3aed" },
    publicos: { rotulo: "Equip. público", longo: "Equipamentos públicos (OSM)", curto: "PUB", dark: "#e7e5e4", light: "#475569" },
    parques: { rotulo: "Parque / área protegida", longo: "Parques e áreas protegidas (OSM)", curto: "VERDE", dark: "#4ade80", light: "#16a34a" },
    nascentes: { rotulo: "Nascente", longo: "Nascentes (OSM)", curto: "H₂O", dark: "#22d3ee", light: "#0891b2" }
  };

  const METRICAS = {
    populacao: { titulo: "População residente", unidade: "hab", formatar: v => fmt.int(v) },
    densidade: { titulo: "Densidade demográfica", unidade: "hab/km²", formatar: v => fmt.dec(v, v < 100 ? 1 : 0) },
    domicilios: { titulo: "Domicílios particulares", unidade: "dom.", formatar: v => fmt.int(v) },
    pct_criancas: { titulo: "Crianças e adolescentes (0–14)", unidade: "da pop.", formatar: v => fmt.pct(v, 1) },
    pct_idosos: { titulo: "População idosa (60+ anos)", unidade: "da pop.", formatar: v => fmt.pct(v, 1) },
    indice_saneamento: { titulo: "Índice de saneamento básico", unidade: "adequado", formatar: v => fmt.pct(v, 1) },
    pct_vegetacao: { titulo: "Cobertura vegetal nativa", unidade: "da área", formatar: v => fmt.pct(v, 0) },
    situacao: { titulo: "Situação do setor", unidade: "", formatar: v => v },
    cob_saude: { titulo: "Cobertura de saúde", unidade: "da área", formatar: v => fmt.pct(v, 0), classe: "classe_saude", cat: "saude" },
    cob_educacao: { titulo: "Cobertura de educação", unidade: "da área", formatar: v => fmt.pct(v, 0), classe: "classe_educacao", cat: "educacao" }
  };

  // Quebras por quantis (7 classes) para cada metrica numerica.
  const CLASSES = 7;
  const quebras = {};
  for (const m of Object.keys(RAMPAS)) {
    const vals = setores.map(s => Number(s[m]) || 0).filter(v => v > 0).sort((a, b) => a - b);
    const qs = [];
    if (vals.length) {
      for (let i = 1; i < CLASSES; i++) qs.push(vals[Math.min(vals.length - 1, Math.floor((i / CLASSES) * vals.length))]);
    }
    quebras[m] = { qs, min: vals[0] || 0, max: vals[vals.length - 1] || 0 };
  }

  const classe = (modo, v) => {
    if (!(v > 0)) return -1;
    let k = 0;
    while (k < quebras[modo].qs.length && v >= quebras[modo].qs[k]) k++;
    return k;
  };

  function corClasse(modo, k, estilo) {
    const t = k / (CLASSES - 1);
    return estilo === "calor" ? rampa(CALOR, 0.05 + 0.95 * t) : rampa(RAMPAS[modo][tema.atual()], 0.15 + 0.85 * t);
  }

  function classeCoberturaSetor(s, modo, modoAlcance = "caminhada") {
    const cat = METRICAS[modo]?.cat;
    if (!cat) return null;
    const chaveModal = `classe_${cat}_${modoAlcance}`;
    return s[chaveModal] || s[METRICAS[modo].classe] || "critico";
  }

  function valorCoberturaSetor(s, modo, modoAlcance = "caminhada") {
    const cat = METRICAS[modo]?.cat;
    if (!cat) return s[modo] || 0;
    const chaveModal = `cob_${cat}_${modoAlcance}`;
    return s[chaveModal] != null ? s[chaveModal] : (s[modo] || 0);
  }

  return {
    CATEGORIAS,
    METRICAS,
    COBERTURA,
    quebras,
    ehCobertura: modo => !!METRICAS[modo]?.classe,
    valorMetrica: (s, modo, modoAlcance = "caminhada") =>
      METRICAS[modo]?.classe ? valorCoberturaSetor(s, modo, modoAlcance) : (s[modo] ?? 0),
    classeCoberturaSetor,
    corSetor(s, modo, estilo = "geoatlas", modoAlcance = "caminhada") {
      if (modo === "situacao") return SITUACAO[tema.atual()][s.situacao] || SITUACAO[tema.atual()].Rural;
      if (METRICAS[modo]?.classe) {
        const cls = classeCoberturaSetor(s, modo, modoAlcance);
        return COBERTURA[cls]?.cor || COBERTURA.critico.cor;
      }
      const k = classe(modo, Number(s[modo]) || 0);
      if (k < 0) return estilo === "calor" ? rampa(CALOR, 0) : tema.atual() === "light" ? "#e4e2e0" : "#1b1a17";
      return corClasse(modo, k, estilo);
    },
    corSituacao: s => SITUACAO[tema.atual()][s],
    corCategoria: cat => CATEGORIAS[cat][tema.atual()],
    coresRampa: (modo, estilo) => Array.from({ length: CLASSES }, (_, k) => corClasse(modo, k, estilo))
  };
};
