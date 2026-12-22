/*
 * GeoAtlas.Exportar:
 * 1. Gerador de Laudo / Relatorio Executivo Municipal diagramado em formato A4 oficial (pronto p/ Imprimir / Salvar PDF)
 *    contendo:
 *      - Ficha sintese territorial & demografica + Grafico da Piramide Etaria (IBGE Censo 2022);
 *      - Comparativo de Cobertura (15 min a pe com declividade vs. 10 min viario vs. Raio 1,5 km);
 *      - Diagnostico de Saneamento Basico (agua, esgoto, lixo e ranking dos setores mais criticos);
 *      - Diagnostico Ambiental por Satelite 10 m (composicao do uso do solo + % de APP hidrica de 100 m preservada vs. antropizada);
 *      - Plano Diretor de Expansao sugerido pela IA (MCLP: as 3 novas UBS e 3 novas Escolas com coordenadas e impacto);
 *      - Caracterizacao Topografica (altitude e classes de declividade EMBRAPA).
 * 2. Exportador instantaneo de planilhas CSV (UTF-8 com BOM `;` para abrir direto no Excel brasileiro)
 *    e camadas vetoriais GeoJSON (RFC 7946 WGS84 para abrir direto no QGIS / ArcGIS).
 */
GeoAtlas.Exportar = (() => {
  "use strict";

  const { fmt, esc, norm } = GeoAtlas;

  const slugArquivo = nome =>
    norm(nome || "municipio").replace(/[^a-z0-9]+/g, "_").replace(/^_|_$/g, "") || "municipio";

  function baixarBlob(conteudo, nomeArquivo, mime) {
    const blob = new Blob([conteudo], { type: mime });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = nomeArquivo;
    document.body.appendChild(a);
    a.click();
    setTimeout(() => {
      a.remove();
      URL.revokeObjectURL(url);
    }, 600);
  }

  const celulaCsv = v => {
    if (v == null) return "";
    const s = typeof v === "number" ? String(v).replace(".", ",") : String(v);
    return /[;"\r\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s;
  };

  // ------------------------------------------------ 1. Exportacoes CSV (Excel)
  function exportarCsvSetores(D) {
    const slug = slugArquivo(D.municipio?.nome);
    if (!D.setores?.features) {
      // Caso o usuario clique a partir da pagina de Relevo 3D, exporta a tabela altimetrica/histograma
      if (D.histograma) {
        const cab = ["faixa_alt_min_m", "faixa_alt_max_m", "celulas_dem"];
        const linhas = [cab.join(";")];
        D.histograma.contagem.forEach((cnt, i) => {
          linhas.push([celulaCsv(D.histograma.bordas[i]), celulaCsv(D.histograma.bordas[i + 1]), celulaCsv(cnt)].join(";"));
        });
        baixarBlob("\uFEFF" + linhas.join("\r\n"), `relevo_altimetria_${slug}.csv`, "text/csv;charset=utf-8");
      }
      return;
    }

    const colunas = [
      ["id", "CD_SETOR"],
      ["situacao", "SITUACAO"],
      ["distrito", "DISTRITO"],
      ["area_km2", "AREA_KM2"],
      ["populacao", "POPULACAO_2022"],
      ["domicilios", "DOMICILIOS_2022"],
      ["densidade", "DENSIDADE_HAB_KM2"],
      ["hab_dom", "MORADORES_POR_DOM"],
      ["criancas_0_14", "CRIANCAS_0_14"],
      ["jovens_15_29", "JOVENS_15_29"],
      ["adultos_30_59", "ADULTOS_30_59"],
      ["idosos_60_mais", "IDOSOS_60_MAIS"],
      ["pct_criancas", "PROP_CRIANCAS"],
      ["pct_idosos", "PROP_IDOSOS"],
      ["indice_envelhecimento", "INDICE_ENVELHECIMENTO"],
      ["pct_agua_rede", "PROP_AGUA_REDE"],
      ["pct_esgoto_rede", "PROP_ESGOTO_ADEQUADO"],
      ["pct_coleta_lixo", "PROP_COLETA_LIXO"],
      ["pct_banheiro", "PROP_BANHEIRO_EXCLUSIVO"],
      ["indice_saneamento", "INDICE_SANEAMENTO"],
      ["cob_saude_caminhada", "COB_SAUDE_15MIN_PE"],
      ["tempo_saude_pe_min", "TEMPO_SAUDE_PE_MIN"],
      ["cob_saude_ambulancia", "COB_SAUDE_10MIN_AMB"],
      ["cob_saude", "COB_SAUDE_RAIO_1500M"],
      ["classe_saude_caminhada", "CLASSE_SAUDE_15MIN"],
      ["cob_educacao_caminhada", "COB_EDUCACAO_15MIN_PE"],
      ["tempo_edu_pe_min", "TEMPO_EDUCACAO_PE_MIN"],
      ["cob_educacao", "COB_EDUCACAO_RAIO_1500M"],
      ["classe_educacao_caminhada", "CLASSE_EDUCACAO_15MIN"],
      ["pct_vegetacao", "PROP_VEGETACAO_NATIVA_10M"],
      ["pct_agro", "PROP_AGROPECUARIA_10M"],
      ["pct_urbano_sat", "PROP_MANCHA_URBANA_10M"],
      ["uso_dominante", "USO_SOLO_PREDOMINANTE"],
      ["alt_media", "ALTITUDE_MEDIA_M"],
      ["decl_media", "DECLIVIDADE_MEDIA_PCT"]
    ];

    const linhas = [colunas.map(([, titulo]) => titulo).join(";")];
    for (const f of D.setores.features) {
      const p = f.properties || {};
      linhas.push(colunas.map(([chave]) => celulaCsv(p[chave])).join(";"));
    }
    baixarBlob("\uFEFF" + linhas.join("\r\n"), `setores_censo2022_${slug}.csv`, "text/csv;charset=utf-8");
  }

  function exportarCsvEquipamentos(D, extrasSimulados = []) {
    const slug = slugArquivo(D.municipio?.nome);
    const pts = [...(D.pontos || [])];
    for (const s of extrasSimulados) {
      pts.push({
        id: s.id,
        cat: s.cat,
        nome: s.rotulo,
        tipo: "Unidade Simulada / Sugerida (GeoPro)",
        endereco: "Simulação de Expansão",
        cnes: "",
        lat: s.lat,
        lon: s.lon,
        setor: ""
      });
    }
    if (!pts.length && D.sobreposicoes) {
      (D.sobreposicoes.saude || []).forEach((p, i) => pts.push({ id: `sau${i}`, cat: "saude", nome: p.nome, tipo: p.tipo, lat: p.lat, lon: p.lon }));
      (D.sobreposicoes.educacao || []).forEach((p, i) => pts.push({ id: `edu${i}`, cat: "educacao", nome: p.nome, tipo: p.tipo, lat: p.lat, lon: p.lon }));
    }

    const linhas = ["ID;CATEGORIA;NOME;TIPO;ENDERECO;CNES;LATITUDE;LONGITUDE;CD_SETOR"];
    for (const p of pts) {
      linhas.push([p.id, p.cat, p.nome, p.tipo, p.endereco, p.cnes, p.lat, p.lon, p.setor].map(celulaCsv).join(";"));
    }
    baixarBlob("\uFEFF" + linhas.join("\r\n"), `equipamentos_${slug}.csv`, "text/csv;charset=utf-8");
  }

  // ------------------------------------------- 2. Exportacoes GeoJSON (QGIS)
  function exportarGeoJsonSetores(D) {
    const slug = slugArquivo(D.municipio?.nome);
    if (!D.setores) return;
    const geojson = {
      type: "FeatureCollection",
      name: `setores_${slug}_geopro`,
      crs: { type: "name", properties: { name: "urn:ogc:def:crs:OGC:1.3:CRS84" } },
      features: D.setores.features
    };
    baixarBlob(JSON.stringify(geojson, null, 2), `setores_${slug}_qgis.geojson`, "application/geo+json;charset=utf-8");
  }

  function exportarGeoJsonEquipamentos(D, extrasSimulados = []) {
    const slug = slugArquivo(D.municipio?.nome);
    const features = (D.pontos || []).map(p => ({
      type: "Feature",
      properties: {
        id: p.id,
        categoria: p.cat,
        nome: p.nome,
        tipo: p.tipo,
        endereco: p.endereco,
        cnes: p.cnes,
        setor: p.setor,
        status: "Existente"
      },
      geometry: { type: "Point", coordinates: [p.lon, p.lat] }
    }));

    for (const s of extrasSimulados) {
      features.push({
        type: "Feature",
        properties: {
          id: s.id,
          categoria: s.cat,
          nome: s.rotulo,
          tipo: s.origem === "mclp" ? "Sugestão Ótima IA (MCLP)" : "Simulação Manual",
          endereco: "",
          cnes: "",
          setor: "",
          status: "Proposto"
        },
        geometry: { type: "Point", coordinates: [s.lon, s.lat] }
      });
    }

    const geojson = {
      type: "FeatureCollection",
      name: `equipamentos_${slug}_geopro`,
      crs: { type: "name", properties: { name: "urn:ogc:def:crs:OGC:1.3:CRS84" } },
      features
    };
    baixarBlob(JSON.stringify(geojson, null, 2), `equipamentos_${slug}_qgis.geojson`, "application/geo+json;charset=utf-8");
  }

  function exportarGeoJsonPacote(D) {
    const slug = slugArquivo(D.municipio?.nome);
    const features = [];
    const anexar = (fc, camadaNome) => {
      if (!fc?.features) return;
      for (const f of fc.features) {
        features.push({
          type: "Feature",
          properties: { _camada: camadaNome, ...(f.properties || {}) },
          geometry: f.geometry
        });
      }
    };
    anexar(D.limite, "limite_municipal");
    anexar(D.faixa_hidrica, "app_faixa_hidrica_100m");
    anexar(D.hidrografia, "hidrografia_osm");
    anexar(D.vias, "vias_principais_osm");
    if (D.cobertura?.modos?.caminhada) {
      anexar(D.cobertura.modos.caminhada.saude?.area, "isocrona_saude_15min_pe");
      anexar(D.cobertura.modos.caminhada.educacao?.area, "isocrona_educacao_15min_pe");
    }
    const geojson = {
      type: "FeatureCollection",
      name: `base_territorial_${slug}_geopro`,
      crs: { type: "name", properties: { name: "urn:ogc:def:crs:OGC:1.3:CRS84" } },
      features
    };
    baixarBlob(JSON.stringify(geojson, null, 2), `pacote_territorial_${slug}_qgis.geojson`, "application/geo+json;charset=utf-8");
  }

  // ------------------------------- 3. Gerador de Laudo Executivo A4 / PDF
  function montarHtmlLaudoExecutivo(D, autoImprimir = false) {
    const M = D.municipio || {};
    const R = D.resumo || {};
    const CEN = D.censo || null;
    const U = D.uso_solo || null;
    const T = D.terreno || null;
    const C = D.cobertura || {};
    const SIM = D.simulador?.sugestoes || { saude: [], educacao: [] };
    const setores = (D.setores?.features || []).map(f => f.properties);
    const dataHoje = new Date().toLocaleDateString("pt-BR", { day: "2-digit", month: "long", year: "numeric" });

    // Caso seja chamado a partir da tela de Relevo 3D (onde D tem grade/estatisticas em vez de setores)
    if (!setores.length && D.estatisticas) {
      const E = D.estatisticas;
      return `<!DOCTYPE html><html lang="pt-BR"><head><meta charset="utf-8"><title>Laudo Topográfico 3D — ${esc(M.nome)} (${esc(M.uf)})</title>
      <style>body{font-family:Inter,system-ui,sans-serif;max-width:860px;margin:28px auto;padding:0 24px;color:#0f172a;line-height:1.5}
      .top{display:flex;justify-content:space-between;align-items:center;border-bottom:3px solid #0284c7;padding-bottom:14px;margin-bottom:20px}
      .btn{background:#0284c7;color:#fff;border:0;border-radius:8px;padding:9px 16px;font-weight:600;cursor:pointer}
      .grid{display:grid;grid-template-columns:repeat(4,1fr);gap:10px;margin:16px 0}
      .kpi{border:1px solid #cbd5e1;border-radius:10px;padding:12px;background:#f8fafc}.kpi b{display:block;font-size:20px;color:#0369a1}.kpi span{font-size:11.5px;color:#64748b}
      @media print{.btn{display:none}}</style></head><body>
      <div class="top"><div><h1 style="margin:0;font-size:22px">Laudo Topográfico & Altimétrico 3D — ${esc(M.nome)} (${esc(M.uf)})</h1>
      <div style="font-size:12px;color:#64748b">GeoPro Inteligência Territorial · Emitido em ${esc(dataHoje)}</div></div>
      <button class="btn" onclick="window.print()">🖨️ Imprimir / Salvar PDF</button></div>
      <div class="grid">
        <div class="kpi"><b>${fmt.dec(E.min, 1)} m</b><span>Altitude Mínima</span></div>
        <div class="kpi"><b>${fmt.dec(E.max, 1)} m</b><span>Altitude Máxima</span></div>
        <div class="kpi"><b>${fmt.dec(E.amplitude, 1)} m</b><span>Amplitude Altimétrica</span></div>
        <div class="kpi"><b>${fmt.dec(E.declividade_media, 1)}°</b><span>Declividade Média (P90: ${fmt.dec(E.declividade_p90, 1)}°)</span></div>
      </div>
      <p>Área territorial avaliada: <b>${fmt.dec(M.area_km2, 2)} km²</b> · Perímetro: <b>${fmt.dec(M.perimetro_km, 2)} km</b> · Mediana altimétrica: <b>${fmt.dec(E.mediana, 1)} m</b>.</p>
      ${autoImprimir ? "<script>window.onload=()=>setTimeout(()=>window.print(),350);</script>" : ""}
      </body></html>`;
    }

    const cobPeSaude = C.modos?.caminhada?.saude || C.saude;
    const cobPeEdu = C.modos?.caminhada?.educacao || C.educacao;
    const cobAmbSaude = C.modos?.ambulancia?.saude || null;
    const cobRaioSaude = C.modos?.raio?.saude || C.saude;
    const cobRaioEdu = C.modos?.raio?.educacao || C.educacao;
    const temIso = !!C.modos?.caminhada;

    // Piramide Etaria HTML para impressao A4
    let htmlPiramide = "";
    if (CEN?.tem_demografia && CEN.faixas_piramide) {
      const pm = CEN.piramide_masc || [];
      const pf = CEN.piramide_fem || [];
      const maxV = Math.max(1, ...pm, ...pf);
      const tot = pm.reduce((a, b) => a + b, 0) + pf.reduce((a, b) => a + b, 0) || 1;
      let rows = "";
      for (let i = CEN.faixas_piramide.length - 1; i >= 0; i--) {
        const wm = ((pm[i] / maxV) * 100).toFixed(1);
        const wf = ((pf[i] / maxV) * 100).toFixed(1);
        rows += `
          <div class="pir-row">
            <span class="pir-num">${fmt.int(pm[i])}</span>
            <div class="pir-left"><i style="width:${wm}%"></i></div>
            <span class="pir-age">${esc(CEN.faixas_piramide[i])}</span>
            <div class="pir-right"><i style="width:${wf}%"></i></div>
            <span class="pir-num is-r">${fmt.int(pf[i])}</span>
          </div>`;
      }
      htmlPiramide = `
        <div class="box">
          <h3>Pirâmide Etária Municipal (Censo 2022)</h3>
          <div class="pir-wrap">${rows}</div>
          <div class="pir-foot">
            <span><b style="color:#0284c7">■ Homens:</b> ${fmt.int(pm.reduce((a, b) => a + b, 0))} (${fmt.pct(pm.reduce((a, b) => a + b, 0) / tot, 1)})</span>
            <span><b>Índice de Envelhecimento:</b> ${fmt.dec(CEN.indice_envelhecimento, 1)} idosos / 100 crianças</span>
            <span><b style="color:#db2777">■ Mulheres:</b> ${fmt.int(pf.reduce((a, b) => a + b, 0))} (${fmt.pct(pf.reduce((a, b) => a + b, 0) / tot, 1)})</span>
          </div>
        </div>`;
    }

    // Ranking de Setores Criticos em Saneamento
    let htmlSaneamento = "";
    if (CEN?.tem_saneamento && CEN.saneamento) {
      const san = CEN.saneamento;
      const pioresSan = [...setores]
        .filter(s => s.populacao >= 30 && s.indice_saneamento != null)
        .sort((a, b) => a.indice_saneamento - b.indice_saneamento)
        .slice(0, 6);

      htmlSaneamento = `
        <h2>3. Diagnóstico de Saneamento Básico e Infraestrutura Domiciliar (Censo 2022)</h2>
        <div class="kpis kpis-4">
          <div class="kpi"><b>${fmt.pct(san.pct_agua_rede, 1)}</b><span>Abastecimento por Rede Geral</span></div>
          <div class="kpi"><b>${fmt.pct(san.pct_esgoto_rede, 1)}</b><span>Esgotamento Adequado (Rede/Séptica)</span></div>
          <div class="kpi"><b>${fmt.pct(san.pct_coleta_lixo, 1)}</b><span>Coleta Regular de Resíduos</span></div>
          <div class="kpi"><b>${fmt.pct(san.indice_saneamento, 1)}</b><span>Índice Sintético de Saneamento</span></div>
        </div>
        ${pioresSan.length ? `
        <table>
          <thead>
            <tr>
              <th>Setor Prioritário (Déficit Sanitário)</th>
              <th>Situação</th>
              <th class="n">População</th>
              <th class="n">Água Rede</th>
              <th class="n">Esgoto Adeq.</th>
              <th class="n">Coleta Lixo</th>
              <th class="n">Índice Geral</th>
            </tr>
          </thead>
          <tbody>
            ${pioresSan.map(s => `
              <tr>
                <td><code>${esc(s.id)}</code></td>
                <td>${esc(s.situacao)}</td>
                <td class="n">${fmt.int(s.populacao)}</td>
                <td class="n">${fmt.pct(s.pct_agua_rede, 1)}</td>
                <td class="n">${fmt.pct(s.pct_esgoto_rede, 1)}</td>
                <td class="n">${fmt.pct(s.pct_coleta_lixo, 1)}</td>
                <td class="n"><b>${fmt.pct(s.indice_saneamento, 1)}</b></td>
              </tr>`).join("")}
          </tbody>
        </table>` : ""}`;
    }

    // Diagnostico Ambiental (Uso do Solo Satelite 10 m + APP 100 m)
    let htmlAmbiental = "";
    if (U?.resumo) {
      const ur = U.resumo;
      const app = ur.app_100m;
      htmlAmbiental = `
        <h2>4. Diagnóstico Ambiental, Uso do Solo (Satélite 10 m) e Preservação de APP Hídrica</h2>
        <div class="kpis kpis-4">
          <div class="kpi is-green"><b>${fmt.pct(ur.pct_vegetacao, 1)}</b><span>Vegetação Nativa (${fmt.dec(ur.area_vegetacao_km2, 1)} km²)</span></div>
          <div class="kpi is-amber"><b>${fmt.pct(ur.pct_agro, 1)}</b><span>Agropecuária / Lavoura (${fmt.dec(ur.area_agro_km2, 1)} km²)</span></div>
          <div class="kpi"><b>${fmt.pct(ur.pct_urbano, 1)}</b><span>Mancha Construída (${fmt.dec(ur.area_urbana_km2, 1)} km²)</span></div>
          ${app && app.area_km2 > 0
            ? `<div class="kpi ${app.pct_preservada >= 0.6 ? "is-green" : "is-amber"}"><b>${fmt.pct(app.pct_preservada, 1)}</b><span>APP Hídrica 100 m Preservada (${fmt.dec(app.area_km2, 1)} km²)</span></div>`
            : `<div class="kpi"><b>${fmt.dec(R.faixa_km2, 1)} km²</b><span>Faixa Hídrica Indicativa (100 m)</span></div>`}
        </div>
        <table>
          <thead><tr><th>Classe de Cobertura da Terra (ESA WorldCover 10 m — Sentinel-1/2)</th><th class="n">Área (km²)</th><th class="n">Participação (%)</th></tr></thead>
          <tbody>
            ${(U.classes || []).map(c => `
              <tr>
                <td><span class="dot" style="background:${esc(c.cor)}"></span>${esc(c.nome)}</td>
                <td class="n">${fmt.dec(c.area_km2, 2)} km²</td>
                <td class="n">${fmt.pct(c.fracao, 1)}</td>
              </tr>`).join("")}
          </tbody>
        </table>
        ${app && app.area_km2 > 0 ? `<p class="subnote"><b>Análise de Faixa Marginal (100 m dos cursos d'água):</b> Dos <b>${fmt.dec(app.area_km2, 2)} km²</b> inseridos na faixa de atenção hídrica, <b>${fmt.pct(app.pct_preservada, 1)}</b> mantêm cobertura vegetal nativa/aquática preservada e <b>${fmt.pct(app.pct_antropizada, 1)}</b> apresentam uso antrópico (pastagem, lavoura ou urbanização), demandando atenção para recuperação ciliar e drenagem.</p>` : ""}`;
    }

    // Plano de Expansao Sugerido pela IA (MCLP: 3 Novas UBS + 3 Novas Escolas)
    const listaSugSaude = SIM.saude || [];
    const listaSugEdu = SIM.educacao || [];
    let htmlPlanoExpansao = "";
    if (listaSugSaude.length || listaSugEdu.length) {
      const renderTabelaSug = (titulo, lista, rotuloAlvo) => !lista.length ? "" : `
        <h3 style="margin:14px 0 6px;font-size:14px;color:#0f172a">${esc(titulo)}</h3>
        <table>
          <thead>
            <tr>
              <th>Prioridade</th>
              <th>Unidade Proposta</th>
              <th>Setor Sede</th>
              <th>Coordenadas (WGS84)</th>
              <th class="n">Novos Atendidos</th>
              <th class="n">${esc(rotuloAlvo)}</th>
              <th class="n">Cobertura Acum.</th>
            </tr>
          </thead>
          <tbody>
            ${lista.map(s => `
              <tr>
                <td><b>#${s.ordem}</b></td>
                <td>${esc(s.rotulo)}</td>
                <td><code>${esc(s.setor_id)}</code></td>
                <td><code>${Number(s.lat).toFixed(5)}, ${Number(s.lon).toFixed(5)}</code></td>
                <td class="n"><b>+${fmt.int(s.ganho_populacao)} hab</b></td>
                <td class="n">+${fmt.int(s.ganho_publico_alvo)}</td>
                <td class="n">${fmt.pct(s.cobertura_acumulada_pct, 1)}</td>
              </tr>`).join("")}
          </tbody>
        </table>`;

      htmlPlanoExpansao = `
        <h2>5. Plano Diretor de Expansão Recomendado por Otimização Espacial (MCLP + Isócronas)</h2>
        <p class="subnote">Alocação ótima calculada pelo algoritmo <i>Maximal Covering Location Problem</i> sobre a malha viária real (isócrona de 15 minutos a pé com efeito topográfico de Tobler), ponderando setores com maior déficit de <b>idosos (60+ anos)</b> para Saúde e <b>crianças/adolescentes (0–14 anos)</b> para Educação.</p>
        ${renderTabelaSug("5.1. Implantação Recomendada — Novas Unidades Básicas de Saúde (UBS)", listaSugSaude, "Idosos 60+ Benef.")}
        ${renderTabelaSug("5.2. Implantação Recomendada — Novas Escolas / Creches Municipais", listaSugEdu, "Crianças 0–14 Benef.")}`;
    }

    // Setores mais deficitarios em acesso a servicos (15 min a pe)
    const setoresDeficit = [...setores]
      .map(s => {
        const cs = s.cob_saude_caminhada ?? s.cob_saude ?? 0;
        const ce = s.cob_educacao_caminhada ?? s.cob_educacao ?? 0;
        const deficitPop = s.populacao * (2 - cs - ce) * 0.5;
        return { s, cs, ce, deficitPop };
      })
      .sort((a, b) => b.deficitPop - a.deficitPop)
      .slice(0, 8);

    // Relevo EMBRAPA
    let htmlRelevo = "";
    if (T?.estatisticas) {
      const te = T.estatisticas;
      htmlRelevo = `
        <h2>6. Caracterização Geomorfológica e Classes de Declividade (EMBRAPA / Copernicus 30 m)</h2>
        <p class="subnote">Altitude municipal variando entre <b>${fmt.dec(te.alt_min, 1)} m</b> e <b>${fmt.dec(te.alt_max, 1)} m</b> (média de <b>${fmt.dec(te.alt_media, 1)} m</b>) e declividade média de <b>${fmt.dec(te.decl_media, 1)}%</b>.</p>
        <table>
          <thead><tr><th>Classe de Relevo (Padrão EMBRAPA)</th><th class="n">Proporção Territorial</th></tr></thead>
          <tbody>
            ${(T.classes_declividade || []).filter(c => c.fracao > 0.0005).map(c => `
              <tr>
                <td><span class="dot" style="background:${esc(c.cor)}"></span>${esc(c.nome)}${c.ate ? ` (até ${c.ate}%)` : " (> 75%)"}</td>
                <td class="n">${fmt.pct(c.fracao, 2)}</td>
              </tr>`).join("")}
          </tbody>
        </table>`;
    }

    return `<!DOCTYPE html>
<html lang="pt-BR">
<head>
  <meta charset="utf-8">
  <title>Laudo Executivo Territorial — ${esc(M.nome)} (${esc(M.uf)}) | GeoPro</title>
  <style>
    @page { size: A4 portrait; margin: 14mm 14mm 16mm 14mm; }
    * { box-sizing: border-box; }
    body {
      font-family: "Inter", -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
      color: #0f172a;
      background: #e2e8f0;
      margin: 0;
      padding: 24px 12px;
      line-height: 1.45;
      -webkit-print-color-adjust: exact;
      print-color-adjust: exact;
    }
    .folha {
      max-width: 210mm;
      margin: 0 auto;
      background: #ffffff;
      padding: 26px 32px 34px;
      border-radius: 12px;
      box-shadow: 0 12px 36px rgba(15, 23, 42, 0.14);
    }
    .barra-acoes {
      max-width: 210mm;
      margin: 0 auto 14px;
      display: flex;
      justify-content: space-between;
      align-items: center;
      gap: 10px;
    }
    .btn {
      border: 0;
      border-radius: 8px;
      padding: 9px 16px;
      font: 600 13px/1 inherit;
      cursor: pointer;
      background: #0f766e;
      color: #fff;
      box-shadow: 0 4px 12px rgba(15, 118, 110, 0.25);
    }
    .btn:hover { background: #115e59; }
    .btn-sec { background: #fff; color: #0f172a; border: 1px solid #cbd5e1; box-shadow: none; }
    .cabecalho {
      display: flex;
      justify-content: space-between;
      align-items: flex-start;
      gap: 16px;
      border-bottom: 3px solid #0f766e;
      padding-bottom: 14px;
      margin-bottom: 18px;
    }
    .selo-topo {
      font-size: 10.5px;
      font-weight: 700;
      text-transform: uppercase;
      letter-spacing: 0.08em;
      color: #0f766e;
      margin-bottom: 4px;
    }
    h1 { margin: 0; font-size: 22px; letter-spacing: -0.01em; color: #0f172a; }
    .meta-topo { font-size: 12px; color: #475569; margin-top: 3px; }
    .ficha-ibge {
      text-align: right;
      font-size: 11.5px;
      color: #475569;
      background: #f8fafc;
      border: 1px solid #e2e8f0;
      padding: 8px 12px;
      border-radius: 8px;
      white-space: nowrap;
    }
    .ficha-ibge b { display: block; font-size: 14px; color: #0f172a; }
    h2 {
      font-size: 15px;
      margin: 22px 0 10px;
      padding-left: 9px;
      border-left: 4px solid #0f766e;
      color: #0f172a;
      page-break-after: avoid;
    }
    .kpis { display: grid; grid-template-columns: repeat(4, 1fr); gap: 9px; margin: 10px 0 14px; }
    .kpi {
      border: 1px solid #e2e8f0;
      border-radius: 9px;
      padding: 10px 11px;
      background: #f8fafc;
      page-break-inside: avoid;
    }
    .kpi b { display: block; font-size: 18px; color: #0f766e; font-variant-numeric: tabular-nums; }
    .kpi.is-green b { color: #15803d; }
    .kpi.is-amber b { color: #b45309; }
    .kpi span { font-size: 11px; color: #64748b; display: block; margin-top: 2px; }
    .duas-col { display: grid; grid-template-columns: 1.05fr 1fr; gap: 14px; align-items: start; }
    .box { border: 1px solid #e2e8f0; border-radius: 9px; padding: 11px 12px; background: #fcfcfd; page-break-inside: avoid; }
    .box h3 { margin: 0 0 8px; font-size: 12.5px; color: #0f172a; }
    table { width: 100%; border-collapse: collapse; font-size: 11.5px; margin-top: 6px; }
    th, td { padding: 6px 8px; border-bottom: 1px solid #e2e8f0; text-align: left; }
    th { background: #f1f5f9; font-weight: 600; color: #334155; }
    .n { text-align: right; font-variant-numeric: tabular-nums; }
    code { font-family: Consolas, monospace; font-size: 11px; background: #f1f5f9; padding: 1px 4px; border-radius: 4px; }
    .dot { display: inline-block; width: 9px; height: 9px; border-radius: 2px; margin-right: 6px; vertical-align: middle; }
    .subnote { font-size: 11.5px; color: #475569; margin: 6px 0 10px; }
    .pir-wrap { display: flex; flex-direction: column; gap: 3px; }
    .pir-row { display: grid; grid-template-columns: 36px 1fr 40px 1fr 36px; align-items: center; gap: 5px; font-size: 10px; }
    .pir-age { text-align: center; font-weight: 600; color: #475569; }
    .pir-num { text-align: right; color: #64748b; font-variant-numeric: tabular-nums; }
    .pir-num.is-r { text-align: left; }
    .pir-left, .pir-right { height: 8px; background: #f1f5f9; border-radius: 2px; display: flex; }
    .pir-left { justify-content: flex-end; }
    .pir-left i { display: block; height: 100%; background: #0284c7; border-radius: 2px; }
    .pir-right i { display: block; height: 100%; background: #db2777; border-radius: 2px; }
    .pir-foot { display: flex; justify-content: space-between; font-size: 10px; color: #475569; margin-top: 7px; padding-top: 6px; border-top: 1px solid #e2e8f0; }
    .rodape-nota {
      margin-top: 22px;
      padding: 10px 12px;
      border-radius: 8px;
      background: #f8fafc;
      border: 1px solid #cbd5e1;
      font-size: 10.5px;
      color: #475569;
      page-break-inside: avoid;
    }
    @media print {
      body { background: #fff; padding: 0; }
      .folha { box-shadow: none; border-radius: 0; padding: 0; max-width: none; }
      .barra-acoes { display: none !important; }
    }
  </style>
</head>
<body>
  <div class="barra-acoes">
    <span style="font-size:12.5px;color:#334155;font-weight:600;">📄 GeoPro — Visualização de Laudo Executivo Municipal (Formato A4)</span>
    <div style="display:flex;gap:8px;">
      <button class="btn btn-sec" onclick="window.close()">Fechar aba</button>
      <button class="btn" onclick="window.print()">🖨️ Imprimir / Salvar como PDF</button>
    </div>
  </div>

  <article class="folha">
    <header class="cabecalho">
      <div>
        <div class="selo-topo">GeoPro · Laudo Técnico de Inteligência Territorial</div>
        <h1>${esc(M.nome)} — ${esc(M.estado)} (${esc(M.uf)})</h1>
        <div class="meta-topo">Diagnóstico Demográfico, Viário, Sanitário, Ambiental e Plano Ótimo de Expansão · Emitido em ${esc(dataHoje)}</div>
      </div>
      <div class="ficha-ibge">
        <span>Código Municipal IBGE</span>
        <b>${esc(M.codigo)}</b>
        <span>${fmt.dec(M.area_km2, 2)} km² · ${fmt.int(R.setores)} setores</span>
      </div>
    </header>

    <div class="kpis">
      <div class="kpi"><b>${fmt.int(R.populacao)}</b><span>População Residente (Censo 2022)</span></div>
      <div class="kpi"><b>${fmt.int(R.domicilios)}</b><span>Domicílios (${fmt.dec(R.populacao / (R.domicilios || 1), 2)} mor./dom.)</span></div>
      <div class="kpi"><b>${fmt.dec(R.populacao / (M.area_km2 || 1), 1)}</b><span>Densidade (hab/km²) · ${fmt.pct(R.pop_urbana / (R.populacao || 1), 1)} urb.</span></div>
      <div class="kpi"><b>${fmt.dec(R.malha_viaria_km || R.vias_km, 1)} km</b><span>Malha Viária Mapeada · ${fmt.dec(R.hidro_km, 1)} km rios</span></div>
    </div>

    <h2>1. Síntese Demográfica e Estrutura Etária (IBGE Censo 2022)</h2>
    <div class="${htmlPiramide ? "duas-col" : ""}">
      <div class="box">
        <h3>Distribuição Territorial e Grupos Etários Prioritários</h3>
        <table>
          <thead><tr><th>Indicador Demográfico</th><th class="n">Total</th><th class="n">Participação</th></tr></thead>
          <tbody>
            <tr><td>População em Setores Urbanos (${fmt.int(R.urbanos)} setores)</td><td class="n">${fmt.int(R.pop_urbana)} hab</td><td class="n">${fmt.pct(R.pop_urbana / (R.populacao || 1), 1)}</td></tr>
            <tr><td>População em Setores Rurais (${fmt.int(R.rurais)} setores)</td><td class="n">${fmt.int(R.populacao - R.pop_urbana)} hab</td><td class="n">${fmt.pct((R.populacao - R.pop_urbana) / (R.populacao || 1), 1)}</td></tr>
            ${CEN?.tem_demografia ? `
              <tr><td><b>Crianças e Adolescentes (0 a 14 anos)</b> — demanda escolar/creche</td><td class="n">${fmt.int(CEN.criancas_0_14)} hab</td><td class="n"><b>${fmt.pct(CEN.pct_criancas, 1)}</b></td></tr>
              <tr><td>Jovens e Adultos (15 a 59 anos)</td><td class="n">${fmt.int((CEN.jovens_15_29 || 0) + (CEN.adultos_30_59 || 0))} hab</td><td class="n">${fmt.pct(Math.max(0, 1 - (CEN.pct_criancas || 0) - (CEN.pct_idosos || 0)), 1)}</td></tr>
              <tr><td><b>População Idosa (60 anos ou mais)</b> — atenção primária / UBS</td><td class="n">${fmt.int(CEN.idosos_60_mais)} hab</td><td class="n"><b>${fmt.pct(CEN.pct_idosos, 1)}</b></td></tr>
              <tr><td>Crianças (0–14) a mais de 15 min a pé de escola pública</td><td class="n">${fmt.int(CEN.criancas_fora_15min_escola)} hab</td><td class="n">${fmt.pct((CEN.criancas_fora_15min_escola || 0) / (CEN.criancas_0_14 || 1), 1)}</td></tr>
              <tr><td>Idosos (60+) a mais de 15 min a pé de unidade de saúde</td><td class="n">${fmt.int(CEN.idosos_fora_15min_saude)} hab</td><td class="n">${fmt.pct((CEN.idosos_fora_15min_saude || 0) / (CEN.idosos_60_mais || 1), 1)}</td></tr>
            ` : ""}
          </tbody>
        </table>
      </div>
      ${htmlPiramide}
    </div>

    <h2>2. Acessibilidade Real pela Malha Viária (Isócronas) vs. Raio Linear</h2>
    <table>
      <thead>
        <tr>
          <th>Serviço Essencial</th>
          <th class="n">Unidades</th>
          ${temIso ? `<th class="n">Isócrona 15 min a pé (Tobler)</th>` : ""}
          ${cobAmbSaude ? `<th class="n">Resposta 10 min Veículo/Amb.</th>` : ""}
          <th class="n">Raio Linear (1,5 km)</th>
          <th class="n">Setores Críticos (15 min)</th>
        </tr>
      </thead>
      <tbody>
        <tr>
          <td><b>Saúde (${M.uf === "GO" ? "CNES / SES-GO" : "Rede de Saúde"})</b></td>
          <td class="n">${fmt.int((D.pontos || []).filter(p => p.cat === "saude").length)}</td>
          ${temIso ? `<td class="n"><b>${fmt.pct(cobPeSaude.populacao, 1)}</b> (${fmt.dec(cobPeSaude.area_km2, 1)} km²)</td>` : ""}
          ${cobAmbSaude ? `<td class="n">${fmt.pct(cobAmbSaude.populacao, 1)}</td>` : ""}
          <td class="n">${fmt.pct(cobRaioSaude.populacao, 1)}</td>
          <td class="n">${fmt.int(cobPeSaude.classes?.critico || 0)} de ${fmt.int(R.setores)}</td>
        </tr>
        <tr>
          <td><b>Educação (Escolas & Creches)</b></td>
          <td class="n">${fmt.int((D.pontos || []).filter(p => p.cat === "educacao").length)}</td>
          ${temIso ? `<td class="n"><b>${fmt.pct(cobPeEdu.populacao, 1)}</b> (${fmt.dec(cobPeEdu.area_km2, 1)} km²)</td>` : ""}
          ${cobAmbSaude ? `<td class="n">${fmt.pct(C.modos?.ambulancia?.educacao?.populacao || 0, 1)}</td>` : ""}
          <td class="n">${fmt.pct(cobRaioEdu.populacao, 1)}</td>
          <td class="n">${fmt.int(cobPeEdu.classes?.critico || 0)} de ${fmt.int(R.setores)}</td>
        </tr>
      </tbody>
    </table>

    ${setoresDeficit.length ? `
    <h3 style="margin:12px 0 6px;font-size:13px;color:#334155">Setores com Maior População Descoberta (Caminhada Real &le; 15 min)</h3>
    <table>
      <thead>
        <tr>
          <th>Código do Setor</th>
          <th>Situação</th>
          <th class="n">População</th>
          <th class="n">Crianças 0–14</th>
          <th class="n">Idosos 60+</th>
          <th class="n">Cob. Saúde (15 min)</th>
          <th class="n">Cob. Educação (15 min)</th>
        </tr>
      </thead>
      <tbody>
        ${setoresDeficit.map(({ s, cs, ce }) => `
          <tr>
            <td><code>${esc(s.id)}</code></td>
            <td>${esc(s.situacao)}</td>
            <td class="n">${fmt.int(s.populacao)}</td>
            <td class="n">${fmt.int(s.criancas_0_14 || 0)}</td>
            <td class="n">${fmt.int(s.idosos_60_mais || 0)}</td>
            <td class="n">${fmt.pct(cs, 0)}</td>
            <td class="n">${fmt.pct(ce, 0)}</td>
          </tr>`).join("")}
      </tbody>
    </table>` : ""}

    ${htmlSaneamento}
    ${htmlAmbiental}
    ${htmlPlanoExpansao}
    ${htmlRelevo}

    <footer class="rodape-nota">
      <b>Fontes e Metodologia Científica:</b> ${(D.fontes || []).map(esc).join(" · ")} · Projeção métrica Transversa de Mercator SIRGAS 2000 / UTM.
      As isócronas pedonais aplicam a função de caminhada de Tobler (1993) ponderada pela declividade extraída do Modelo Digital de Superfície Copernicus GLO-30 (com filtragem morfológica de dossel).
      A faixa hídrica de 100 m e a classificação Sentinel 10 m constituem instrumentos de triagem territorial e planejamento estratégico, não substituindo levantamentos topográficos cadastrais ou licenciamentos ambientais in loco.
    </footer>
  </article>
  ${autoImprimir ? "<script>window.onload = () => setTimeout(() => window.print(), 400);</script>" : ""}
</body>
</html>`;
  }

  function abrirLaudoExecutivo(D, autoImprimir = false) {
    const html = montarHtmlLaudoExecutivo(D, autoImprimir);
    const blob = new Blob([html], { type: "text/html;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const win = window.open(url, "_blank");
    if (!win) {
      // Fallback caso bloqueador de pop-ups esteja ativo: baixa o arquivo .html direto
      const slug = slugArquivo(D.municipio?.nome);
      baixarBlob(html, `laudo_executivo_${slug}.html`, "text/html;charset=utf-8");
    }
  }

  /** Liga automaticamente os botoes `[data-exportar-relatorio]` e `[data-exportar-botao]` no cabecalho. */
  function iniciar(D, obterPropostasSimuladas = () => []) {
    const btnLaudo = document.querySelector("[data-exportar-relatorio]");
    const btnMenu = document.querySelector("[data-exportar-botao]");
    const menu = document.querySelector("[data-exportar-menu]");

    btnLaudo?.addEventListener("click", () => abrirLaudoExecutivo(D, false));

    if (btnMenu && menu) {
      const definirAberto = aberto => {
        menu.hidden = !aberto;
        btnMenu.classList.toggle("is-open", aberto);
        btnMenu.setAttribute("aria-expanded", String(aberto));
      };

      btnMenu.addEventListener("click", e => {
        e.stopPropagation();
        definirAberto(menu.hidden);
      });

      document.addEventListener("click", e => {
        if (!menu.hidden && !menu.contains(e.target) && !btnMenu.contains(e.target)) {
          definirAberto(false);
        }
      });

      menu.addEventListener("click", e => {
        const item = e.target.closest("[data-export-acao]");
        if (!item) return;
        const acao = item.dataset.exportAcao;
        const extras = obterPropostasSimuladas() || [];
        definirAberto(false);

        if (acao === "laudo-ver") abrirLaudoExecutivo(D, false);
        else if (acao === "laudo-pdf") abrirLaudoExecutivo(D, true);
        else if (acao === "csv-setores") exportarCsvSetores(D);
        else if (acao === "csv-equipamentos") exportarCsvEquipamentos(D, extras);
        else if (acao === "geojson-setores") exportarGeoJsonSetores(D);
        else if (acao === "geojson-equipamentos") exportarGeoJsonEquipamentos(D, extras);
        else if (acao === "geojson-pacote") exportarGeoJsonPacote(D);
      });
    }
  }

  // Auto-inicializa em qualquer pagina que inclua o componente `exportar` e `window.GEOPRO_DADOS`
  let provedorExtras = () => [];
  document.addEventListener("DOMContentLoaded", () => {
    if (window.GEOPRO_DADOS) iniciar(window.GEOPRO_DADOS, () => provedorExtras());
  });

  return {
    registrarExtrasSimulados(fn) { provedorExtras = fn; },
    abrirLaudoExecutivo,
    exportarCsvSetores,
    exportarCsvEquipamentos,
    exportarGeoJsonSetores,
    exportarGeoJsonEquipamentos,
    exportarGeoJsonPacote
  };
})();
