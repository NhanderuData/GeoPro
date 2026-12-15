/*
 * Nucleo GeoAtlas: namespace, formatacao pt-BR, utilitarios de DOM e tema.
 * Todos os componentes se registram em window.GeoAtlas.
 */
window.GeoAtlas = (() => {
  "use strict";

  const root = document.documentElement;

  const fmt = {
    int: n => Math.round(Number(n) || 0).toLocaleString("pt-BR"),
    dec: (n, d = 1) => Number(n || 0).toLocaleString("pt-BR", { minimumFractionDigits: d, maximumFractionDigits: d }),
    pct: (n, d = 1) => `${Number((n || 0) * 100).toLocaleString("pt-BR", { minimumFractionDigits: d, maximumFractionDigits: d })}%`,
    coord: (lat, lon) =>
      `${Math.abs(lat).toFixed(5)}° ${lat < 0 ? "S" : "N"}, ${Math.abs(lon).toFixed(5)}° ${lon < 0 ? "W" : "E"}`
  };

  const esc = s =>
    String(s ?? "").replace(/[&<>"']/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

  const norm = s => String(s ?? "").normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase();

  const $ = id => document.getElementById(id);

  const cssVar = name => getComputedStyle(root).getPropertyValue(name).trim();

  /** Interpola uma rampa de cores [[r,g,b], ...] ou ["#hex", ...] em t ∈ [0, 1]. */
  function rampa(paradas, t) {
    const rgb = paradas.map(p => (typeof p === "string" ? hexParaRgb(p) : p));
    const x = Math.max(0, Math.min(1, t)) * (rgb.length - 1);
    const i0 = Math.floor(x);
    const i1 = Math.min(rgb.length - 1, i0 + 1);
    const f = x - i0;
    const c = rgb[i0].map((v, k) => Math.round(v + (rgb[i1][k] - v) * f));
    return `rgb(${c[0]},${c[1]},${c[2]})`;
  }

  /** Cor de uma escala Plotly [[pos, "#hex"], ...] na posicao t. */
  function escala(stops, t) {
    const u = Math.max(0, Math.min(1, t));
    for (let i = 1; i < stops.length; i++) {
      const [p0, c0] = stops[i - 1];
      const [p1, c1] = stops[i];
      if (u <= p1) return rampa([c0, c1], (u - p0) / (p1 - p0 || 1));
    }
    return stops[stops.length - 1][1];
  }

  function hexParaRgb(hex) {
    const h = hex.replace("#", "");
    return [0, 2, 4].map(i => parseInt(h.slice(i, i + 2), 16));
  }

  // ------------------------------------------------------------------ tema
  const ouvintesTema = [];
  const tema = {
    atual: () => (root.getAttribute("data-palette") === "light" ? "light" : "dark"),
    definir(p) {
      if (p === "light") root.setAttribute("data-palette", "light");
      else root.removeAttribute("data-palette");
      try { localStorage.setItem("geopro-palette", p); } catch (_) { /* file:// sem storage */ }
      ouvintesTema.forEach(fn => fn(p));
    },
    alternar() { tema.definir(tema.atual() === "dark" ? "light" : "dark"); },
    aoMudar(fn) { ouvintesTema.push(fn); }
  };

  try {
    if (localStorage.getItem("geopro-palette") === "light") root.setAttribute("data-palette", "light");
  } catch (_) { /* ignore */ }

  // --------------------------------------------------------------- teclado
  /** Atalhos globais; ignora teclas simples enquanto o usuario digita. */
  function atalho(teste, acao) {
    document.addEventListener("keydown", e => {
      const digitando = /INPUT|TEXTAREA|SELECT/.test(document.activeElement?.tagName || "");
      if (teste(e, digitando)) acao(e);
    });
  }

  return { fmt, esc, norm, $, cssVar, rampa, escala, tema, atalho };
})();
