# Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
# SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

# Abyssal's own strings shown inside the game window (ko).

# review
menu-version = Abyssal { $version } (게임 { $game })
# review
menu-disclaimer = abyssal은 게임 엔진의 비공식 재구현입니다. 원본 게임을 소유하고 있어야 합니다.
# review
menu-not-implemented = 아직 구현되지 않음
# review
settings-remote-content = 게임 웹사이트에서 뉴스 불러오기
# review
settings-remote-content-tooltip = 메인 메뉴에 뉴스 열을 표시하고 게임 웹사이트의 스팸 서버 목록을 사용합니다. 기본값은 꺼짐이며, 허락 없이 abyssal은 어떤 서버에도 연결하지 않습니다.
# review
settings-use-steam = Steam 사용
# review
settings-use-steam-tooltip = 도전 과제, 공개 서버, 친구, 다른 플레이어의 서버에 필요합니다. Steam이 실행되는 동안 플레이 중으로 표시되고 시간이 기록됩니다. 끄면 Abyssal은 Steam을 전혀 불러오지 않으며, 서버에는 주소로 참가합니다.
# review
settings-achievements = Steam 도전 과제
# review
settings-achievements-tooltip = Abyssal은 도전 과제와 이동한 거리 같은 수치를 Steam에 알립니다. 이를 위해 Steam은 게임과 함께 시작됩니다. 끄면 Steam에 아무것도 알리지 않으며, 멀티플레이 화면을 열 때만 시작됩니다. 치트를 사용한 후에는 게임을 다시 시작할 때까지 도전 과제를 얻을 수 없습니다.
# review
steam-off-by-setting = 설정에서 Steam이 꺼져 있습니다. 공개 서버와 친구가 표시되지 않습니다. 주소로 참가할 수 있습니다.
# review
steam-off-no-library = 이 게임에는 이 시스템용 Steam 라이브러리가 없습니다. 공개 서버와 친구가 표시되지 않습니다. 주소로 참가할 수 있습니다.
# review
steam-off-failed = Steam을 시작하지 못했습니다. 공개 서버와 친구가 표시되지 않습니다. 주소로 참가할 수 있습니다.
# review
steam-off-logged-off = Steam에 로그온하지 않았습니다. 공개 서버와 친구가 표시되지 않습니다. 주소로 참가할 수 있습니다.
# review
settings-recommended = { $name } (권장)
# review
settings-texture-compression-tooltip = 텍스처가 차지하는 비디오 메모리가 약 4분의 1로 줄고, 눈에 띄는 차이는 없습니다. 압축본은 백그라운드에서 만들어지므로 다음 실행부터 효과가 나타납니다.

# review
support-title = 제작자 후원하기 (USDT)
# review
support-copy = 클릭하여 주소 복사
# review
support-warning = USDT만, 주소 옆에 표시된 네트워크로만 보내세요. 다른 코인이나 네트워크로 보내면 잃게 됩니다.

# review
mods-folder-readonly = Abyssal은 게임 폴더를 변경하지 않습니다. 원본 게임이나 파일 관리자에서 하세요.
# review
mods-code-not-supported = 이 모드에는 C# 코드가 포함되어 있습니다. Abyssal은 아직 이를 실행하지 않으며, 콘텐츠 파일만 불러옵니다.
# review
mods-code-off = 이 모드에는 실행되지 않는 Lua 스크립트가 포함되어 있습니다. 런처의 모드 화면에서 켤 수 있습니다.
# review
mods-code-on = 이 모드의 Lua 스크립트가 실행됩니다.

# review
view-biome-unknown = 알 수 없는 생물 군계 "{ $biome }". 유효한 레벨 생성 식별자: { $valid }

# review
circuitbox-filter = 필터

# review
pause-menu-quit-game = 게임 종료
# review
pause-menu-quit-game-verification = 게임을 종료하시겠습니까? 저장되지 않은 진행 상황은 사라집니다.
# review
round-start-failed =
    라운드를 시작할 수 없습니다:
    { $error }

    저장 파일은 변경되지 않았습니다.

# Notice of an outpost NPC whose window does not exist yet (mods only)
# (npc-interactions.md §4.2).
# review
npc-service-map = 캠페인 지도는 Abyssal에 아직 구현되지 않았습니다.

# Read-outs on the campaign map. The original shows these English words in every language: do not translate.
map-flux = JOVIAN FLUX
map-latitude = LAT
map-longitude = LON

# review
gfx-anti-aliasing = 안티앨리어싱
# review
gfx-anti-aliasing-tooltip = 벽, 회전한 물체, 그림자의 계단 현상을 부드럽게 합니다. 글자와 인터페이스는 선명하게 유지됩니다. 원작 게임에는 없는 기능입니다.
# review
gfx-anti-aliasing-off = 끔
# review
gfx-anti-aliasing-fxaa = FXAA (빠름)
# review
gfx-anti-aliasing-smaa = SMAA (더 좋음)
# review
gfx-world-resolution = 월드 해상도
# review
gfx-world-resolution-tooltip = 월드를 창보다 크게 그린 뒤 축소합니다. 가장 깨끗한 화면이지만 그래픽 카드 부담이 최대 네 배입니다. 원작 게임에는 없는 기능입니다.
# review
gfx-world-resolution-window = 창과 같음
# review
gfx-mipmaps = 밉맵
# review
gfx-mipmaps-tooltip = 카메라가 멀 때 작은 부분이 깜박이는 현상을 줄입니다. 그래픽 메모리를 3분의 1 더 사용합니다. 원작 게임에는 없는 기능입니다.

# review
server-start-failed = 서버를 시작할 수 없습니다: { $error }

# review
net-mods-code-note = 모드의 코드(C#, Lua, WebAssembly)는 설치되지도 실행되지도 않습니다.
# review
net-mods-code-found = 다음 모드에는 실행되지 않는 코드가 있어 서버의 게임과 다를 수 있습니다: { $mods }
# review
net-mods-other-game = 서버의 게임 파일이 내 파일과 다릅니다. 양쪽 모두 같은 버전의 게임이 필요합니다.
# review
net-mods-failed = 모드 "{ $mod }"을(를) 다운로드할 수 없습니다. { $reason }
# review
net-mods-error-disk = 파일을 읽거나 쓸 수 없습니다.
# review
net-mods-error-large = 너무 큽니다.
# review
net-mods-error-broken = 서버가 보낸 파일이 손상되었거나 허용되지 않습니다.
# review
net-mods-error-manifest = 불러올 수 없습니다.
# review
net-mods-error-plugin = 서버가 보내서는 안 되는 플러그인이 들어 있습니다.
# review
net-mods-error-hash = 서버가 사용하는 모드와 다른 것을 보냈습니다.
# review
net-mods-content-failed = 서버의 모드로 게임을 불러올 수 없습니다: { $reason }

# review
server-settings-without-effect = * Abyssal 서버에서는 아직 효과가 없습니다.

# The Workshop in the Mods tab.
# review
workshop-needs-steam = 인기 모드 목록은 Steam에서 가져옵니다. Steam을 실행하고 로그인하세요.
# review
workshop-nothing-found = 이 단어에 맞는 모드가 없습니다.
