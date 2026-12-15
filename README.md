# Mapa 3D de Neropolis

Visualizacao tridimensional do relevo de Neropolis (GO), com limite municipal,
altitude e localizacao da Prefeitura Municipal.

## Abrir o mapa

Abra `dados/neropolis/mapa_3d_neropolis_sem_vegetacao.html` no navegador.

O painel territorial com populacao, saude, educacao, hidrografia, vias e
equipamentos publicos fica em `dados/neropolis/painel_territorial_neropolis.html`.

No PowerShell:

```powershell
Start-Process .\dados\neropolis\mapa_3d_neropolis_sem_vegetacao.html
Start-Process .\dados\neropolis\painel_territorial_neropolis.html
```

## Recriar os dados e o mapa

```powershell
python -m pip install -r requirements.txt
python carregar_neropolis.py
python gerar_relevo_3d_neropolis.py
python gerar_painel_territorial.py
```

O modelo de elevacao Copernicus GLO-30 e baixado automaticamente na primeira
execucao e nao e incluido no Git por ser um arquivo grande.
