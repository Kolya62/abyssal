# Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
# SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

# Abyssal's own debug console lines (pt-BR): docs/specs/debug-console.md §11.1.
# The original prints hard-coded English here; these are Abyssal's own words.

# review
console-no-tokens = Não há nada para executar em "{ $line }".
# review
console-unknown-command = Comando desconhecido "{ $name }". Digite help para ver a lista.
# review
console-help-unknown = Não existe o comando "{ $name }".
# review
console-cheat-required = "{ $command }" é um comando de trapaça. Ative as trapaças primeiro com enablecheats.
# review
console-cheat-achievements = Ativar trapaças desativa as conquistas até reiniciar o jogo.
# review
console-cheats-enabled = Comandos de trapaça ativados.
# review
console-achievements-off = As conquistas estão desativadas pelo resto desta sessão.
# review
console-not-permitted = Você não tem permissão para usar "{ $name }".
# review
console-sent-to-server = Enviado ao servidor: { $line }
# review
console-warning = Aviso: { $text }
# review
console-inner-exception = Causa: { $text }
# review
console-no-matching-character = Nenhum personagem corresponde.
# review
console-several-characters = Vários personagens correspondem. Adicione um índice de 0 a { $max } para escolher.
# review
console-character-index-range = Índice fora do intervalo. Use de 0 a { $max }.
# review
console-character-you = { $name } (você)
# review
console-no-controlled-character = Você não está controlando nenhum personagem.
# review
console-give-no-item = Informe o item a dar.
# review
console-item-not-found = Não existe o item "{ $item }".
# review
console-item-did-you-mean = Talvez "{ $name }"?
# review
console-item-quote-hint = Coloque nomes com espaços entre aspas: spawnitem "{ $name }"
# review
console-item-spawn-failed = Falha ao criar o item (argumentos: { $args }).
# review
console-spawn-bad-team = "{ $value }" não é uma equipe.
# review
console-spawn-bad-crew-flag = Não foi possível ler "{ $value }" como "adicionar à tripulação"; usando { $default }.
# review
console-teleport-not-in-round = O teleporte só funciona durante uma rodada.
# review
console-teleport-unknown-location = Destino de teleporte desconhecido "{ $location }".
# review
console-teleport-no-character = Nada para teleportar; verifique os argumentos.
# review
console-godmode-on = Modo deus ativado para { $name }
# review
console-godmode-off = Modo deus desativado para { $name }
# review
console-affliction-no-strength = Informe a intensidade da aflição.
# review
console-affliction-unknown = Aflição desconhecida "{ $name }".
# review
console-affliction-bad-strength = "{ $value }" não é uma intensidade válida.
# review
console-healed = { $name }: dano e aflições comuns removidos
# review
console-healed-all = { $name }: todas as aflições removidas
# review
console-killed = { $name }: morto
# review
console-freecam-on = Câmera livre ativada
# review
console-freecam-off = Câmera livre desativada
# review
console-freecam-lost-character = Não é possível voltar ao personagem anterior: ele morreu ou sumiu.
# review
console-pause-state = { $paused ->
    [true] Jogo pausado
   *[false] Jogo retomado
}
# review
console-pause-multiplayer = Não é possível pausar no multijogador.
# review
console-toggle = { $feature }: { $on ->
    [true] ligado
   *[false] desligado
}
# review
console-bind-missing = Informe uma tecla e um comando.
# review
console-bind-bad-key = "{ $key }" não é uma tecla nem um botão do mouse.
# review
console-bind-done = { $key } agora executa "{ $command }".
# review
console-bind-duplicate = { $key } já executa "{ $existing }"; ao pressionar, ambos serão executados.
# review
console-unbind-missing = Informe a tecla a liberar.
# review
console-unbind-done = Atalho removido.
# review
console-savebinds-question = Salvar atalhos pode dificultar o controle do jogo. Salvar { $count } atalho(s)? Y/N
# review
console-savebinds-aborted = Atalhos não salvos.
# review
console-prefab-entry = - { $name } ({ $tags }), ligações: { $links }
# review
console-savebinds-done = Atalhos salvos.
# review
console-savebinds-failed = Não foi possível salvar os atalhos: { $error }
# review
console-dump-failed = Não foi possível gravar { $path }: { $error }
# review
console-log-folder-failed = Não foi possível criar a pasta do registro do console { $path }: { $error }
# review
console-log-write-failed = Não foi possível gravar o registro do console { $path }: { $error }
# review
console-not-available = "{ $command }" ainda não está disponível no Abyssal.
# review
console-needs-round = "{ $command }" só funciona durante uma rodada.
# review
console-no-tasks = Nenhuma tarefa em segundo plano.
# review
console-no-debug-overlay = O Abyssal ainda não desenha esta visão de depuração.
# review
console-objective-usage = Uso: objective add|complete|fail|remove <id> [id pai]
# review
console-no-main-menu = A visão do submarino não tem menu principal para voltar.
# review
console-kit-missing = Informe um kit: k, m, y, u, f9, f10 ou f11.
# review
console-spawn-failed = Não foi possível criar "{ $name }": { $error }
# review
console-spawn-at-cursor = Ainda não há pontos de surgimento: criado no cursor.
# review
console-clipboard-failed = Não foi possível usar a área de transferência: { $error }
# review
console-overlay-fps = FPS: { $fps }
# review
console-overlay-physics = Física: { $rate }
# review
console-debug-wall-damage = Dano: { $percent }%
# review
console-overlay-frame = Quadro: { $avg } ms (máx. { $max } ms)
# review
console-feature-los = Linha de visão
# review
console-feature-lighting = Iluminação
# review
console-feature-debugdraw = Desenho de depuração
# review
console-feature-debugdrawlos = Depuração da linha de visão
# review
console-feature-debugwiring = Depuração da fiação
# review
console-feature-devmode = Modo desenvolvedor
# review
console-feature-debugdrawlocalization = Depuração de chaves de texto
# review
console-feature-fpscounter = Contador de FPS
# review
console-feature-showperf = Estatísticas de desempenho
# review
console-feature-hudlayoutdebugdraw = Depuração do layout do HUD
# review
console-feature-interactdebugdraw = Depuração de interação
# review
console-feature-hud = HUD
# review
console-feature-editwater = Edição de água
# review
console-feature-editfire = Colocação de fogo
# review
console-feature-verboselogging = Registro detalhado
# review
console-feature-godmode-mainsub = Modo deus do submarino principal
# review
console-crewai-enabled = IA da tripulação ativada
# review
console-crewai-disabled = IA da tripulação desativada
# review
console-enemyai-enabled = IA dos monstros ativada
# review
console-enemyai-disabled = IA dos monstros desativada
# review
console-monster-restrictions = Restrições de alvo dos monstros: { $set }
# review
console-monster-restrictions-bad = "{ $value }" não é uma restrição de alvo (use None, PlayerCharacters, PlayerSubmarines separadas por vírgulas).

