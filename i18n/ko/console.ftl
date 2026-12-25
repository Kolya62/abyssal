# Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
# SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

# Abyssal's own debug console lines (ko): docs/specs/debug-console.md §11.1.
# The original prints hard-coded English here; these are Abyssal's own words.

# review
console-no-tokens = "{ $line }"에는 실행할 것이 없습니다.
# review
console-unknown-command = 알 수 없는 명령 "{ $name }". 목록은 help를 입력하세요.
# review
console-help-unknown = "{ $name }" 명령은 없습니다.
# review
console-cheat-required = "{ $command }"은(는) 치트 명령입니다. 먼저 enablecheats로 치트를 켜세요.
# review
console-cheat-achievements = 치트를 켜면 게임을 다시 시작할 때까지 업적이 꺼집니다.
# review
console-cheats-enabled = 치트 명령이 켜졌습니다.
# review
console-achievements-off = 이번 세션이 끝날 때까지 업적이 꺼졌습니다.
# review
console-not-permitted = "{ $name }"을(를) 사용할 권한이 없습니다.
# review
console-sent-to-server = 서버로 보냄: { $line }
# review
console-warning = 경고: { $text }
# review
console-inner-exception = 원인: { $text }
# review
console-no-matching-character = 일치하는 캐릭터가 없습니다.
# review
console-several-characters = 여러 캐릭터가 일치합니다. 0부터 { $max }까지의 번호를 붙여 고르세요.
# review
console-character-index-range = 번호가 범위를 벗어났습니다. 0부터 { $max }까지 사용하세요.
# review
console-character-you = { $name } (나)
# review
console-no-controlled-character = 조종 중인 캐릭터가 없습니다.
# review
console-give-no-item = 줄 아이템을 지정하세요.
# review
console-item-not-found = "{ $item }" 아이템은 없습니다.
# review
console-item-did-you-mean = "{ $name }"인가요?
# review
console-item-quote-hint = 공백이 있는 이름은 따옴표로 묶으세요: spawnitem "{ $name }"
# review
console-item-spawn-failed = 아이템 생성에 실패했습니다 (인수: { $args }).
# review
console-spawn-bad-team = "{ $value }"은(는) 팀이 아닙니다.
# review
console-spawn-bad-crew-flag = "{ $value }"을(를) "승무원에 추가" 값으로 읽을 수 없어 { $default }을(를) 사용합니다.
# review
console-teleport-not-in-round = 순간 이동은 라운드 중에만 됩니다.
# review
console-teleport-unknown-location = 알 수 없는 순간 이동 위치 "{ $location }".
# review
console-teleport-no-character = 순간 이동할 대상이 없습니다. 인수를 확인하세요.
# review
console-godmode-on = { $name }: 신 모드 켜짐
# review
console-godmode-off = { $name }: 신 모드 꺼짐
# review
console-affliction-no-strength = 질환의 세기를 지정하세요.
# review
console-affliction-unknown = 알 수 없는 질환 "{ $name }".
# review
console-affliction-bad-strength = "{ $value }"은(는) 올바른 세기가 아닙니다.
# review
console-healed = { $name }: 피해와 일반 질환 제거됨
# review
console-healed-all = { $name }: 모든 질환 제거됨
# review
console-killed = { $name }: 사망
# review
console-freecam-on = 자유 카메라 켜짐
# review
console-freecam-off = 자유 카메라 꺼짐
# review
console-freecam-lost-character = 이전 캐릭터로 돌아갈 수 없습니다. 죽었거나 사라졌습니다.
# review
console-pause-state = { $paused ->
    [true] 게임 일시 정지
   *[false] 게임 재개
}
# review
console-pause-multiplayer = 멀티플레이에서는 일시 정지할 수 없습니다.
# review
console-toggle = { $feature }: { $on ->
    [true] 켜짐
   *[false] 꺼짐
}
# review
console-bind-missing = 키와 명령을 지정하세요.
# review
console-bind-bad-key = "{ $key }"은(는) 키나 마우스 버튼이 아닙니다.
# review
console-bind-done = 이제 { $key }이(가) "{ $command }"을(를) 실행합니다.
# review
console-bind-duplicate = { $key }은(는) 이미 "{ $existing }"을(를) 실행합니다. 누르면 둘 다 실행됩니다.
# review
console-unbind-missing = 해제할 키를 지정하세요.
# review
console-unbind-done = 키 할당을 제거했습니다.
# review
console-savebinds-question = 키 할당을 저장하면 게임 조작이 어려워질 수 있습니다. { $count }개를 저장할까요? Y/N
# review
console-savebinds-aborted = 키 할당을 저장하지 않았습니다.
# review
console-prefab-entry = - { $name } ({ $tags }), 연결: { $links }
# review
console-savebinds-done = 키 할당을 저장했습니다.
# review
console-savebinds-failed = 키 할당을 저장하지 못했습니다: { $error }
# review
console-dump-failed = { $path }에 쓰지 못했습니다: { $error }
# review
console-log-folder-failed = 콘솔 로그 폴더 { $path }을(를) 만들지 못했습니다: { $error }
# review
console-log-write-failed = 콘솔 로그 { $path }에 쓰지 못했습니다: { $error }
# review
console-not-available = "{ $command }"은(는) 아직 Abyssal에서 사용할 수 없습니다.
# review
console-needs-round = "{ $command }"은(는) 라운드 중에만 됩니다.
# review
console-no-tasks = 실행 중인 백그라운드 작업이 없습니다.
# review
console-no-debug-overlay = Abyssal은 아직 이 디버그 화면을 그리지 않습니다.
# review
console-objective-usage = 사용법: objective add|complete|fail|remove <id> [상위 id]
# review
console-no-main-menu = 잠수함 화면에는 돌아갈 메인 메뉴가 없습니다.
# review
console-kit-missing = 키트를 지정하세요: k, m, y, u, f9, f10, f11.
# review
console-spawn-failed = "{ $name }"을(를) 생성하지 못했습니다: { $error }
# review
console-spawn-at-cursor = 아직 생성 지점이 없어 커서 위치에 생성했습니다.
# review
console-clipboard-failed = 클립보드를 사용할 수 없습니다: { $error }
# review
console-overlay-fps = FPS: { $fps }
# review
console-overlay-physics = 물리: { $rate }
# review
console-debug-wall-damage = 손상: { $percent }%
# review
console-overlay-frame = 프레임: { $avg } ms (최대 { $max } ms)
# review
console-feature-los = 시야
# review
console-feature-lighting = 조명
# review
console-feature-debugdraw = 디버그 그리기
# review
console-feature-debugdrawlos = 시야 디버그 그리기
# review
console-feature-debugwiring = 배선 디버그 모드
# review
console-feature-devmode = 개발자 모드
# review
console-feature-debugdrawlocalization = 텍스트 키 디버그 그리기
# review
console-feature-fpscounter = FPS 카운터
# review
console-feature-showperf = 성능 통계
# review
console-feature-hudlayoutdebugdraw = HUD 배치 디버그 그리기
# review
console-feature-interactdebugdraw = 상호작용 디버그 그리기
# review
console-feature-hud = HUD
# review
console-feature-editwater = 물 편집
# review
console-feature-editfire = 불 배치
# review
console-feature-verboselogging = 자세한 로그
# review
console-feature-godmode-mainsub = 주 잠수함 신 모드
# review
console-crewai-enabled = 승무원 AI 활성화됨
# review
console-crewai-disabled = 승무원 AI 비활성화됨
# review
console-enemyai-enabled = 몬스터 AI 활성화됨
# review
console-enemyai-disabled = 몬스터 AI 비활성화됨
# review
console-monster-restrictions = 몬스터 표적 제한: { $set }
# review
console-monster-restrictions-bad = "{ $value }"은(는) 표적 제한이 아닙니다 (None, PlayerCharacters, PlayerSubmarines를 쉼표로 구분해 사용).

