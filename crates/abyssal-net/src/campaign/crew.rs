// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The crew's bots: hiring, renaming, firing, the reserve bench, and becoming one of them; and the
//! recipes the crew learns.
//!
//! Rules: `docs/specs/net-campaign.md` §7, §10. A person is named by the id of their character info.

use crate::character_events::CharacterInfoState;
use crate::codec::{Codec, Wire, list_u16, wire_struct};
use crate::error::NetResult;

/// The fewest bits a character info takes: its fixed fields and empty texts and lists.
const INFO_BITS: usize = 296;

wire_struct! {
    /// Somebody who is to be hired once it is confirmed.
    pub struct PendingHire {
        /// Who.
        pub info: u16,
        /// They go to the reserve bench, not into active service.
        pub reserve: bool,
    }
}

/// The people to be hired.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PendingHires(pub Vec<PendingHire>);

impl Wire for PendingHires {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        list_u16(&mut self.0, 17, c)
    }
}

wire_struct! {
    /// Somebody gets another name.
    pub struct Renaming {
        /// Who.
        pub info: u16,
        /// The new name.
        pub name: String,
        /// They are in the crew already (else a candidate).
        pub in_crew: bool,
    }
}

wire_struct! {
    /// What a client does at the desk for the crew (`Crew`, client to server).
    pub struct CrewRequest {
        /// The whole list of those to be hired, if it has changed.
        pub pending: Option<PendingHires>,
        /// Hire everybody on the list.
        pub hire: bool,
        /// Rename somebody.
        pub rename: Option<Renaming>,
        /// Fire somebody.
        pub fire: Option<u16>,
    }
}

wire_struct! {
    /// Somebody who can be hired.
    pub struct Candidate {
        /// The character.
        pub info: CharacterInfoState,
        /// What they cost.
        pub salary: i32,
    }
}

wire_struct! {
    /// A crew member who has been renamed.
    pub struct Renamed {
        /// Who.
        pub info: u16,
        /// The new name.
        pub name: String,
    }
}

/// Everything about the crew's bots (`Crew`, server to client).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CrewState {
    /// The client may tell the player about new members.
    pub notify: bool,
    /// Who can be hired here.
    pub candidates: Vec<Candidate>,
    /// Who is to be hired.
    pub pending: PendingHires,
    /// The bots in active service.
    pub crew: Vec<CharacterInfoState>,
    /// The bots on the reserve bench.
    pub reserve: Vec<CharacterInfoState>,
    /// Who has just been renamed.
    pub renamed: Option<Renamed>,
    /// Who has just been fired.
    pub fired: Option<u16>,
}

impl Wire for CrewState {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        c.bool(&mut self.notify)?;
        list_u16(&mut self.candidates, INFO_BITS + 32, c)?;
        self.pending.code(c)?;
        list_u16(&mut self.crew, INFO_BITS, c)?;
        list_u16(&mut self.reserve, INFO_BITS, c)?;
        self.renamed.code(c)?;
        self.fired.code(c)
    }
}

wire_struct! {
    /// A client moves a bot between active service and the reserve bench (`ToggleReserveBench`).
    pub struct ReserveToggle {
        /// Who.
        pub info: u16,
        /// They are not hired yet.
        pub pending: bool,
    }
}

wire_struct! {
    /// A client whose character is dead for good goes on as this bot (`Takeoverbot`).
    pub struct BotTakeover {
        /// Who.
        pub info: u16,
    }
}

wire_struct! {
    /// What a client whose character has died wants (`ReadyToSpawn`).
    pub struct SpawnChoice {
        /// Only watch.
        pub spectate: bool,
        /// Wait for the next round instead of coming back at a price.
        pub wait: bool,
    }
}

wire_struct! {
    /// The crew can make another item (`Unlockrecipe`, server to client).
    pub struct RecipeUnlocked {
        /// The team.
        pub team: u8,
        /// The item.
        pub item: String,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::campaign::testing::{bytes_of, refuses, round_trip};
    use crate::character_events::JobState;

    fn person(id: u16) -> CharacterInfoState {
        CharacterInfoState {
            id,
            name: "Somebody".to_owned(),
            job: Some(JobState {
                job: 0xABCD,
                variant: 1,
                skills: Vec::new(),
            }),
            ..CharacterInfoState::default()
        }
    }

    #[test]
    fn the_least_a_person_takes() {
        let bytes = bytes_of(&CharacterInfoState::default());
        assert_eq!(bytes.len() * 8, INFO_BITS);
    }

    #[test]
    fn a_request_byte_by_byte() {
        let request = CrewRequest {
            pending: Some(PendingHires(vec![PendingHire {
                info: 1,
                reserve: true,
            }])),
            hire: false,
            rename: None,
            fire: Some(2),
        };
        // The flag; the count 1, the id 1 and its flag, no hiring, no name, a firing, the id 2.
        assert_eq!(
            bytes_of(&request),
            [1 | 1 << 1, 0, 1 << 1, 0, 1 << 1 | 1 << 4 | 1 << 6, 0, 0]
        );
        round_trip(&request);
        assert_eq!(bytes_of(&CrewRequest::default()), [0]);
        round_trip(&CrewRequest {
            hire: true,
            rename: Some(Renaming {
                info: 5,
                name: "Имя".to_owned(),
                in_crew: true,
            }),
            ..CrewRequest::default()
        });
    }

    #[test]
    fn the_state_of_the_crew() {
        round_trip(&CrewState {
            notify: true,
            candidates: vec![Candidate {
                info: person(1),
                salary: 1200,
            }],
            pending: PendingHires(vec![PendingHire {
                info: 1,
                reserve: false,
            }]),
            crew: vec![person(2), person(3)],
            reserve: vec![person(4)],
            renamed: Some(Renamed {
                info: 2,
                name: "x".to_owned(),
            }),
            fired: Some(9),
        });
        // Nobody anywhere: a flag, four counts and two flags.
        let nobody = CrewState {
            notify: true,
            ..CrewState::default()
        };
        assert_eq!(bytes_of(&nobody), [1, 0, 0, 0, 0, 0, 0, 0, 0]);
        round_trip(&nobody);
        // More people than the message could hold.
        refuses::<CrewState>(&[0, 0x04, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn short_messages() {
        let toggle = ReserveToggle {
            info: 0x0201,
            pending: true,
        };
        assert_eq!(bytes_of(&toggle), [1, 2, 1]);
        round_trip(&toggle);
        assert_eq!(bytes_of(&BotTakeover { info: 7 }), [7, 0]);
        round_trip(&BotTakeover { info: 7 });
        let choice = SpawnChoice {
            spectate: false,
            wait: true,
        };
        assert_eq!(bytes_of(&choice), [0b10]);
        round_trip(&choice);
        let recipe = RecipeUnlocked {
            team: 1,
            item: "ab".to_owned(),
        };
        assert_eq!(bytes_of(&recipe), [1, 2, b'a', b'b']);
        round_trip(&recipe);
    }
}
