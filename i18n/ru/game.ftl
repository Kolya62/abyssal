# Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
# SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

# Abyssal's own strings shown inside the game window (ru).

menu-version = Abyssal { $version } (игра { $game })
menu-disclaimer = Abyssal — неофициальная замена движка игры. Для работы нужна ваша копия оригинальной игры.
menu-not-implemented = Ещё не реализовано
settings-remote-content = Загружать новости с сайта игры
settings-remote-content-tooltip = Показывает колонку новостей в главном меню и использует список спам-серверов с сайта игры. По умолчанию выключено: Abyssal не обращается к серверам без вашего разрешения.
settings-use-steam = Использовать Steam
settings-use-steam-tooltip = Нужно для достижений, для списка общих серверов, для друзей и для входа на серверы других игроков. Пока Steam запущен, он показывает, что вы играете, и считает время. Если выключить, Abyssal вообще не загружает Steam, а на серверы можно заходить по адресу.
settings-achievements = Достижения Steam
settings-achievements-tooltip = Abyssal сообщает Steam о ваших достижениях и счётчиках, например о пройденных километрах. Для этого Steam запускается вместе с игрой. Если выключить, Steam ничего об этом не узнает и запустится, только когда вы откроете экраны сетевой игры. После читов достижений нет, пока вы не перезапустите игру.
steam-off-by-setting = Steam выключен в настройках: общих серверов и друзей не видно. Можно зайти по адресу.
steam-off-no-library = В этой копии игры нет библиотеки Steam для вашей системы: общих серверов и друзей не видно. Можно зайти по адресу.
steam-off-failed = Не удалось запустить Steam: общих серверов и друзей не видно. Можно зайти по адресу.
steam-off-logged-off = Вы не вошли в Steam: общих серверов и друзей не видно. Можно зайти по адресу.
settings-recommended = { $name } (рекомендуется)
settings-texture-compression-tooltip = Текстуры занимают примерно вчетверо меньше видеопамяти, на глаз разницы не видно. Сжатые копии готовятся в фоне, поэтому экономия видна со следующего запуска.

support-title = Поддержать автора (USDT)
support-copy = Нажмите, чтобы скопировать адрес
support-warning = Отправляйте только USDT и только в сети, указанной рядом с адресом. Другие монеты или сети будут потеряны.

mods-folder-readonly = Abyssal не изменяет папку игры. Сделайте это в оригинальной игре или в файловом менеджере.
mods-code-not-supported = В этом моде есть код на C#. Abyssal его пока не запускает: загружаются только файлы контента.
mods-code-off = В этом моде есть Lua-скрипты, они не запускаются. Включить их можно в лаунчере, в разделе модов.
mods-code-on = Lua-скрипты этого мода работают.

view-biome-unknown = Неизвестный биом «{ $biome }». Допустимые идентификаторы параметров генерации уровня: { $valid }

circuitbox-filter = Фильтр

pause-menu-quit-game = Выйти из игры
pause-menu-quit-game-verification = Выйти из игры? Несохранённый прогресс будет потерян.
round-start-failed =
    Не удалось начать раунд:
    { $error }

    Сохранения не изменены.

# Notice of an outpost NPC whose window does not exist yet (mods only)
# (npc-interactions.md §4.2).
npc-service-map = Карта кампании в Abyssal пока не реализована.

# Read-outs on the campaign map. The original shows these English words in every language: do not translate.
map-flux = JOVIAN FLUX
map-latitude = LAT
map-longitude = LON

gfx-anti-aliasing = Сглаживание
gfx-anti-aliasing-tooltip = Убирает «лесенки» на краях стен, повёрнутых предметов и теней. Текст и интерфейс остаются чёткими. В оригинальной игре этого нет.
gfx-anti-aliasing-off = Выкл.
gfx-anti-aliasing-fxaa = FXAA (быстрое)
gfx-anti-aliasing-smaa = SMAA (лучше)
gfx-world-resolution = Разрешение мира
gfx-world-resolution-tooltip = Рисует мир крупнее окна и уменьшает его: самая чистая картинка, но нагрузка на видеокарту до четырёх раз выше. В оригинальной игре этого нет.
gfx-world-resolution-window = Как у окна
gfx-mipmaps = Мипмапы
gfx-mipmaps-tooltip = Убирают мерцание мелких деталей, когда камера отдалена. Занимают на треть больше видеопамяти. В оригинальной игре этого нет.

server-start-failed = Не удалось запустить сервер: { $error }

net-mods-code-note = Код в модах (C#, Lua, WebAssembly) не устанавливается и не запускается.
net-mods-code-found = В этих модах есть код, который не будет запущен, поэтому ваша игра может отличаться от игры на сервере: { $mods }
net-mods-other-game = Файлы игры на сервере отличаются от ваших. Нужна одинаковая версия игры.
net-mods-failed = Не удалось скачать мод «{ $mod }». { $reason }
net-mods-error-disk = Не удалось прочитать или записать его файлы.
net-mods-error-large = Он слишком большой.
net-mods-error-broken = Сервер прислал повреждённый или недопустимый файл.
net-mods-error-manifest = Его не удалось загрузить в игру.
net-mods-error-plugin = В нём есть плагин, который сервер не должен присылать.
net-mods-error-hash = Сервер прислал не тот мод, с которым он играет.
net-mods-content-failed = Не удалось загрузить игру с модами сервера: { $reason }

server-settings-without-effect = * Пока не действует на серверах Abyssal.

# The Workshop in the Mods tab.
workshop-needs-steam = Список популярных модов приходит из Steam. Запустите Steam и войдите в него.
workshop-nothing-found = По этим словам ничего не нашлось.