# Video playback (docs/specs/video-playback.md §11.2).
video-open-failed = Não foi possível reproduzir o vídeo { $path }: { $reason }
video-intro-failed = Falha ao reproduzir o vídeo de introdução { $path }; os vídeos de introdução ficam desativados nesta sessão.
video-dlc-ending-failed = Não foi possível carregar o vídeo final de Home & Harbor { $path }.
video-not-found = Nenhum vídeo encontrado em: { $path }
video-decode-error = Vídeo { $path }: não foi possível decodificar o quadro { $frame }; aguardando o próximo quadro-chave.
video-reason-not-found = arquivo não encontrado
video-reason-container = não é um arquivo WebM/Matroska
video-reason-no-video = nenhuma faixa de vídeo
video-reason-codec = codec de vídeo não suportado { $codec }
video-reason-file-too-large = arquivo grande demais
video-reason-picture-too-large = imagem grande demais

# Ballast flora (docs/specs/ballast-flora.md §3.4).
# review
console-ballastflora-infected = Bomba { $pump } infectada com { $prefab } no compartimento { $hull }.
# review
console-ballastflora-no-pump = Nenhuma bomba de lastro sem flora de lastro para infectar.
# review
console-ballastflora-unknown = Não existe flora de lastro "{ $name }".
# review
console-ballastflora-growthwarp = Crescimento acelerado da flora de lastro: os próximos { $amount } ramos crescem em ticks consecutivos.
# review
console-ballastflora-usage = Uso: ballastflora infect [identificador] | ballastflora growthwarp [quantidade]

# Talents and experience (docs/specs/talents/06-ui.md §7).
# review
console-talent-unknown = Talento "{ $name }" não encontrado.
# review
console-talent-given = { $name } agora tem o talento "{ $talent }".
# review
console-talent-job-unknown = Profissão "{ $name }" não encontrada.
# review
console-talent-no-tree = A profissão "{ $name }" não tem talentos.
# review
console-experience-missing = Informe uma quantidade de experiência.
# review
console-experience-no-info = Este personagem não pode ganhar experiência.
# review
console-experience-bad = "{ $value }" não é um número inteiro.
# review
console-experience-given = { $name }: { $amount } de experiência adicionada
# review
console-garden-number = Informe um número.
# review
console-garden-delay = As plantas tentam crescer a cada { $value } s.
# review
console-garden-speed = As plantas crescem { $value } vezes mais rápido.
# review
console-garden-health = Saúde de { $count } plantas definida em { $value } %.
# review
console-tainted-no-gene = Não há material genético sob o cursor.
# review
console-tainted-on = O material genético agora está contaminado.
# review
console-tainted-off = O material genético agora está limpo.
# review
console-campaign-teleport-on = O teletransporte no mapa da campanha está ativado. Clique duas vezes em um local para ir até lá; com Alt ele é carregado na hora.
# review
console-campaign-teleport-off = O teletransporte no mapa da campanha está desativado.
# review
console-no-campaign = Não há campanha.
# review
console-server-command = Comando para o servidor: { $line }
