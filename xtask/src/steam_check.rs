// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `cargo xtask steam-check`: tries the Steam layer step by step with the library of an install.
//!
//! Without a switch the library is only loaded and searched for the functions Abyssal needs: Steam
//! notices nothing. Every step that others can see has a switch of its own (`docs/specs/net-steam.md`
//! §12). No account, name or ticket is ever printed, only whether something works and how many of
//! something there are.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use abyssal_net::listing::Listing;
use abyssal_sim::sim::feats::{KNOWN, known};
use abyssal_steam::{
    Found, Library, ServerFields, ServerStart, State, Steam, SteamLibrary, TicketFor,
    announce_game, locate_steam_library, missing_functions,
};
use anyhow::{Context, bail};

const USAGE: &str = "usage: cargo xtask steam-check <install folder> [switches]
  (none)          load the library and look for the functions; Steam is not started
  --start         start Steam: friends see that you play, and Steam counts the time until this ends.
                  Then: is there an account, can a ticket be made, which servers are listed
  --friends       with --start: count friends and how many of them play (nothing is changed)
  --workshop      with --start: look for popular mods and for one word (nothing is subscribed to)
  --achievements  with --start: compare the achievements and numbers of the game at Steam with those
                  Abyssal knows (nothing is written, and what the player has is not told)
  --expansions    with --start: ask whether the player has the expansion (nothing is changed)
  --lobby         with --start: open a lobby for ten seconds that friends can see
  --public-lobby  with --start: open a lobby for ten seconds that everybody can see
  --server        instead of the player: register a dedicated server for a minute that everybody can
                  see in the list";

#[derive(Debug, Default)]
struct Wanted {
    start: bool,
    friends: bool,
    workshop: bool,
    achievements: bool,
    expansions: bool,
    lobby: bool,
    public_lobby: bool,
    server: bool,
}

/// Runs the steps that are asked for.
pub fn run(args: &[&str]) -> anyhow::Result<()> {
    let mut wanted = Wanted::default();
    let mut install: Option<PathBuf> = None;
    for arg in args {
        match *arg {
            "--start" => wanted.start = true,
            "--friends" => wanted.friends = true,
            "--workshop" => wanted.workshop = true,
            "--achievements" => wanted.achievements = true,
            "--expansions" => wanted.expansions = true,
            "--lobby" => wanted.lobby = true,
            "--public-lobby" => wanted.public_lobby = true,
            "--server" => wanted.server = true,
            other if !other.starts_with('-') && install.is_none() => install = Some(other.into()),
            _ => bail!("{USAGE}"),
        }
    }
    let install = install.context(USAGE)?;
    let quiet = wanted.friends || wanted.workshop || wanted.achievements || wanted.expansions;
    let steps = quiet || wanted.lobby || wanted.public_lobby;
    if (steps && !wanted.start) || (wanted.server && wanted.start) {
        bail!("{USAGE}");
    }

    let Some(library) = locate_steam_library(&install) else {
        bail!("the install has no Steam library for this system");
    };
    let name = library.path.file_name().unwrap_or_default();
    say(&format!("library: {}", name.display()));
    let missing = missing_functions(&library)?;
    if missing.is_empty() {
        say("functions: all there");
    }
    for what in &missing {
        say(&format!("functions: {what}"));
    }
    if wanted.start {
        play(library, &wanted)?;
    } else if wanted.server {
        serve(library)?;
    } else {
        say("Steam was not started. For that: --start (friends then see that you play).");
    }
    Ok(())
}

#[allow(clippy::print_stdout)] // The program's output.
fn say(line: &str) {
    println!("{line}");
}

