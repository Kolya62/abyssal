// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a client wants the campaign to be: the server command *manage campaign*.
//!
//! Rules: `docs/specs/net-campaign.md` §4.

use super::Place;
use super::trade::{PurchaseLine, SoldLine, StoreLines};
use super::update::{PaidRepairs, RefitState};
use crate::codec::{Codec, Wire, list_u8};
use crate::error::NetResult;

/// The whole state as this client would have it. The server takes from it what the client may
/// change and tells everybody the result; what it does not take needs no answer.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CampaignRequest {
    /// The location the crew is at (only looked at with the debug teleport).
    pub current: Place,
    /// The location to go to.
    pub selected: Place,
    /// The location to be taken to at once.
    pub teleport: Place,
    /// The numbers of the chosen missions.
    pub chosen: Vec<u8>,
    /// Repairs to pay for.
    pub repairs: PaidRepairs,
    /// Crates for buying.
    pub buy_crate: StoreLines<PurchaseLine>,
    /// Crates for selling from the submarine.
    pub sub_sell_crate: StoreLines<PurchaseLine>,
    /// Everything bought this round; what is new in it is paid now.
    pub purchases: StoreLines<PurchaseLine>,
    /// Everything sold this round.
    pub sales: StoreLines<SoldLine>,
    /// New upgrades (not those bought before), and all exchanged items.
    pub refit: RefitState,
}

impl Wire for CampaignRequest {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        self.current.code(c)?;
        self.selected.code(c)?;
        self.teleport.code(c)?;
        list_u8(&mut self.chosen, 8, c)?;
        self.repairs.code(c)?;
        self.buy_crate.code(c)?;
        self.sub_sell_crate.code(c)?;
        self.purchases.code(c)?;
        self.sales.code(c)?;
        self.refit.code(c)?;
        if C::READING {
            self.check()?;
        }
        Ok(())
    }
}

impl CampaignRequest {
    /// Refuses what no honest client sends.
    fn check(&self) -> NetResult<()> {
        self.buy_crate.check()?;
        self.sub_sell_crate.check()?;
        self.purchases.check()?;
        self.sales.check()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bitstream::BitReader;
    use crate::campaign::testing::{bytes_of, round_trip};
    use crate::campaign::trade::{Quantity, StoreGoods};
    use crate::campaign::update::{SwapLine, UpgradeLine};
    use crate::codec::read_wire;

    fn purchases(items: &[&str]) -> StoreLines<PurchaseLine> {
        StoreLines(vec![StoreGoods {
            store: "s".to_owned(),
            lines: items
                .iter()
                .map(|item| PurchaseLine {
                    item: (*item).to_owned(),
                    immediate: true,
                    quantity: Quantity(100),
                })
                .collect(),
        }])
    }

    #[test]
    fn a_full_request_round_trips() {
        round_trip(&CampaignRequest {
            current: Place(Some(1)),
            selected: Place(Some(2)),
            teleport: Place(None),
            chosen: vec![0, 3],
            repairs: PaidRepairs {
                hull: false,
                items: true,
                shuttles: false,
            },
            buy_crate: purchases(&["a"]),
            sub_sell_crate: purchases(&["b"]),
            purchases: purchases(&["a", "b"]),
            sales: StoreLines(vec![StoreGoods {
                store: "s".to_owned(),
                lines: vec![SoldLine::default(), SoldLine::default()],
            }]),
            refit: RefitState {
                upgrades: vec![UpgradeLine {
                    upgrade: "u".to_owned(),
                    category: "c".to_owned(),
                    level: 1,
                }],
                swaps: vec![SwapLine {
                    item: 9,
                    replacement: "coilgun".to_owned(),
                }],
            },
        });
    }

    #[test]
    fn an_empty_request_byte_by_byte() {
        let request = CampaignRequest {
            selected: Place(Some(2)),
            repairs: PaidRepairs {
                hull: true,
                items: true,
                shuttles: false,
            },
            ..CampaignRequest::default()
        };
        // Three places, no mission, three flags; then four lists and two counts, all empty.
        let mut bytes = vec![0xFF, 0xFF, 2, 0, 0xFF, 0xFF, 0, 0b011];
        bytes.extend([0; 8]);
        assert_eq!(bytes_of(&request), bytes);
        round_trip(&request);
    }

    #[test]
    fn the_same_item_twice_is_refused() {
        let bytes = bytes_of(&CampaignRequest {
            purchases: purchases(&["a", "a"]),
            ..CampaignRequest::default()
        });
        assert!(read_wire::<CampaignRequest>(&mut BitReader::new(&bytes)).is_err());
    }
}
