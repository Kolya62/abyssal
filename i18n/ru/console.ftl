# Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
# SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

# Abyssal's own debug console lines (ru): docs/specs/debug-console.md §11.1.
# The original prints hard-coded English here; these are Abyssal's own words.

console-no-tokens = В «{ $line }» нечего выполнять.
console-unknown-command = Неизвестная команда «{ $name }». Введите help, чтобы увидеть список.
console-help-unknown = Команды «{ $name }» нет.
console-cheat-required = «{ $command }» — чит-команда. Сначала включите читы командой enablecheats.
console-cheat-achievements = Включение читов отключает достижения до перезапуска игры.
console-cheats-enabled = Чит-команды включены.
console-achievements-off = Достижения отключены до конца этой сессии.
console-not-permitted = У вас нет права использовать «{ $name }».
console-sent-to-server = Отправлено на сервер: { $line }
console-warning = Предупреждение: { $text }
console-inner-exception = Причина: { $text }
console-no-matching-character = Подходящих персонажей нет.
console-several-characters = Подходят несколько персонажей. Добавьте номер от 0 до { $max }, чтобы выбрать.
console-character-index-range = Номер вне диапазона. Используйте от 0 до { $max }.
console-character-you = { $name } (вы)
console-no-controlled-character = Вы не управляете персонажем.
console-give-no-item = Укажите предмет.
console-item-not-found = Предмета «{ $item }» нет.
console-item-did-you-mean = Может быть, «{ $name }»?
console-item-quote-hint = Названия с пробелами берите в кавычки: spawnitem "{ $name }"
console-item-spawn-failed = Не удалось создать предмет (аргументы: { $args }).
console-spawn-bad-team = «{ $value }» — не команда (team).
console-spawn-bad-crew-flag = Не удалось прочитать «{ $value }» как «добавить в экипаж»; используется { $default }.
console-teleport-not-in-round = Телепортация работает только во время раунда.
console-teleport-unknown-location = Неизвестная точка телепортации «{ $location }».
console-teleport-no-character = Некого телепортировать; проверьте аргументы.
console-godmode-on = Режим бога включён: { $name }
console-godmode-off = Режим бога выключен: { $name }
console-affliction-no-strength = Укажите силу недуга.
console-affliction-unknown = Неизвестный недуг «{ $name }».
console-affliction-bad-strength = «{ $value }» — недопустимая сила.
console-healed = { $name }: повреждения и обычные недуги сняты
console-healed-all = { $name }: сняты все недуги
console-killed = { $name }: убит
console-freecam-on = Свободная камера включена
console-freecam-off = Свободная камера выключена
console-freecam-lost-character = Нельзя вернуться к прежнему персонажу: он мёртв или исчез.
console-pause-state = { $paused ->
    [true] Игра на паузе
   *[false] Игра продолжается
}
console-pause-multiplayer = В сетевой игре паузу поставить нельзя.
console-toggle = { $feature }: { $on ->
    [true] вкл.
   *[false] выкл.
}
console-bind-missing = Укажите клавишу и команду.
console-bind-bad-key = «{ $key }» — не клавиша и не кнопка мыши.
console-bind-done = { $key } теперь выполняет «{ $command }».
console-bind-duplicate = { $key } уже выполняет «{ $existing }»; при нажатии выполнится и то, и другое.
console-unbind-missing = Укажите клавишу, которую нужно освободить.
console-unbind-done = Привязка клавиши удалена.
console-savebinds-question = Привязки клавиш могут затруднить управление игрой. Сохранить привязки ({ $count })? Y/N
console-savebinds-aborted = Привязки клавиш не сохранены.
console-prefab-entry = - { $name } ({ $tags }), связи: { $links }
console-savebinds-done = Привязки клавиш сохранены.
console-savebinds-failed = Не удалось сохранить привязки клавиш: { $error }
console-dump-failed = Не удалось записать { $path }: { $error }
console-log-folder-failed = Не удалось создать папку журнала консоли { $path }: { $error }
console-log-write-failed = Не удалось записать журнал консоли { $path }: { $error }
console-not-available = «{ $command }» пока недоступна в Abyssal.
console-needs-round = «{ $command }» работает только во время раунда.
console-no-tasks = Фоновых задач нет.
console-no-debug-overlay = Abyssal пока не рисует этот отладочный вид.
console-objective-usage = Использование: objective add|complete|fail|remove <id> [id родителя]
console-no-main-menu = Из вида подлодки некуда возвращаться в главное меню.
console-kit-missing = Укажите набор: k, m, y, u, f9, f10 или f11.
console-spawn-failed = Не удалось создать «{ $name }»: { $error }
console-spawn-at-cursor = Точек появления пока нет: создано у курсора.
console-clipboard-failed = Не удалось воспользоваться буфером обмена: { $error }
console-overlay-fps = Кадров/с: { $fps }
console-overlay-physics = Физика: { $rate }
console-debug-wall-damage = Повреждение: { $percent }%
console-overlay-frame = Кадр: { $avg } мс (макс. { $max } мс)
console-feature-los = Прямая видимость
console-feature-lighting = Освещение
console-feature-debugdraw = Отладочная отрисовка
console-feature-debugdrawlos = Отладка прямой видимости
console-feature-debugwiring = Отладка проводки
console-feature-devmode = Режим разработчика
console-feature-debugdrawlocalization = Отладка текстовых ключей
console-feature-fpscounter = Счётчик кадров
console-feature-showperf = Статистика производительности
console-feature-hudlayoutdebugdraw = Отладка разметки HUD
console-feature-interactdebugdraw = Отладка взаимодействия
console-feature-hud = HUD
console-feature-editwater = Редактирование воды
console-feature-editfire = Размещение огня
console-feature-verboselogging = Подробный журнал
console-feature-godmode-mainsub = Режим бога главной подлодки
console-crewai-enabled = ИИ экипажа включён
console-crewai-disabled = ИИ экипажа выключен
console-enemyai-enabled = ИИ монстров включён
console-enemyai-disabled = ИИ монстров выключен
console-monster-restrictions = Ограничения выбора целей монстров: { $set }
console-monster-restrictions-bad = «{ $value }» — не ограничение выбора целей (используйте None, PlayerCharacters, PlayerSubmarines через запятую).

