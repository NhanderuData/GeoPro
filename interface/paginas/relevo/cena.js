/*
 * Cena 3D Turbinada do Relevo (Plotly WebGL):
 * - 3D Draping de Rios/Corregos, Rodovias/Vias Principais, Unidades de Saude (UBS/CNES) e Escolas;
 * - Alternancia de Pintura da Superficie 3D: Altitude (Hipsometria), Declividade (EMBRAPA) e Uso do Solo (Satelite 10 m);
 * - Ferramenta interativa de Corte de Perfil Topografico (Ponto A -> Ponto B) + Linha de Visada (Line of Sight);
 * - Simulador de Cota de Cheia / Alagamento 3D com lamina d'agua translucida sobre os vales submersos.
 */
GeoAtlas.Relevo = GeoAtlas.Relevo || {};

GeoAtlas.Relevo.Cena = (elementoId, D, eventos) => {
  const { cssVar, fmt } = GeoAtlas;
  const el = document.getElementById(elementoId);
  const g = D.grade;
  const S = D.sobreposicoes || {};
  const U3 = D.uso_solo_3d?.disponivel ? D.uso_solo_3d : null;

  const VISTAS = {
    perspectiva: { eye: { x: 0.78, y: -0.9, z: 0.6 }, up: { x: 0, y: 0, z: 1 } },
    planta: { eye: { x: 0, y: -0.001, z: 1.25 }, up: { x: 0, y: 1, z: 0 } },
    sul: { eye: { x: 0, y: -1.3, z: 0.3 }, up: { x: 0, y: 0, z: 1 } },
    leste: { eye: { x: 1.3, y: 0, z: 0.3 }, up: { x: 0, y: 0, z: 1 } }
  };

  const ABERTURA = { eye: { x: 0, y: -0.02, z: 1.8 }, up: { x: 0, y: 1, z: 0 } };
  const semMovimento = matchMedia("(prefers-reduced-motion: reduce)").matches;

  // Calcula declividade em % caso um arquivo antigo so tenha declividade em graus
  const matDeclivPct = g.declividade_pct || g.declividade.map(lin =>
    lin.map(v => (v == null ? null : Math.round(Math.tan((v * Math.PI) / 180) * 1000) / 10))
  );
  const rampaDeclivPadrao = D.cores.rampa_declividade || [
    [0.00, "#1a9850"], [0.07, "#91cf60"], [0.22, "#fee08b"],
    [0.50, "#fc8d59"], [0.80, "#d73027"], [1.00, "#7f0000"]
  ];

  // Grade reduzida (~130x130) exclusiva para a lamina d'agua 3D responder a 60 FPS ao arrastar o slider!
  const passoAgua = Math.max(1, Math.ceil(Math.max(g.z.length, g.x.length) / 130));
  const aguaX = g.x.filter((_, c) => c % passoAgua === 0);
  const aguaY = g.y.filter((_, r) => r % passoAgua === 0);
  const aguaTerreno = [];
  for (let r = 0; r < g.z.length; r += passoAgua) {
    const lin = [];
    for (let c = 0; c < g.x.length; c += passoAgua) {
      lin.push(g.z[r]?.[c] ?? null);
    }
    aguaTerreno.push(lin);
  }
  const areaCelulaAguaKm2 = (() => {
    const dx = aguaX.length > 1 ? Math.abs(aguaX[1] - aguaX[0]) : 0.03;
    const dy = aguaY.length > 1 ? Math.abs(aguaY[1] - aguaY[0]) : 0.03;
    return dx * dy;
  })();

  let estado = {
    vista: "perspectiva",
    exagero: 4,
    pintura: "altitude", // "altitude" | "declividade" | "uso_solo"
    cotaAgua: null,      // null = desligado, ou altitude absoluta em metros
    perfil: null,        // { a, b, linha3d, visada3d }
    mirando: false,
    camadas: {
      curvas: true,
      limite: true,
      hidrografia: !!S.hidrografia?.x?.length,
      vias: false,
      saude: !!S.saude?.length,
      educacao: !!S.educacao?.length,
      prefeitura: true,
      notaveis: true,
      eixos: true
    }
  };
  let camera = structuredClone(semMovimento ? VISTAS.perspectiva : ABERTURA);

  // ------------------------------------------------------ camera animada
  const ORIGEM = { x: 0, y: 0, z: 0 };
  const esferica = e => {
    const r = Math.hypot(e.x, e.y, e.z) || 1;
    return { r, az: Math.atan2(e.y, e.x), el: Math.asin(Math.max(-1, Math.min(1, e.z / r))) };
  };
  const cartesiana = ({ r, az, el }) => ({ x: r * Math.cos(el) * Math.cos(az), y: r * Math.cos(el) * Math.sin(az), z: r * Math.sin(el) });
  const misturar = (a, b, k) => ({ x: a.x + (b.x - a.x) * k, y: a.y + (b.y - a.y) * k, z: a.z + (b.z - a.z) * k });
  const suave = t => (t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2);
  let quadro = null;

  function pararAnimacao() {
    cancelAnimationFrame(quadro);
    quadro = null;
  }

  function voarPara(destino, ms = 1000) {
    pararAnimacao();
    if (semMovimento || ms <= 0) {
      camera = structuredClone(destino);
      return Plotly.relayout(el, { "scene.camera": camera });
    }
    const origem = structuredClone(camera);
    const a = esferica(origem.eye);
    const b = esferica(destino.eye);
    let giro = b.az - a.az;
    if (giro > Math.PI) giro -= 2 * Math.PI;
    if (giro < -Math.PI) giro += 2 * Math.PI;
    const inicio = performance.now();
    return new Promise(fim => {
      const passo = agora => {
        const t = Math.min(1, (agora - inicio) / ms);
        const k = suave(t);
        camera = {
          eye: cartesiana({ r: a.r + (b.r - a.r) * k, az: a.az + giro * k, el: a.el + (b.el - a.el) * k }),
          up: misturar(origem.up || { x: 0, y: 0, z: 1 }, destino.up, k),
          center: misturar(origem.center || ORIGEM, destino.center || ORIGEM, k)
        };
        Plotly.relayout(el, { "scene.camera": camera });
        if (t < 1) quadro = requestAnimationFrame(passo);
        else { quadro = null; fim(); }
      };
      quadro = requestAnimationFrame(passo);
    });
  }
  ["pointerdown", "wheel"].forEach(tipo => el.addEventListener(tipo, pararAnimacao, { passive: true }));

  const xy = (lat, lon) => {
    const ix = (lon - g.lon[0]) / (g.lon[g.lon.length - 1] - g.lon[0]);
    const iy = (lat - g.lat[0]) / (g.lat[g.lat.length - 1] - g.lat[0]);
    return [g.x[0] + ix * (g.x[g.x.length - 1] - g.x[0]), g.y[0] + iy * (g.y[g.y.length - 1] - g.y[0])];
  };

  /** Amostra altitude bilinear na grade 3D para qualquer ponto `(lin_f, col_f)` fracionario. */
  function amostrarGrade(linF, colF) {
    const h = g.z.length;
    const w = g.x.length;
    const r0 = Math.max(0, Math.min(h - 1, Math.floor(linF)));
    const r1 = Math.min(h - 1, r0 + 1);
    const c0 = Math.max(0, Math.min(w - 1, Math.floor(colF)));
    const c1 = Math.min(w - 1, c0 + 1);
    const z00 = g.z[r0]?.[c0];
    const z01 = g.z[r0]?.[c1] ?? z00;
    const z10 = g.z[r1]?.[c0] ?? z00;
    const z11 = g.z[r1]?.[c1] ?? z00;
    if (z00 == null) return null;
    const tr = linF - r0;
    const tc = colF - c0;
    return (z00 * (1 - tc) + z01 * tc) * (1 - tr) + (z10 * (1 - tc) + z11 * tc) * tr;
  }

  /** Calcula o corte de perfil topografico (90 amostras) + teste de Linha de Visada direta entre A e B! */
  function calcularCortePerfil(ptA, ptB) {
    const N = 90;
    const amostras = [];
    const lx = [], ly = [], lz = [];
    let distTotalKm = Math.hypot(ptB.x - ptA.x, ptB.y - ptA.y);
    let ganhoSubida = 0;
    let perdaDescida = 0;
    let rampaMaxPct = 0;
    let zMin = Infinity, zMax = -Infinity;

    for (let i = 0; i <= N; i++) {
      const t = i / N;
      const linF = ptA.lin + (ptB.lin - ptA.lin) * t;
      const colF = ptA.col + (ptB.col - ptA.col) * t;
      const px = ptA.x + (ptB.x - ptA.x) * t;
      const py = ptA.y + (ptB.y - ptA.y) * t;
      const z = amostrarGrade(linF, colF) ?? (ptA.z + (ptB.z - ptA.z) * t);
      const dKm = distTotalKm * t;

      if (z < zMin) zMin = z;
      if (z > zMax) zMax = z;
      if (i > 0) {
        const ant = amostras[i - 1];
        const dz = z - ant.z;
        const passoM = ((distTotalKm / N) * 1000) || 1;
        if (dz > 0) ganhoSubida += dz;
        else perdaDescida += Math.abs(dz);
        const rampa = (Math.abs(dz) / passoM) * 100;
        if (rampa > rampaMaxPct) rampaMaxPct = rampa;
      }

      amostras.push({ t, dKm, x: px, y: py, z });
      lx.push(px);
      ly.push(py);
      lz.push(z + 4.5);
    }

    // Teste de Linha de Visada (considerando torre/observador a +2,0 m do solo em A e B)
    const zOlhoA = ptA.z + 2.0;
    const zOlhoB = ptB.z + 2.0;
    let visadaLivre = true;
    let maxObstrucaoM = 0;
    let kmObstrucao = 0;

    for (let i = 1; i < N; i++) {
      const am = amostras[i];
      const zRaio = zOlhoA + (zOlhoB - zOlhoA) * am.t;
      am.zRaio = zRaio;
      if (am.z > zRaio) {
        visadaLivre = false;
        const obs = am.z - zRaio;
        if (obs > maxObstrucaoM) {
          maxObstrucaoM = obs;
          kmObstrucao = am.dKm;
        }
      }
    }
    amostras[0].zRaio = zOlhoA;
    amostras[N].zRaio = zOlhoB;

    return {
      a: ptA,
      b: ptB,
      distKm: distTotalKm,
      desnivelM: ptB.z - ptA.z,
      ganhoSubidaM: ganhoSubida,
      perdaDescidaM: perdaDescida,
      rampaMaxPct,
      zMin,
      zMax,
      visadaLivre,
      maxObstrucaoM,
      kmObstrucao,
      amostras,
      linha3d: { x: lx, y: ly, z: lz },
      visada3d: { x: [ptA.x, ptB.x], y: [ptA.y, ptB.y], z: [zOlhoA + 4, zOlhoB + 4] }
    };
  }

  function configSuperficie() {
    const c = D.cores;
    if (estado.pintura === "declividade") {
      return {
        surfacecolor: matDeclivPct,
        colorscale: rampaDeclivPadrao,
        cmin: 0,
        cmax: 55
      };
    }
    if (estado.pintura === "uso_solo" && U3) {
      return {
        surfacecolor: U3.matriz,
        colorscale: U3.rampa,
        cmin: 0,
        cmax: U3.cmax
      };
    }
    return {
      surfacecolor: undefined,
      colorscale: c.rampa,
      cmin: c.cmin,
      cmax: c.cmax
    };
  }

  function tracos() {
    const tinta = cssVar("--text-primary");
    const fundo = cssVar("--surface-bg");
    const perigo = cssVar("--danger");
    const surf = configSuperficie();

    const tracoTerreno = {
      type: "surface",
      name: "terreno",
      x: g.x, y: g.y, z: g.z,
      colorscale: surf.colorscale,
      cmin: surf.cmin,
      cmax: surf.cmax,
      showscale: false,
      hoverinfo: "none",
      lighting: { ambient: 0.68, diffuse: 0.72, roughness: 0.88, specular: 0.1, fresnel: 0.1 },
      lightposition: { x: 100, y: -150, z: 250 },
      contours: {
        x: { highlight: false }, y: { highlight: false },
        z: {
          show: estado.camadas.curvas, usecolormap: false,
          color: GeoAtlas.tema.atual() === "light" ? "rgba(40,32,24,0.35)" : "rgba(15,14,13,0.45)",
          width: 1, start: D.curvas.inicio, end: D.curvas.fim, size: D.curvas.passo,
          highlight: true, highlightcolor: tinta, highlightwidth: 2
        }
      }
    };
    if (surf.surfacecolor) tracoTerreno.surfacecolor = surf.surfacecolor;

    const lista = [tracoTerreno];

    // Lamina d'agua translucida 3D (Simulador de Cota de Cheia / Alagamento!)
    if (estado.cotaAgua != null) {
      const nivel = estado.cotaAgua;
      const zAgua = aguaTerreno.map(lin =>
        lin.map(zt => (zt != null && zt <= nivel ? nivel : null))
      );
      lista.push({
        type: "surface",
        name: "cheia",
        x: aguaX,
        y: aguaY,
        z: zAgua,
        colorscale: [[0, "#0284c7"], [1, "#38bdf8"]],
        showscale: false,
        opacity: 0.74,
        hoverinfo: "none",
        lighting: { ambient: 0.82, diffuse: 0.5, roughness: 0.25, specular: 0.65, fresnel: 0.4 }
      });
    }

    // 3D Draping: Rios e Corregos correndo pelos vales
    if (estado.camadas.hidrografia && S.hidrografia?.x?.length) {
      lista.push({
        type: "scatter3d", mode: "lines", name: "hidrografia", hoverinfo: "none",
        x: S.hidrografia.x, y: S.hidrografia.y, z: S.hidrografia.z,
        line: { color: "#38bdf8", width: 3.5 }
      });
    }

    // 3D Draping: Rodovias e Vias Principais
    if (estado.camadas.vias && S.vias?.x?.length) {
      lista.push({
        type: "scatter3d", mode: "lines", name: "vias", hoverinfo: "none",
        x: S.vias.x, y: S.vias.y, z: S.vias.z,
        line: { color: GeoAtlas.tema.atual() === "light" ? "#475569" : "#e2e8f0", width: 3 }
      });
    }

    if (estado.camadas.limite) {
      D.limite.forEach(anel => lista.push({
        type: "scatter3d", mode: "lines", name: "limite", hoverinfo: "none",
        x: anel.x, y: anel.y, z: anel.z, line: { color: tinta, width: 5 }
      }));
    }

    // Pinos 3D de Unidades de Saude (UBS / CNES)
    if (estado.camadas.saude && S.saude?.length) {
      const hPin = 18 + 5 * estado.exagero;
      const hx = [], hy = [], hz = [];
      S.saude.forEach(p => {
        hx.push(p.x, p.x, null);
        hy.push(p.y, p.y, null);
        hz.push(p.z, p.z + hPin, null);
      });
      lista.push({
        type: "scatter3d", mode: "lines", name: "hastes_saude", hoverinfo: "none",
        x: hx, y: hy, z: hz, line: { color: "#f472b6", width: 3 }
      });
      lista.push({
        type: "scatter3d", mode: "markers", name: "saude", hoverinfo: "none",
        x: S.saude.map(p => p.x),
        y: S.saude.map(p => p.y),
        z: S.saude.map(p => p.z + hPin),
        customdata: S.saude,
        marker: { size: 5.5, color: "#f472b6", line: { color: fundo, width: 1.5 } }
      });
    }

    // Pinos 3D de Escolas / Educacao
    if (estado.camadas.educacao && S.educacao?.length) {
      const hPin = 20 + 5 * estado.exagero;
      const hx = [], hy = [], hz = [];
      S.educacao.forEach(p => {
        hx.push(p.x, p.x, null);
        hy.push(p.y, p.y, null);
        hz.push(p.z, p.z + hPin, null);
      });
      lista.push({
        type: "scatter3d", mode: "lines", name: "hastes_edu", hoverinfo: "none",
        x: hx, y: hy, z: hz, line: { color: "#a78bfa", width: 3 }
      });
      lista.push({
        type: "scatter3d", mode: "markers", name: "educacao", hoverinfo: "none",
        x: S.educacao.map(p => p.x),
        y: S.educacao.map(p => p.y),
        z: S.educacao.map(p => p.z + hPin),
        customdata: S.educacao,
        marker: { size: 6, symbol: "diamond", color: "#a78bfa", line: { color: fundo, width: 1.5 } }
      });
    }

    if (estado.camadas.prefeitura) {
      const p = D.prefeitura;
      const altura = 40 + 10 * estado.exagero;
      lista.push({
        type: "scatter3d", mode: "lines+markers+text", name: "prefeitura", hoverinfo: "none",
        x: [p.x, p.x], y: [p.y, p.y], z: [p.z, p.z + altura],
        line: { color: perigo, width: 6 },
        marker: { color: perigo, size: [2, 8], line: { color: fundo, width: 2 } },
        text: ["", "Prefeitura"], textposition: "top center",
        textfont: { color: tinta, size: 12, family: cssVar("--font-ui") }
      });
    }

    if (estado.camadas.notaveis) {
      const e = D.estatisticas;
      const pts = [["Ponto mais alto", e.ponto_mais_alto, "▲"], ["Ponto mais baixo", e.ponto_mais_baixo, "▼"]];
      lista.push({
        type: "scatter3d", mode: "markers+text", name: "notaveis", hoverinfo: "none",
        x: pts.map(p => xy(p[1].lat, p[1].lon)[0]),
        y: pts.map(p => xy(p[1].lat, p[1].lon)[1]),
        z: pts.map(p => p[1].z + 6),
        customdata: pts.map(p => p[0]),
        text: pts.map(p => `${p[2]} ${fmt.int(p[1].z)} m`), textposition: "top center",
        textfont: { color: tinta, size: 11, family: cssVar("--font-mono") },
        marker: { size: 5, color: cssVar("--accent-highlight"), line: { color: fundo, width: 2 } }
      });
    }

    // Corte de Perfil Topografico A -> B + Linha de Visada Direta em 3D!
    if (estado.pontoA && !estado.perfil) {
      const a = estado.pontoA;
      lista.push({
        type: "scatter3d", mode: "markers+text", name: "perfil_a", hoverinfo: "none",
        x: [a.x], y: [a.y], z: [a.z + 10],
        text: ["A"], textposition: "top center",
        textfont: { color: "#facc15", size: 13, family: cssVar("--font-mono") },
        marker: { size: 8, color: "#facc15", line: { color: fundo, width: 2 } }
      });
    }
    if (estado.perfil) {
      const pf = estado.perfil;
      lista.push({
        type: "scatter3d", mode: "lines", name: "perfil_terreno", hoverinfo: "none",
        x: pf.linha3d.x, y: pf.linha3d.y, z: pf.linha3d.z,
        line: { color: "#facc15", width: 7 }
      });
      lista.push({
        type: "scatter3d", mode: "lines", name: "perfil_visada", hoverinfo: "none",
        x: pf.visada3d.x, y: pf.visada3d.y, z: pf.visada3d.z,
        line: { color: pf.visadaLivre ? "#4ade80" : "#f87171", width: 3, dash: "dash" }
      });
      lista.push({
        type: "scatter3d", mode: "markers+text", name: "perfil_ab", hoverinfo: "none",
        x: [pf.a.x, pf.b.x], y: [pf.a.y, pf.b.y], z: [pf.a.z + 10, pf.b.z + 10],
        text: ["A", "B"], textposition: "top center",
        textfont: { color: "#facc15", size: 13, family: cssVar("--font-mono") },
        marker: { size: 8, color: "#facc15", line: { color: fundo, width: 2 } }
      });
    }

    return lista;
  }

  function dominio() {
    if (innerWidth <= 640) return { x: [0, 1], y: [0.42, 1] };
    const lateral = (parseFloat(cssVar("--sidebar-w")) || 340) + 40;
    return { x: [Math.min(0.45, lateral / innerWidth), 1], y: [0, 1] };
  }

  function layout() {
    const eixo = titulo => ({
      title: { text: titulo, font: { size: 11, color: cssVar("--text-muted") } },
      visible: estado.camadas.eixos,
      showbackground: false,
      gridcolor: cssVar("--border-subtle"),
      zerolinecolor: cssVar("--border-medium"),
      linecolor: cssVar("--border-medium"),
      tickfont: { size: 10, color: cssVar("--text-dim"), family: cssVar("--font-mono") },
      nticks: 6,
      ticks: "",
      showspikes: false
    });
    return {
      paper_bgcolor: "rgba(0,0,0,0)",
      plot_bgcolor: "rgba(0,0,0,0)",
      font: { family: cssVar("--font-ui"), color: cssVar("--text-secondary") },
      margin: { l: 0, r: 0, t: 0, b: 0 },
      showlegend: false,
      uirevision: "cena",
      scene: {
        xaxis: eixo("Oeste–Leste (km)"),
        yaxis: eixo("Sul–Norte (km)"),
        zaxis: { ...eixo("Altitude (m)"), showgrid: false, nticks: 3 },
        domain: dominio(),
        aspectmode: "manual",
        aspectratio: { x: D.proporcao.x, y: D.proporcao.y, z: D.proporcao.z_real * estado.exagero },
        camera,
        dragmode: "turntable"
      }
    };
  }

  function desenhar() {
    return Plotly.react(el, tracos(), layout(), { responsive: true, displaylogo: false, displayModeBar: false, scrollZoom: true });
  }

  let ultimoMouse = null;
  el.addEventListener("mousemove", e => { ultimoMouse = e; eventos.aoMover?.(e); });
  const posicao = ev => (ev?.clientX != null ? ev : ultimoMouse);

  function extrairPontoTerreno(p) {
    const [lin, col] = Array.isArray(p.pointNumber) ? p.pointNumber : [p.pointNumber, 0];
    const z = g.z[lin]?.[col];
    if (z == null) return null;
    return {
      lin,
      col,
      x: g.x[col],
      y: g.y[lin],
      lat: g.lat[lin],
      lon: g.lon[col],
      z,
      declividade: g.declividade[lin]?.[col],
      usoIdx: U3 ? U3.matriz[lin]?.[col] : null
    };
  }

  function ligarEventos() {
    el.on("plotly_hover", ev => {
      const p = ev.points[0];
      const nome = p.data.name;
      if (nome === "terreno") {
        const pt = extrairPontoTerreno(p);
        if (!pt) return eventos.aoSair();
        const classeUso = pt.usoIdx != null ? U3?.classes?.[pt.usoIdx]?.nome : null;
        eventos.aoPassar({ tipo: "terreno", ...pt, classeUso }, posicao(ev.event));
      } else if (nome === "prefeitura") {
        eventos.aoPassar({ tipo: "prefeitura", lat: D.prefeitura.lat, lon: D.prefeitura.lon, z: D.prefeitura.z }, posicao(ev.event));
      } else if (nome === "saude" || nome === "educacao") {
        const item = p.customdata;
        if (item) eventos.aoPassar({ tipo: nome, rotulo: item.nome, subtipo: item.tipo, lat: item.lat, lon: item.lon, z: item.z }, posicao(ev.event));
      } else if (nome === "notaveis") {
        const pt = p.pointNumber === 0 ? D.estatisticas.ponto_mais_alto : D.estatisticas.ponto_mais_baixo;
        eventos.aoPassar({ tipo: "notavel", rotulo: p.customdata, lat: pt.lat, lon: pt.lon, z: pt.z }, posicao(ev.event));
      }
    });

    el.on("plotly_click", ev => {
      if (!estado.mirando) return;
      const p = ev.points?.[0];
      if (!p || p.data.name !== "terreno") return;
      const pt = extrairPontoTerreno(p);
      if (!pt) return;

      if (!estado.pontoA) {
        estado.pontoA = pt;
        desenhar();
        eventos.aoPerfil?.({ etapa: "aguardando_b", a: pt });
      } else {
        const corte = calcularCortePerfil(estado.pontoA, pt);
        estado.perfil = corte;
        estado.mirando = false;
        el.classList.remove("is-mirando");
        desenhar();
        eventos.aoPerfil?.({ etapa: "pronto", perfil: corte });
      }
    });

    el.on("plotly_unhover", () => eventos.aoSair());
    el.on("plotly_relayout", ev => {
      if (ev["scene.camera"] && !quadro) camera = ev["scene.camera"];
    });
  }

  desenhar().then(() => {
    ligarEventos();
    requestAnimationFrame(() => {
      el.classList.add("is-pronto");
      if (!semMovimento) setTimeout(() => voarPara(VISTAS[estado.vista], 1700), 250);
    });
  });
  let redimensionar = null;
  addEventListener("resize", () => { clearTimeout(redimensionar); redimensionar = setTimeout(desenhar, 150); });

  return {
    temUsoSolo: !!U3,
    estadoCamadasInicial: () => ({ ...estado.camadas }),
    vista(nome) {
      estado.vista = nome;
      voarPara(VISTAS[nome], 1100);
    },
    pintura(modo) {
      estado.pintura = modo;
      desenhar();
    },
    exagero(fator) { estado.exagero = fator; desenhar(); },
    camadas(novas) { estado.camadas = { ...estado.camadas, ...novas }; desenhar(); },
    tema: () => desenhar(),
    zoom(fator) {
      const e = camera.eye;
      voarPara({ ...camera, eye: { x: e.x * fator, y: e.y * fator, z: e.z * fator } }, 350);
    },
    restaurar() { voarPara(VISTAS[estado.vista], 900); },

    /** Inicia ou cancela a selecao de dois pontos A -> B para corte de perfil topografico. */
    iniciarPerfil() {
      estado.mirando = true;
      estado.pontoA = null;
      estado.perfil = null;
      el.classList.add("is-mirando");
      desenhar();
    },
    limparPerfil() {
      estado.mirando = false;
      estado.pontoA = null;
      estado.perfil = null;
      el.classList.remove("is-mirando");
      desenhar();
    },
    get mirandoPerfil() { return estado.mirando; },

    /** Define a lamina d'agua (+metros acima da calha base) e devolve `{ cotaAbsoluta, areaInundadaKm2, pctMunicipio }`. */
    definirCheia(laminaMetros) {
      if (!(laminaMetros > 0)) {
        estado.cotaAgua = null;
        desenhar();
        return { ativa: false };
      }
      const base = D.estatisticas.cota_calha_base ?? D.estatisticas.min;
      const cota = base + laminaMetros;
      estado.cotaAgua = cota;

      let celulasSubmersas = 0;
      let celulasValidas = 0;
      for (let r = 0; r < aguaTerreno.length; r++) {
        const lin = aguaTerreno[r];
        for (let c = 0; c < lin.length; c++) {
          const zt = lin[c];
          if (zt != null) {
            celulasValidas++;
            if (zt <= cota) celulasSubmersas++;
          }
        }
      }
      const areaKm2 = celulasSubmersas * areaCelulaAguaKm2;
      const pct = celulasValidas > 0 ? celulasSubmersas / celulasValidas : 0;
      desenhar();
      return {
        ativa: true,
        laminaM: laminaMetros,
        cotaM: cota,
        areaKm2,
        pct
      };
    }
  };
};
