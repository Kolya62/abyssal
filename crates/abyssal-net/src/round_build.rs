// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Building the round a `Startgame` message describes, on either side.
//!
//! Rules: `docs/specs/net-round-start.md` §7, `docs/specs/net-campaign.md` §13.3. It takes seconds
//! and blocks, so it belongs on a thread of its own.

use std::path::PathBuf;
use std::sync::Arc;

use abyssal_content::jobs::Team;
use abyssal_content::missions::MissionPrefab;
use abyssal_content::missions::prefab::RespawnMode;
use abyssal_sim::sim::info::SpawnPoint;
use abyssal_sim::sim::net::NetRole;
use abyssal_sim::{EntityId, Simulation};
use abyssal_world::flow::JobContext;
use abyssal_world::map::LevelType;
use abyssal_world::round::{
    CampaignPlan, DuelSetup, LevelPlace, MultiplayerRound, MultiplayerSetup, NetCampaign,
    RoundContent, Side, build_campaign_round, build_multiplayer_round,
};
use abyssal_world::services::refit::swaps;
use abyssal_world::session::GameSession;

use crate::bridge::missions::{limb_healths, receive_missions, shapes, shapes_with};
use crate::client_round::ClientRound;
use crate::client_session::BuiltChecks;
use crate::duel::is_duel;
use crate::event_queue::EventTimes;
use crate::finalize_tail::{ActiveOrder, FinalizeTail};
use crate::mission_messages::MissionShape;
use crate::respawn::{RespawnRules, Schedule, Shuttle};
use crate::round_messages::{
    CampaignRoundStart, RoundFinalize, RoundSource, SingleRound, StartGame, SubRef,
    level_checks_in_wire_order,
};
use crate::server_missions::ServerMissions;
use crate::server_round::{Destination, ServerRound, Side as TeamSide};
use crate::server_watch::Watch;
use crate::sub_list::SubList;