# Video playback (docs/specs/video-playback.md §11.2).
video-open-failed = Не удалось воспроизвести видео { $path }: { $reason }
video-intro-failed = Не удалось воспроизвести вступительный ролик { $path }; до конца сеанса ролики отключены.
video-dlc-ending-failed = Не удалось загрузить финальный ролик Home & Harbor { $path }.
video-not-found = Видео не найдено: { $path }
video-decode-error = Видео { $path }: кадр { $frame } не удалось декодировать; ожидание следующего ключевого кадра.
video-reason-not-found = файл не найден
video-reason-container = не файл WebM/Matroska
video-reason-no-video = нет видеодорожки
video-reason-codec = неподдерживаемый видеокодек { $codec }
video-reason-file-too-large = файл слишком большой
video-reason-picture-too-large = изображение слишком большое

# Ballast flora (docs/specs/ballast-flora.md §3.4).
console-ballastflora-infected = Насос { $pump } заражён: { $prefab } в отсеке { $hull }.
console-ballastflora-no-pump = Нет балластного насоса без балластной флоры для заражения.
console-ballastflora-unknown = Балластной флоры «{ $name }» нет.
console-ballastflora-growthwarp = Ускорение роста балластной флоры: следующие { $amount } ветвей вырастут на последовательных тиках.
console-ballastflora-usage = Использование: ballastflora infect [идентификатор] | ballastflora growthwarp [количество]

# Talents and experience (docs/specs/talents/06-ui.md §7).
console-talent-unknown = Талант «{ $name }» не найден.
console-talent-given = { $name }: получен талант «{ $talent }».
console-talent-job-unknown = Профессия «{ $name }» не найдена.
console-talent-no-tree = У профессии «{ $name }» нет талантов.
console-experience-missing = Укажите количество опыта.
console-experience-no-info = Этот персонаж не может получать опыт.
console-experience-bad = «{ $value }» — не целое число.
console-experience-given = { $name }: добавлено опыта: { $amount }
console-garden-number = Укажите число.
console-garden-delay = Растения пытаются расти каждые { $value } с.
console-garden-speed = Скорость роста растений: ×{ $value }.
console-garden-health = Здоровье установлено на { $value } %, растений: { $count }.
console-tainted-no-gene = Под курсором нет генетического материала.
console-tainted-on = Генетический материал теперь испорчен.
console-tainted-off = Генетический материал теперь чист.
console-campaign-teleport-on = Телепортация на карте кампании включена. Дважды щёлкните по локации, чтобы попасть туда; с Alt она загрузится сразу.
console-campaign-teleport-off = Телепортация на карте кампании выключена.
console-no-campaign = Кампании нет.
console-server-command = Команда серверу: { $line }