/// Waits until something is there, at most so many seconds.
fn wait<T>(seconds: u64, mut look: impl FnMut() -> Option<T>) -> Option<T> {
    let end = Instant::now() + Duration::from_secs(seconds);
    loop {
        if let Some(found) = look() {
            return Some(found);
        }
        if Instant::now() > end {
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn start(open: impl FnOnce() -> Steam) -> anyhow::Result<Steam> {
    if !announce_game() {
        say("the game cannot be named to Steam; it only starts if Steam knows it already");
    }
    let steam = open();
    let state = wait(20, || match steam.state() {
        State::Starting => None,
        state => Some(state),
    });
    match state {
        Some(State::Running(_)) => Ok(steam),
        Some(State::Off(why)) => bail!("Steam has not started: {why}"),
        Some(State::Starting) | None => bail!("Steam does not start"),
    }
}

/// Compares what Steam has for the game with what Abyssal knows. Only reads.
fn achievements(steam: &Steam) {
    let answer = steam.achievements();
    match wait(10, || answer.poll()) {
        Some(Ok(Some(all))) => {
            let names: Vec<String> = all.held.into_iter().chain(all.open).collect();
            let unknown: Vec<&String> = names.iter().filter(|n| known(n).is_none()).collect();
            let missing: Vec<&str> = { KNOWN.into_iter() }
                .filter(|k| !names.iter().any(|n| n == k))
                .collect();
            say(&format!(
                "achievements: {} at Steam, {} known to Abyssal; only at Steam {unknown:?}, only here {missing:?}",
                names.len(),
                KNOWN.len()
            ));
        }
        _ => say("achievements: no answer"),
    }
    let names = [
        "gamelaunchcount",
        "monsterskilled",
        "humanskilled",
        "kmstraveled",
        "hoursineditor",
        "meterstraveled",
        "minutesineditor",
    ];
    let answer = steam.number_kinds(names.map(str::to_owned).to_vec());
    match wait(10, || answer.poll()) {
        Some(Ok(kinds)) => {
            for (name, kind) in names.iter().zip(kinds) {
                let kind = kind.map_or("unknown".to_owned(), |k| format!("{k:?}"));
                say(&format!("  the number {name}: {kind}"));
            }
        }
        _ => say("numbers: no answer"),
    }
}

/// Looks for items; nothing is changed.
fn workshop(steam: &Steam) {
    for words in ["", "sonar"] {
        let name = if words.is_empty() { "popular" } else { words };
        let answer = steam.find_items(words.to_owned(), 1);
        let Some(Ok(Some(page))) = wait(20, || answer.poll()) else {
            say(&format!("Workshop, {name}: no answer"));
            continue;
        };
        let items = &page.items;
        let count = |has: &dyn Fn(&abyssal_steam::WorkshopItem) -> bool| {
            items.iter().filter(|i| has(i)).count()
        };
        say(&format!(
            "Workshop, {name}: {} of {} items; with a title {}, a text {}, a picture {}, tags {}, subscribers {}, a size {}",
            items.len(),
            page.total,
            count(&|i| !i.title.is_empty()),
            count(&|i| !i.description.is_empty()),
            count(&|i| i.preview.starts_with("https://")),
            count(&|i| !i.tags.is_empty()),
            count(&|i| i.subscribers > 0),
            count(&|i| i.size > 0),
        ));
        for item in items.iter().take(3) {
            say(&format!(
                "  {}: {} ({})",
                item.id,
                item.title,
                item.tags.join(", ")
            ));
        }
        let states = steam.item_states(items.iter().map(|i| i.id).collect());
        if let Some(Ok(states)) = wait(10, || states.poll()) {
            let here = states.iter().filter(|s| s.folder.is_some()).count();
            say(&format!("  here on this machine: {here}"));
        }
    }
}

fn play(library: SteamLibrary, wanted: &Wanted) -> anyhow::Result<()> {
    let steam = start(|| Steam::start(move || Ok(Box::new(Library::player(&library)?))))?;
    let logged_on = wait(10, || steam.me()).is_some();
    say(&format!("started; logged on: {}", yes(logged_on)));

    if wanted.workshop {
        workshop(&steam);
    }
    if wanted.achievements {
        achievements(&steam);
    }
    if wanted.expansions {
        // The second number is no app: what the library says to that has to be no.
        let answer = steam.owns(vec![abyssal_content::home_harbor::APP, 1]);
        match wait(10, || answer.poll()) {
            Some(Ok(owned)) => say(&format!(
                "expansion, and one that does not exist: {owned:?}"
            )),
            _ => say("expansions: no answer"),
        }
    }

    let request = steam.ticket(TicketFor::Address(([127, 0, 0, 1], 27015).into()));
    match wait(10, || request.poll()) {
        Some(Ok(ticket)) => say(&format!(
            "ticket: {} bytes, taken back",
            ticket.bytes().len()
        )),
        Some(Err(e)) => say(&format!("ticket: no ({e})")),
        None => say("ticket: no answer"),
    }
    if wanted.friends {
        let answer = steam.friends();
        match wait(10, || answer.poll()) {
            Some(Ok(friends)) => {
                let playing =
                    |f: &&abyssal_steam::Friend| f.playing == abyssal_steam::Playing::ThisGame;
                let playing = friends.iter().filter(playing).count();
                say(&format!(
                    "friends: {}, playing now: {playing}",
                    friends.len()
                ));
            }
            Some(Err(e)) => say(&format!("friends: no ({e})")),
            None => say("friends: no answer"),
        }
    }
    list(&steam);
    for (asked, public) in [(wanted.lobby, false), (wanted.public_lobby, true)] {
        if asked {
            lobby(&steam, public);
        }
    }
    let ended = steam.end(Duration::from_secs(5));
    say(&format!("ended: {}", yes(ended)));
    Ok(())
}

fn yes(is: bool) -> &'static str {
    if is { "yes" } else { "no" }
}

/// Counts the servers of the list.
fn list(steam: &Steam) {
    say("servers: looking, this takes up to a minute");
    let found = steam.find();
    let (mut addresses, mut players, mut readable) = (0, 0, 0);
    let mut open = 2;
    wait(60, || {
        for news in found.try_iter() {
            let values = match news {
                Found::Server { values, .. } => {
                    addresses += 1;
                    values
                }
                Found::Lobby { values, .. } => {
                    players += 1;
                    values
                }
                Found::LobbiesDone | Found::ServersDone => {
                    open -= 1;
                    continue;
                }
            };
            readable += u32::from(!Listing::read(&values).version.is_empty());
        }
        (open <= 0).then_some(())
    });
    say(&format!(
        "servers: {addresses} with an address, {players} of players, {readable} say their version"
    ));
}

fn example() -> Listing {
    Listing {
        name: "Abyssal check".to_owned(),
        max_players: 1,
        // Nobody can join: there is no server behind it.
        password: true,
        version: abyssal_core::TARGET_GAME_VERSION.to_string(),
        game_mode: "sandbox".to_owned(),
        play_style: "Casual".to_owned(),
        language: "English".to_owned(),
        ..Listing::default()
    }
}

fn lobby(steam: &Steam, public: bool) {
    let who = if public { "everybody" } else { "friends" };
    say(&format!("lobby for {who}: open for ten seconds"));
    let mut lobby = steam.open_lobby(11);
    lobby.tell(public, example().lobby_values());
    std::thread::sleep(Duration::from_secs(10));
    drop(lobby);
    std::thread::sleep(Duration::from_secs(1));
    say(&format!("lobby for {who}: left"));
}

fn serve(library: SteamLibrary) -> anyhow::Result<()> {
    let start_as = ServerStart {
        port: 27015,
        query_port: 27016,
        public: true,
    };
    let version = abyssal_core::TARGET_GAME_VERSION.to_string();
    let steam = start(|| {
        Steam::start(move || Ok(Box::new(Library::server(&library, &start_as, &version)?)))
    })?;
    let listing = example();
    let fields = ServerFields {
        name: listing.name.clone(),
        map: String::new(),
        max_players: listing.max_players,
        password: listing.password,
    };
    steam.publish(fields, listing.server_values());
    say("server: registered as \"Abyssal check\" for a minute; look for it in the original's list");
    std::thread::sleep(Duration::from_secs(60));
    steam.end(Duration::from_secs(5));
    say("server: taken off the list");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_others_can_see_needs_its_own_switch() {
        let empty =
            std::env::temp_dir().join(format!("abyssal-steam-check-{}", std::process::id()));
        std::fs::create_dir_all(&empty).unwrap();
        let folder = empty.to_str().unwrap();
        for wrong in [
            vec![folder, "--lobby"],
            vec![folder, "--friends"],
            vec![folder, "--start", "--server"],
            vec![folder, "--everything"],
            vec!["--start"],
        ] {
            let why = run(&wrong).unwrap_err().to_string();
            assert!(why.starts_with("usage"), "{wrong:?}: {why}");
        }
        let none = run(&[folder, "--start"]).unwrap_err().to_string();
        assert!(none.contains("no Steam library"), "{none}");
        std::fs::remove_dir_all(&empty).unwrap();
    }
}