# Video playback (docs/specs/video-playback.md §11.2).
# review
video-open-failed = 영상 { $path }을(를) 재생할 수 없습니다: { $reason }
# review
video-intro-failed = 인트로 영상 { $path } 재생에 실패했습니다. 이번 세션에서는 인트로 영상이 꺼집니다.
# review
video-dlc-ending-failed = Home & Harbor 엔딩 영상 { $path }을(를) 불러올 수 없습니다.
# review
video-not-found = 영상을 찾을 수 없습니다: { $path }
# review
video-decode-error = 영상 { $path }: 프레임 { $frame }을(를) 디코딩할 수 없습니다. 다음 키프레임을 기다립니다.
# review
video-reason-not-found = 파일을 찾을 수 없음
# review
video-reason-container = WebM/Matroska 파일이 아님
# review
video-reason-no-video = 영상 트랙 없음
# review
video-reason-codec = 지원하지 않는 영상 코덱 { $codec }
# review
video-reason-file-too-large = 파일이 너무 큼
# review
video-reason-picture-too-large = 화면이 너무 큼

# Ballast flora (docs/specs/ballast-flora.md §3.4).
# review
console-ballastflora-infected = 펌프 { $pump }이(가) 구역 { $hull }에서 { $prefab }에 감염되었습니다.
# review
console-ballastflora-no-pump = 감염시킬 밸러스트 플로라 없는 밸러스트 펌프가 없습니다.
# review
console-ballastflora-unknown = 밸러스트 플로라 "{ $name }"이(가) 없습니다.
# review
console-ballastflora-growthwarp = 밸러스트 플로라 성장 가속: 다음 { $amount }개의 가지가 연속된 틱에 자랍니다.
# review
console-ballastflora-usage = 사용법: ballastflora infect [식별자] | ballastflora growthwarp [수]

# Talents and experience (docs/specs/talents/06-ui.md §7).
# review
console-talent-unknown = 재능 "{ $name }"을(를) 찾을 수 없습니다.
# review
console-talent-given = { $name }: 재능 "{ $talent }" 획득.
# review
console-talent-job-unknown = 직업 "{ $name }"을(를) 찾을 수 없습니다.
# review
console-talent-no-tree = 직업 "{ $name }"에는 재능이 없습니다.
# review
console-experience-missing = 경험치 양을 입력하세요.
# review
console-experience-no-info = 이 캐릭터는 경험치를 얻을 수 없습니다.
# review
console-experience-bad = "{ $value }"은(는) 정수가 아닙니다.
# review
console-experience-given = { $name }: 경험치 { $amount } 추가됨
# review
console-garden-number = 숫자를 입력하세요.
# review
console-garden-delay = 식물이 { $value }초마다 성장을 시도합니다.
# review
console-garden-speed = 식물의 생장 속도: { $value }배.
# review
console-garden-health = 식물 { $count }개의 체력을 { $value }%로 설정했습니다.
# review
console-tainted-no-gene = 커서 아래에 유전 물질이 없습니다.
# review
console-tainted-on = 유전 물질이 이제 오염되었습니다.
# review
console-tainted-off = 유전 물질이 이제 깨끗합니다.
# review
console-campaign-teleport-on = 캠페인 지도에서 순간이동이 켜졌습니다. 장소를 두 번 클릭하면 이동하고, Alt를 누르고 있으면 바로 불러옵니다.
# review
console-campaign-teleport-off = 캠페인 지도에서 순간이동이 꺼졌습니다.
# review
console-no-campaign = 진행 중인 캠페인이 없습니다.
# review
console-server-command = 서버 명령: { $line }
