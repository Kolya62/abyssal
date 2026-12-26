<div align="center">

# Abyssal

**Uma reimplementação da engine de Barotrauma em Rust, escrita do zero**

Multithread · Renderização na GPU com Vulkan · Compatível com o conteúdo, os saves e os mods do original

[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue?logo=gnu&logoColor=white)](../../COPYING)
![Rust 1.100.1+](https://img.shields.io/badge/rust-1.100.1%2B-orange?logo=rust&logoColor=white)
![Linux](https://img.shields.io/badge/platform-Linux-lightgrey?logo=linux&logoColor=white)
![Windows](https://img.shields.io/badge/platform-Windows-lightgrey?logo=data:image/svg%2Bxml;base64,PHN2ZyB4bWxucz0naHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmcnIHZpZXdCb3g9JzAgMCAyNCAyNCc+PHBhdGggZmlsbD0nd2hpdGUnIGQ9J00wIDBoMTEuNHYxMS40SDB6TTEyLjYgMEgyNHYxMS40SDEyLjZ6TTAgMTIuNmgxMS40VjI0SDB6TTEyLjYgMTIuNkgyNFYyNEgxMi42eicvPjwvc3ZnPg==)
![macOS](https://img.shields.io/badge/platform-macOS-lightgrey?logo=apple&logoColor=white)
![FreeBSD](https://img.shields.io/badge/platform-FreeBSD-lightgrey?logo=freebsd&logoColor=white)
![Status](https://img.shields.io/badge/status-in%20development-yellow)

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
> **Abyssal não é um jogo por si só.** Não contém código, arte, sons, textos nem dados do jogo original. Você precisa da sua própria cópia instalada de **Barotrauma** (versão 1.15.41.0 ou 1.15.40.0); o Abyssal carrega todo o conteúdo dela.

## ✨ Objetivos

| | |
|---|---|
| 🎮 **O mesmo jogo** | Comporta-se e parece com o original: física, IA, interface e sons. |
| ⚡ **Rápido** | Simulação multithread e renderização na GPU (wgpu / Vulkan). |
| 💾 **Saves nos dois sentidos** | Saves do original carregam no Abyssal, e vice-versa. |
| 🌐 **Multijogador** | Fala o protocolo de rede do original, então pode jogar com clientes originais. |
| 🧩 **Mods** | Pacotes de conteúdo, mods em Lua e C# para o LuaCs e mods em Rust do próprio Abyssal. |
| 🌍 **Todos os idiomas** | Os 13 idiomas suportados pelo original. |

## 🚧 Estado

O Abyssal está **em desenvolvimento** e os pacotes para Linux, Windows, macOS e FreeBSD estão na [página de versões](https://github.com/Kolya62/abyssal/releases). A maior parte do jogo já existe, mas muita coisa só foi verificada por testes e execuções curtas, não por longas partidas.

**O que funciona**

- A campanha para um jogador do início ao fim: níveis, missões, postos avançados, IA da tripulação e dos inimigos, talentos e saves nos dois sentidos.
- A DLC Home & Harbor, se a sua instalação a tiver. Ninguém a jogou até o fim ainda.
- Multijogador com clientes e servidores originais da mesma versão do jogo: sandbox, missões e campanha. Você pode hospedar pelo jogo, iniciar um servidor no launcher ou rodá-lo sem janela.
- Mods: pacotes de conteúdo, mods em Lua e C# para o LuaCs e mods em Rust do próprio Abyssal. Real Sonar e Neurotrauma estão entre os testados.
- O editor de submarinos e um editor de personagens mais simples que o do original, além dos mods populares da Oficina, se a sua cópia do jogo tiver uma biblioteca da Steam para o seu sistema.
- As conquistas da Steam, sozinho e em servidores, se houver uma biblioteca da Steam para o seu sistema. Uma foi obtida com uma conta real; as outras só passaram por testes. Podem ser desativadas nas configurações.

**O que falta**

- No editor de personagens: criar um do zero e ajustar as animações com o mouse. Publicar na Oficina.
- Alguns mods: o Soundproof Walls 2.0 não funciona e o Enhanced Immersion só em parte.
- Os pacotes para macOS, FreeBSD e ARM64 são compilados, mas ninguém os testou ainda.

Mods com código ficam desativados até você ativá-los no launcher. Um mod em C# pode fazer no seu computador tudo o que você pode, então ative apenas aqueles em cujos autores você confia.

O estado detalhado está em [`HANDOFF.md`](../../HANDOFF.md) e o design em [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md).

## 🛠️ Compilar e executar

**Você precisa de:** o toolchain estável do [Rust](https://rustup.rs) 1.100.1+, uma placa de vídeo com suporte a Vulkan, Linux ou Windows e sua própria instalação de Barotrauma.

No Linux, a compilação precisa de um compilador C e dos cabeçalhos do ALSA e do zlib (Debian e Ubuntu: `sudo apt install build-essential pkg-config libasound2-dev zlib1g-dev`); no Windows, das ferramentas de C++ do Visual Studio.

```bash
cargo build --release
```

```bash
# O launcher (encontra o jogo na sua biblioteca da Steam, ou defina ABYSSAL_GAME_DIR)
./target/release/abyssal

# O jogo sem o launcher
./target/release/abyssal play

# Abrir um submarino no modo de teste, com o reator ligado
./target/release/abyssal play --sub Humpback --reactor-on

# Verificar sua instalação e todos os pacotes de conteúdo
./target/release/abyssal check-install

# Um servidor sem janela
./target/release/abyssal server --port 27015 --name "Test" --sub Dugong
```

Use `--game-dir <DIR>` ou a variável de ambiente `ABYSSAL_GAME_DIR` para indicar ao Abyssal a pasta do jogo.

A versão do jogo para Windows não traz uma biblioteca da Steam para Linux. Para usar a Steam no Linux com ela, coloque a `libsteam_api64.so` da versão para Linux do jogo em `~/.local/share/abyssal/steam`.

Mods em C# também precisam do runtime do .NET 8 e dos assemblies do Abyssal para eles. Este comando os compila e exige o SDK do .NET 8:

```bash
cargo xtask compat-build target/release/compat
```

## 🤝 Contribuir

Contribuições são bem-vindas. Leia [`CONTRIBUTING.md`](../../CONTRIBUTING.md) (requisitos, como trabalhar, verificações, como relatar bugs) e [`AGENTS.md`](../../AGENTS.md) (as regras, incluindo as regras legais para trabalhar com o original). Relatórios de bug devem incluir os passos para reproduzi-lo.

## ⚖️ Aviso

O Abyssal é um projeto de fãs não oficial. Não é feito, aprovado nem apoiado pela FakeFish, Undertow Games ou Daedalic Entertainment. Barotrauma é uma marca registrada dos respectivos proprietários. Todo o conteúdo do jogo original pertence aos seus proprietários e é usado apenas a partir da instalação do próprio usuário.

## 📄 Licença

O Abyssal é software livre: você pode redistribuí-lo e/ou modificá-lo sob os termos da GNU General Public License publicada pela Free Software Foundation, na versão 3 da licença ou (a seu critério) qualquer versão posterior. Veja `COPYING` (texto de https://www.gnu.org/licenses/gpl-3.0.txt). Juridicamente vale o texto em inglês da licença.

Como permissão adicional, o Abyssal pode ser combinado com o SDK Steamworks (veja [`LICENSE-EXCEPTIONS.md`](../../LICENSE-EXCEPTIONS.md)).

## 👥 Autores

Veja [`AUTHORS.md`](../../AUTHORS.md).