/// The missions of a round: in the order of the finalize message, if it is there.
fn mission_prefabs(
    content: &RoundContent,
    single: &SingleRound,
    finalize: Option<&RoundFinalize>,
) -> Result<Vec<Arc<MissionPrefab>>, String> {
    let all = &content.map.missions.prefabs;
    let mut missions = { single.missions.iter() }
        .map(|id| {
            let known = all.iter().find(|p| p.numeric_id == *id);
            { known.cloned() }.ok_or_else(|| format!("this machine does not have mission {id:#x}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if let Some(order) = finalize.map(|f| &f.missions) {
        let place = |p: &Arc<MissionPrefab>| {
            { order.iter() }.position(|m| m.eq_ignore_ascii_case(&p.identifier))
        };
        if order.len() != missions.len() || missions.iter().any(|p| place(p).is_none()) {
            return Err(format!("the server plays other missions: {order:?}"));
        }
        missions.sort_by_key(place);
    }
    Ok(missions)
}

/// Reads the end of the finalize message `start` has with it, and how its missions are laid out. Only
/// for a lobby round: a campaign's message does not say which missions there are.
pub fn read_tail(
    content: &RoundContent,
    start: &StartGame,
) -> Result<(FinalizeTail, Vec<MissionShape>), String> {
    let RoundSource::Single(single) = &start.source else {
        return Err("only the campaign's map tells which missions the round has".to_owned());
    };
    let missions = mission_prefabs(content, single, start.finalize.as_ref())?;
    let shapes = shapes(content, &missions).map_err(|e| e.to_string())?;
    Ok((tail_of(content, &shapes, start)?, shapes))
}

/// What the server's missions brought.
fn tail_of(
    content: &RoundContent,
    shapes: &[MissionShape],
    start: &StartGame,
) -> Result<FinalizeTail, String> {
    let finalize = start.finalize.as_ref();
    let finalize = finalize.ok_or("the server has not told of its missions")?;
    let limbs = limb_healths(content);
    FinalizeTail::read(&finalize.tail, shapes, &limbs).map_err(|e| {
        let names = &finalize.missions;
        format!("the data of the missions {names:?} cannot be read: {e}")
    })
}

/// What a round of a campaign is built from beside the start message.
#[derive(Debug, Clone)]
pub struct Lent {
    /// This machine's copy of the campaign.
    pub session: Box<GameSession>,
    /// The respawn shuttle of the lobby: the message does not name it.
    pub shuttle: SubRef,
}

/// A round one side has built, with what both sides compare.
#[derive(Debug)]
pub struct NetRound {
    /// The round.
    pub round: MultiplayerRound,
    /// The values the other side must have too.
    pub checks: BuiltChecks,
    /// The orders that hold already.
    pub orders: Vec<ActiveOrder>,
}

/// Who builds a round.
#[derive(Debug, Clone, Copy)]
pub struct Builder {
    /// The side.
    pub side: Side,
    /// How many play; only a server needs to know.
    pub players: usize,
    /// Feeds the random numbers of this side alone.
    pub seed: u32,
}

/// Builds the round of `start`. `lent` is needed for a round of a campaign; `shared` as in
/// [`build_multiplayer_round`].
pub fn build_round(
    content: &RoundContent,
    subs: &SubList,
    start: &StartGame,
    builder: Builder,
    lent: Option<Lent>,
    shared: &mut dyn FnMut(&Simulation),
) -> Result<NetRound, String> {
    let (mut round, told) = match &start.source {
        RoundSource::Single(single) => lobby_round(content, subs, (start, single), builder, shared),
        RoundSource::Campaign(campaign) => {
            let lent = lent.ok_or("this machine does not have the campaign")?;
            campaign_round(content, subs, (start, campaign), builder, lent, shared)
        }
    }?;
    round.round.sim.set_net_role(match builder.side {
        Side::Server => NetRole::Server,
        Side::Client => NetRole::Client,
    });
    // In a round between teams each side has its own already.
    if round.round.sim.duel().is_none() {
        let main = round.round.info.main_sub;
        round.round.sim.claim_submarines(main, Team::Team1);
    }
    if let Some(told) = &told {
        receive_missions(content, &mut round.round, &told.missions);
    }
    if round.round.session.is_some() {
        // Both sides name the items to exchange alike, and reading the submarine takes its time.
        swaps::prepare(&mut round.round.view(), content);
    }
    let level = round.round.level.level.as_deref();
    Ok(NetRound {
        checks: BuiltChecks {
            sub: round.sub_check,
            level: level.map_or([0; 19], |l| level_checks_in_wire_order(&l.checks)),
        },
        orders: told.and_then(|t| t.orders).unwrap_or_default(),
        round,
    })
}

type Told = Option<FinalizeTail>;

fn find<'a>(subs: &'a SubList, wanted: &SubRef) -> Result<&'a crate::sub_list::ListedSub, String> {
    let name = &wanted.name;
    { subs.find(wanted) }
        .ok_or_else(|| format!("this machine does not have the submarine \"{name}\""))
}

/// The file of the respawn shuttle, if the round uses one.
fn shuttle_file(
    subs: &SubList,
    start: &StartGame,
    shuttle: &SubRef,
) -> Result<Option<PathBuf>, String> {
    if start.settings.using_shuttle && start.settings.respawn_allowed {
        find(subs, shuttle).map(|s| Some(s.info.path.clone()))
    } else {
        Ok(None)
    }
}

fn last_id(told: &Told) -> Option<EntityId> {
    told.as_ref().and_then(FinalizeTail::last_id).map(EntityId)
}

fn lobby_round(
    content: &RoundContent,
    subs: &SubList,
    (start, single): (&StartGame, &SingleRound),
    builder: Builder,
    shared: &mut dyn FnMut(&Simulation),
) -> Result<(MultiplayerRound, Told), String> {
    let missions = mission_prefabs(content, single, start.finalize.as_ref())?;
    // A client builds a round with missions only when the server has told what they brought.
    let told = if builder.side == Side::Client && (!missions.is_empty() || start.finalize.is_some())
    {
        let shapes = shapes(content, &missions).map_err(|e| e.to_string())?;
        Some(tail_of(content, &shapes, start)?)
    } else {
        None
    };
    let duel = if is_duel(&start.mode) {
        // Without a wish of its own the second team has the same submarine.
        let enemy = single.enemy_sub.as_ref().unwrap_or(&single.sub);
        let rules = &single.rules;
        Some(DuelSetup {
            enemy_sub: find(subs, enemy)?.info.path.clone(),
            monsters: rules.monsters,
            wrecks: rules.wrecks,
            stun_resist: rules.stun_resist,
            respawning: start.settings.respawn_allowed,
            win_score: rules.win_score,
            track: rules.track,
            outpost: rules.outpost.clone(),
        })
    } else {
        None
    };
    let setup = MultiplayerSetup {
        sub: find(subs, &single.sub)?.info.path.clone(),
        shuttle: shuttle_file(subs, start, &single.shuttle)?,
        game_mode: start.mode.clone(),
        seed: start.seed,
        level_seed: single.level_seed.clone(),
        difficulty: single.difficulty,
        biome: single.biome.clone(),
        unsynced_seed: builder.seed,
        side: builder.side,
        players: builder.players,
        missions,
        duel,
        perks: single.rules.perks.clone(),
        exchanges: start.exchanges.clone(),
        mission_ids: last_id(&told),
    };
    let round = build_multiplayer_round(content, &setup, &JobContext::detached(), shared);
    Ok((round.map_err(|e| e.to_string())?, told))
}

fn campaign_round(
    content: &RoundContent,
    subs: &SubList,
    (start, campaign): (&StartGame, &CampaignRoundStart),
    builder: Builder,
    lent: Lent,
    shared: &mut dyn FnMut(&Simulation),
) -> Result<(MultiplayerRound, Told), String> {
    let Lent {
        mut session,
        shuttle,
    } = lent;
    let index = |i: i32| usize::try_from(i).ok();
    let place = LevelPlace {
        location: index(campaign.next_location),
        connection: index(campaign.next_connection),
        selected: index(campaign.selected_location),
        mirror: campaign.mirror_level,
    };
    place.select(&mut session)?;
    let mut plan = CampaignPlan::new(content, *session);
    let told = match builder.side {
        Side::Server => None,
        Side::Client => {
            // Neither the order of the missions nor what they brought follows from the map.
            if let Some(finalize) = &start.finalize {
                plan.follow(&finalize.missions)?;
            }
            let shapes = shapes_with(plan.missions(), plan.target_counts());
            Some(tail_of(content, &shapes, start)?)
        }
    };
    let net = NetCampaign {
        side: builder.side,
        seed: start.seed,
        shuttle: if plan.is_outpost() {
            None
        } else {
            shuttle_file(subs, start, &shuttle)?
        },
        mission_ids: last_id(&told),
        players: builder.players,
    };
    let round = build_campaign_round(content, plan, &net, &JobContext::detached(), shared);
    Ok((round.map_err(|e| e.to_string())?, told))
}

/// Builds a client's round and what the session needs to run it. `lent`:
/// [`crate::client_session::ClientSession::lend_campaign`].
pub fn build_client_round(
    content: &Arc<RoundContent>,
    subs: &SubList,
    start: &StartGame,
    seed: u32,
    lent: Option<Lent>,
) -> Result<(MultiplayerRound, ClientRound, BuiltChecks), String> {
    let builder = Builder {
        side: Side::Client,
        players: 1,
        seed,
    };
    let mut built = build_round(content, subs, start, builder, lent, &mut |_| {})?;
    built.round.round.campaign.content = Some(Arc::clone(content));
    let mut round = ClientRound::new(Arc::clone(content), &built.round.round, built.round.shuttle)
        .with_rivals(&built.round.round, built.round.rivals.shuttle)
        .with_exchanges(&built.round.exchanges);
    // Who joins later hears of the orders that still hold.
    round.set_orders(built.orders);
    Ok((built.round, round, built.checks))
}

/// The work of building a server's round
/// ([`crate::server_session::ServerSession::round_job`]).
#[derive(Debug)]
pub struct ServerRoundJob {
    /// The content.
    pub content: Arc<RoundContent>,
    /// This machine's submarines.
    pub subs: SubList,
    /// What the clients have been told.
    pub start: Box<StartGame>,
    /// How many begin it.
    pub players: usize,
    /// When players come back.
    pub respawn: RespawnRules,
    /// How long clients may take.
    pub times: EventTimes,
    /// Feeds the server's own random numbers.
    pub seed: u32,
    /// The campaign, for a round of one.
    pub lent: Option<Lent>,
}

/// A server's round and what the session needs to run it.
pub type BuiltServerRound = (MultiplayerRound, ServerRound, BuiltChecks);

impl ServerRoundJob {
    /// Builds the round.
    pub fn run(self) -> Result<BuiltServerRound, String> {
        let Self {
            content,
            subs,
            start,
            players,
            respawn,
            times,
            seed,
            lent,
        } = self;
        let campaign = lent.is_some();
        let mut watch = Watch::new(Arc::clone(&content));
        let builder = Builder {
            side: Side::Server,
            players,
            seed,
        };
        let mut built = build_round(&content, &subs, &start, builder, lent, &mut |sim| {
            watch.know(sim);
        })?;
        watch.set_round(&built.round.round);
        watch.tell_exchanges(&built.round.exchanges.done);
        let info = &built.round.round;
        let level = info.level.level.as_deref();
        // A campaign's round ends by its own rules, and two teams do not travel.
        let duel = info.sim.duel().is_some();
        let destination = if campaign || duel {
            Destination::default()
        } else {
            // In an outpost level the outpost is where one starts, and its end is nowhere: it can
            // lie so close that the round would be over at once.
            let place = info.campaign.level.data.as_ref();
            let at_outpost = place.is_some_and(|d| d.level_type == LevelType::Outpost)
                && info.level.start_outpost.is_some();
            Destination {
                outpost: info.level.end_outpost,
                exit: level
                    .filter(|_| !at_outpost)
                    .map(|l| [l.end.x as f32, l.end.y as f32]),
            }
        };
        // Some missions let nobody come back.
        let mid_round = start.settings.respawn_mode == RespawnMode::MidRound as u8;
        // In a campaign it depends on the player who does (net-campaign.md §14.3).
        let respawn = RespawnRules {
            allowed: (respawn.allowed || mid_round || campaign) && start.settings.respawn_allowed,
            ..respawn
        };
        let round = ServerRound::new(
            Arc::clone(&content),
            watch,
            info.info.main_sub,
            destination,
            times,
            sides(&content, &built.round, respawn),
            seed,
        );
        let round = round
            .with_missions(ServerMissions::new(&content, info))
            .with_crew(
                built.round.round.info.crew.clone(),
                built.round.saved_ids.take(),
            );
        let round = if campaign { round.in_campaign() } else { round };
        built.round.round.campaign.content = Some(content);
        Ok((built.round, round, built.checks))
    }
}

/// The teams of a round that has just been built.
fn sides(content: &RoundContent, built: &MultiplayerRound, rules: RespawnRules) -> Vec<TeamSide> {
    let round = &built.round;
    let main = round.info.main_sub;
    let side = |team, home: Option<usize>, points: &[SpawnPoint], shuttle: Option<usize>| {
        let second = team == Team::Team2;
        let shuttle = shuttle.and_then(|sub| Shuttle::new(content, round, sub, second));
        TeamSide {
            team,
            home,
            place: home.unwrap_or(main),
            points: points.to_vec(),
            later: if home.is_none() {
                points.to_vec()
            } else {
                built.later_points.clone()
            },
            respawn: Schedule::new(rules, shuttle.is_some()),
            shuttle,
        }
    };
    let rivals = &built.rivals;
    // Both teams have a submarine, or none has.
    let aboard = round.sim.duel().is_none() || rivals.sub.is_some();
    let first = aboard.then_some(main);
    let mut all = vec![side(Team::Team1, first, &built.crew_points, built.shuttle)];
    if round.sim.duel().is_some() {
        let points = &rivals.crew_points;
        all.push(side(Team::Team2, rivals.sub, points, rivals.shuttle));
    }
    all
}

/// Builds a server's round outside a campaign: [`ServerRoundJob`] with these parts.
pub fn build_server_round(
    content: &Arc<RoundContent>,
    subs: &SubList,
    start: &StartGame,
    players: usize,
    respawn: RespawnRules,
    times: EventTimes,
    seed: u32,
) -> Result<BuiltServerRound, String> {
    let job = ServerRoundJob {
        content: Arc::clone(content),
        subs: subs.clone(),
        start: Box::new(start.clone()),
        players,
        respawn,
        times,
        seed,
        lent: None,
    };
    job.run()
}
