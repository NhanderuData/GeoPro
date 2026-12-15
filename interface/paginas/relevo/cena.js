/*
 * Cena 3D do relevo (Plotly).
 *   const cena = GeoAtlas.Relevo.Cena("cena", dados, { aoPassar(info, evento), aoMover(evento), aoSair() });
 *   cena.vista("planta"); cena.exagero(4); cena.camadas(estado); cena.tema(); cena.zoom(0.8)
 * info = { tipo: "terreno" | "prefeitura" | "notavel", lat, lon, z, declividade, rotulo }
 */
GeoAtlas.Relevo = GeoAtlas.Relevo || {};

GeoAtlas.Relevo.Cena = (elementoId, D, eventos) => {
  const { cssVar } = GeoAtlas;
  const el = document.getElementById(elementoId);
  const g = D.grade;

  const VISTAS = {
    perspectiva: { eye: { x: 1.05, y: -1.2, z: 0.8 }, up: { x: 0, y: 0, z: 1 } },
    planta: { eye: { x: 0, y: -0.001, z: 1.55 }, up: { x: 0, y: 1, z: 0 } },
    sul: { eye: { x: 0, y: -1.6, z: 0.35 }, up: { x: 0, y: 0, z: 1 } },
    leste: { eye: { x: 1.6, y: 0, z: 0.35 }, up: { x: 0, y: 0, z: 1 } }
  };

  let estado = { vista: "perspectiva", exagero: 4, camadas: { curvas: true, limite: true, prefeitura: true, notaveis: true, eixos: true } };
  let camera = structuredClone(VISTAS.perspectiva);

  const xy = (lat, lon) => {
    // Converte lat/lon para o sistema local (km) usando a propria grade.
    const ix = (lon - g.lon[0]) / (g.lon[g.lon.length - 1] - g.lon[0]);
    const iy = (lat - g.lat[0]) / (g.lat[g.lat.length - 1] - g.lat[0]);
    return [g.x[0] + ix * (g.x[g.x.length - 1] - g.x[0]), g.y[0] + iy * (g.y[g.y.length - 1] - g.y[0])];
  };

  function tracos() {
    const tinta = cssVar("--text-primary");
    const fundo = cssVar("--surface-bg");
    const perigo = cssVar("--danger");
    const c = D.cores;
    const lista = [
      {
        type: "surface",
        name: "terreno",
        x: g.x, y: g.y, z: g.z,
        colorscale: c.rampa, cmin: c.cmin, cmax: c.cmax,
        showscale: false,
        hoverinfo: "none",
        lighting: { ambient: 0.68, diffuse: 0.7, roughness: 0.9, specular: 0.1, fresnel: 0.1 },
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
      }
    ];
    if (estado.camadas.limite) {
      D.limite.forEach(anel => lista.push({
        type: "scatter3d", mode: "lines", name: "limite", hoverinfo: "none",
        x: anel.x, y: anel.y, z: anel.z, line: { color: tinta, width: 5 }
      }));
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
        text: pts.map(p => `${p[2]} ${GeoAtlas.fmt.int(p[1].z)} m`), textposition: "top center",
        textfont: { color: tinta, size: 11, family: cssVar("--font-mono") },
        marker: { size: 5, color: cssVar("--accent-highlight"), line: { color: fundo, width: 2 } }
      });
    }
    return lista;
  }

  // Area livre a direita do painel lateral (ou acima dele, no celular).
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
        // A caixa e baixa: grade vertical vira hachura, entao so a linha do eixo.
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

  // Eventos 3D do Plotly nem sempre trazem a posicao do mouse; guardamos a ultima.
  let ultimoMouse = null;
  el.addEventListener("mousemove", e => { ultimoMouse = e; eventos.aoMover?.(e); });
  const posicao = ev => (ev?.clientX != null ? ev : ultimoMouse);

  function ligarEventos() {
    el.on("plotly_hover", ev => {
      const p = ev.points[0];
      const nome = p.data.name;
      if (nome === "terreno") {
        const [lin, col] = Array.isArray(p.pointNumber) ? p.pointNumber : [p.pointNumber, 0];
        const z = g.z[lin]?.[col];
        if (z == null) return eventos.aoSair();
        eventos.aoPassar({ tipo: "terreno", lat: g.lat[lin], lon: g.lon[col], z, declividade: g.declividade[lin]?.[col] }, posicao(ev.event));
      } else if (nome === "prefeitura") {
        eventos.aoPassar({ tipo: "prefeitura", lat: D.prefeitura.lat, lon: D.prefeitura.lon, z: D.prefeitura.z }, posicao(ev.event));
      } else if (nome === "notaveis") {
        const pt = p.pointNumber === 0 ? D.estatisticas.ponto_mais_alto : D.estatisticas.ponto_mais_baixo;
        eventos.aoPassar({ tipo: "notavel", rotulo: p.customdata, lat: pt.lat, lon: pt.lon, z: pt.z }, posicao(ev.event));
      }
    });
    el.on("plotly_unhover", () => eventos.aoSair());
    el.on("plotly_relayout", ev => {
      if (ev["scene.camera"]) camera = ev["scene.camera"];
    });
  }

  desenhar().then(ligarEventos);
  let redimensionar = null;
  addEventListener("resize", () => { clearTimeout(redimensionar); redimensionar = setTimeout(desenhar, 150); });

  return {
    vista(nome) {
      estado.vista = nome;
      camera = structuredClone(VISTAS[nome]);
      desenhar();
    },
    exagero(fator) { estado.exagero = fator; desenhar(); },
    camadas(novas) { estado.camadas = { ...estado.camadas, ...novas }; desenhar(); },
    tema: () => desenhar(),
    zoom(fator) {
      const e = camera.eye;
      camera = { ...camera, eye: { x: e.x * fator, y: e.y * fator, z: e.z * fator } };
      desenhar();
    },
    restaurar() { camera = structuredClone(VISTAS[estado.vista]); desenhar(); }
  };
};
