# Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
# SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

# Abyssal's own strings shown inside the game window (pt-BR).

# review
menu-version = Abyssal { $version } (jogo { $game })
# review
menu-disclaimer = Abyssal é uma reimplementação não oficial do motor do jogo. É necessária a sua própria cópia do jogo original.
# review
menu-not-implemented = Ainda não implementado
# review
settings-remote-content = Carregar notícias do site do jogo
# review
settings-remote-content-tooltip = Mostra a coluna de notícias no menu principal e usa a lista de servidores de spam do site do jogo. Desativado por padrão: o Abyssal não acessa nenhum servidor sem sua permissão.
# review
settings-use-steam = Usar a Steam
# review
settings-use-steam-tooltip = Necessário para as conquistas, os servidores públicos, os amigos e os servidores de outros jogadores. Enquanto a Steam está aberta, ela mostra que você está jogando e conta o tempo. Desativado, o Abyssal não carrega a Steam e você entra nos servidores pelo endereço.
# review
settings-achievements = Conquistas da Steam
# review
settings-achievements-tooltip = O Abyssal informa à Steam suas conquistas e números como os quilômetros percorridos. Para isso, a Steam é iniciada junto com o jogo. Desativado, a Steam não fica sabendo de nada e só é iniciada quando você abre as telas de multijogador. Depois de usar trapaças, não há conquistas até você reiniciar o jogo.
# review
steam-off-by-setting = A Steam está desativada nas configurações: sem servidores públicos nem amigos. Você pode entrar pelo endereço.
# review
steam-off-no-library = Esta cópia do jogo não tem biblioteca da Steam para este sistema: sem servidores públicos nem amigos. Você pode entrar pelo endereço.
# review
steam-off-failed = Não foi possível iniciar a Steam: sem servidores públicos nem amigos. Você pode entrar pelo endereço.
# review
steam-off-logged-off = Você não está conectado à Steam: sem servidores públicos nem amigos. Você pode entrar pelo endereço.
# review
settings-recommended = { $name } (recomendado)
# review
settings-texture-compression-tooltip = As texturas passam a ocupar cerca de um quarto da memória de vídeo, sem diferença visível. As cópias comprimidas são criadas em segundo plano: a economia aparece a partir do próximo início.

# review
support-title = Apoie o autor (USDT)
# review
support-copy = Clique para copiar o endereço
# review
support-warning = Envie apenas USDT e somente pela rede indicada ao lado do endereço. Outras moedas ou redes serão perdidas.

# review
mods-folder-readonly = O Abyssal não altera a pasta do jogo. Faça isso no jogo original ou no seu gerenciador de arquivos.
# review
mods-code-not-supported = Este mod contém código C#. O Abyssal ainda não o executa: apenas os arquivos de conteúdo são carregados.
# review
mods-code-off = Este mod contém scripts Lua que não são executados. É possível ativá-los no launcher, em Mods.
# review
mods-code-on = Os scripts Lua deste mod estão em execução.

# review
view-biome-unknown = Bioma desconhecido "{ $biome }". Identificadores de geração de nível válidos: { $valid }

# review
circuitbox-filter = Filtro

# review
pause-menu-quit-game = Sair do jogo
# review
pause-menu-quit-game-verification = Sair do jogo? O progresso não salvo será perdido.
# review
round-start-failed =
    Não foi possível iniciar a rodada:
    { $error }

    Seus jogos salvos não foram alterados.

# Notice of an outpost NPC whose window does not exist yet (mods only)
# (npc-interactions.md §4.2).
# review
npc-service-map = O mapa da campanha ainda não foi implementado no Abyssal.

# Read-outs on the campaign map. The original shows these English words in every language: do not translate.
map-flux = JOVIAN FLUX
map-latitude = LAT
map-longitude = LON

# review
gfx-anti-aliasing = Suavização de bordas
# review
gfx-anti-aliasing-tooltip = Suaviza as bordas serrilhadas de paredes, objetos girados e sombras. O texto e a interface continuam nítidos. Não faz parte do jogo original.
# review
gfx-anti-aliasing-off = Desligada
# review
gfx-anti-aliasing-fxaa = FXAA (rápida)
# review
gfx-anti-aliasing-smaa = SMAA (melhor)
# review
gfx-world-resolution = Resolução do mundo
# review
gfx-world-resolution-tooltip = Desenha o mundo maior que a janela e o reduz: a imagem mais limpa, mas até quatro vezes mais trabalho para a placa de vídeo. Não faz parte do jogo original.
# review
gfx-world-resolution-window = Como a janela
# review
gfx-mipmaps = Mipmaps
# review
gfx-mipmaps-tooltip = Acalma a cintilação de pequenos detalhes com a câmera distante. Usa um terço a mais de memória de vídeo. Não faz parte do jogo original.

# review
server-start-failed = Não foi possível iniciar o servidor: { $error }

# review
net-mods-code-note = O código dos mods (C#, Lua, WebAssembly) não é instalado nem executado.
# review
net-mods-code-found = Estes mods contêm código que não será executado, por isso seu jogo pode ser diferente do jogo do servidor: { $mods }
# review
net-mods-other-game = Os arquivos do jogo no servidor não são iguais aos seus. Os dois precisam da mesma versão do jogo.
# review
net-mods-failed = Não foi possível baixar o mod "{ $mod }". { $reason }
# review
net-mods-error-disk = Não foi possível ler ou gravar os arquivos dele.
# review
net-mods-error-large = Ele é grande demais.
# review
net-mods-error-broken = O que o servidor enviou está danificado ou não é permitido.
# review
net-mods-error-manifest = Ele não pode ser carregado.
# review
net-mods-error-plugin = Ele contém um plugin, que um servidor não pode enviar.
# review
net-mods-error-hash = O que o servidor enviou não é o mod que ele usa.
# review
net-mods-content-failed = Não foi possível carregar o jogo com os mods do servidor: { $reason }

# review
server-settings-without-effect = * Ainda não tem efeito nos servidores do Abyssal.

# The Workshop in the Mods tab.
# review
workshop-needs-steam = A lista de mods populares vem da Steam. Abra a Steam e entre na sua conta para vê-la.
# review
workshop-nothing-found = Nenhum mod corresponde a estas palavras.
