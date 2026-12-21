<div align="center">

# Abyssal

**Uma reimplementação da engine de Barotrauma em Rust, escrita do zero**

Multithread · Renderização na GPU com Vulkan · Compatível com o conteúdo, os saves e os mods do original

[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue?logo=gnu&logoColor=white)](../../COPYING)
![Rust 1.100.1+](https://img.shields.io/badge/rust-1.100.1%2B-orange?logo=rust&logoColor=white)
![Languages: Rust · WGSL · Fluent](https://img.shields.io/badge/languages-Rust%20%C2%B7%20WGSL%20%C2%B7%20Fluent-informational)
![Linux](https://img.shields.io/badge/platform-Linux-lightgrey?logo=linux&logoColor=white)
![Windows](https://img.shields.io/badge/platform-Windows-lightgrey?logo=data:image/svg%2Bxml;base64,PHN2ZyB4bWxucz0naHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmcnIHZpZXdCb3g9JzAgMCAyNCAyNCc+PHBhdGggZmlsbD0nd2hpdGUnIGQ9J00wIDBoMTEuNHYxMS40SDB6TTEyLjYgMEgyNHYxMS40SDEyLjZ6TTAgMTIuNmgxMS40VjI0SDB6TTEyLjYgMTIuNkgyNFYyNEgxMi42eicvPjwvc3ZnPg==)
![Status](https://img.shields.io/badge/status-early%20development-yellow)

[English](../../README.md) ·
[Deutsch](README.de.md) ·
[Español (España)](README.es-ES.md) ·
[Español (Latinoamérica)](README.es-419.md) ·
[Français](README.fr.md) ·
[日本語](README.ja.md) ·
[한국어](README.ko.md) ·
[Polski](README.pl.md) ·
**Português (Brasil)** ·
[Русский](README.ru.md) ·
[Türkçe](README.tr.md) ·
[简体中文](README.zh-Hans.md) ·
[繁體中文](README.zh-Hant.md)

</div>

---

> [!NOTE]
> Esta é uma tradução. A versão de referência é o [README em inglês](../../README.md).

> [!IMPORTANT]
> **Abyssal não é um jogo por si só.** Não contém código, arte, sons, textos nem dados do jogo original. Você precisa da sua própria cópia instalada de **Barotrauma** (versão 1.15.40.0); o Abyssal carrega todo o conteúdo dela.

## ✨ Objetivos

| | |
|---|---|
| 🎮 **O mesmo jogo** | Comporta-se e parece com o original: física, IA, interface e sons. |
| ⚡ **Rápido** | Simulação multithread e renderização na GPU (wgpu / Vulkan). |
| 💾 **Saves nos dois sentidos** | Saves do original carregam no Abyssal, e vice-versa. |
| 🌐 **Multijogador** | Fala o protocolo de rede do original, então pode jogar com clientes originais. |
| 🧩 **Mods** | Pacotes de conteúdo em XML, além de mods de código em C# e Lua. |
| 🌍 **Todos os idiomas** | Os 13 idiomas suportados pelo original. |

## 🚧 Estado

O Abyssal está em **desenvolvimento inicial**. Hoje já dá para abrir um submarino no modo de teste e jogar nele:

- física, água, oxigênio e pressão, fogo, redes elétricas e máquinas;
- personagens com animação, saúde, aflições e inventário;
- armas, torretas, ferramentas de reparo, interfaces de máquinas, fabricadores, sonar;
- a tripulação com ordens, o chat, a IA da tripulação, fiação e caixas de circuito;
- o console de depuração (F3) e a tela de carregamento.

Níveis, campanha, multijogador e mods de código virão depois. O estado detalhado está em [`HANDOFF.md`](../../HANDOFF.md) e o design em [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md).

## 🛠️ Compilar e executar

**Você precisa de:** o toolchain estável do [Rust](https://rustup.rs) 1.100.1+, uma placa de vídeo com suporte a Vulkan, Linux ou Windows e sua própria instalação de Barotrauma.

```bash
cargo build --release
```

```bash
# O launcher (encontra o jogo na sua biblioteca da Steam, ou defina ABYSSAL_GAME_DIR)
./target/release/abyssal

# Abrir um submarino no modo de teste, com o reator ligado
./target/release/abyssal play --sub Humpback --reactor-on

# Verificar sua instalação e todos os pacotes de conteúdo
./target/release/abyssal check-install
```

Use `--game-dir <DIR>` ou a variável de ambiente `ABYSSAL_GAME_DIR` para indicar ao Abyssal a pasta do jogo.

## 🤝 Contribuir

Contribuições são bem-vindas. Leia [`CONTRIBUTING.md`](../../CONTRIBUTING.md) (requisitos, como trabalhar, verificações, como relatar bugs) e [`AGENTS.md`](../../AGENTS.md) (as regras, incluindo as regras legais para trabalhar com o original). Relatórios de bug devem incluir os passos para reproduzi-lo.

## ⚖️ Aviso

O Abyssal é um projeto de fãs não oficial. Não é feito, aprovado nem apoiado pela FakeFish, Undertow Games ou Daedalic Entertainment. Barotrauma é uma marca registrada dos respectivos proprietários. Todo o conteúdo do jogo original pertence aos seus proprietários e é usado apenas a partir da instalação do próprio usuário.

## 📄 Licença

O Abyssal é software livre: você pode redistribuí-lo e/ou modificá-lo sob os termos da GNU General Public License publicada pela Free Software Foundation, na versão 3 da licença ou (a seu critério) qualquer versão posterior. Veja `COPYING` (texto de https://www.gnu.org/licenses/gpl-3.0.txt). Juridicamente vale o texto em inglês da licença.

Como permissão adicional, o Abyssal pode ser combinado com o SDK Steamworks (veja [`LICENSE-EXCEPTIONS.md`](../../LICENSE-EXCEPTIONS.md)).

## 👥 Autores

Veja [`AUTHORS.md`](../../AUTHORS.md).
