// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The buttons at the end of a row: hire, put back, fire; with a reserve bench also the way there and
//! back; and hiring somebody to go on as them.
//!
//! Rules: `docs/specs/campaign-ui/02-crew-hiring.md` §2.3; `docs/specs/net-campaign.md` §7.3.1, §7.4.

use super::*;

/// A button of a row.
struct Button {
    style: &'static str,
    control: Control,
    enabled: bool,
    tip: Option<&'static str>,
    sound: Option<UiSound>,
}

/// Makes the buttons of a row, from the left. `size` is that of one.
pub(super) fn of_row(
    ui: &mut Ui,
    row: NodeId,
    size: [i32; 2],
    list: List,
    p: &Person,
    model: &HiringModel,
    t: &dyn MenuTexts,
) -> Vec<(NodeId, Control)> {
    let buttons = match model.replacing {
        Some(how) => vec![take_over(p, how, model)],
        None => usual(list, p, model),
    };
    let mut made = Vec::new();
    for b in buttons {
        let id = ui.button(
            Some(row),
            Layout::abs(size[0], size[1]),
            "",
            Alignment::CENTER,
            StyleRef::Named(b.style),
        );
        if let Some(sound) = b.sound {
            ui.set_click_sound(id, sound);
        }
        if let Some(tip) = b.tip {
            ui.set_tooltip(id, Some(t.game(tip)));
        }
        ui.set_enabled(id, b.enabled);
        made.push((id, b.control));
    }
    made
}

fn usual(list: List, p: &Person, model: &HiringModel) -> Vec<Button> {
    let may = model.may_hire(p);
    let benches = model.benches;
    let mut out = Vec::new();
    match list {
        List::Candidates => {
            out.push(Button {
                style: "CrewManagementAddButton",
                control: Control::Add,
                enabled: may && !model.full(),
                tip: Some(if model.full() {
                    "canthiremorecharacters"
                } else if benches {
                    "hirebutton.crew"
                } else {
                    "hirebutton"
                }),
                sound: Some(UiSound::Cart),
            });
            if benches {
                out.push(Button {
                    style: "CrewManagementAddAsReserveButton",
                    control: Control::AddToBench,
                    enabled: may,
                    tip: Some("hirebutton.reservebench"),
                    sound: Some(UiSound::Cart),
                });
            }
        }
        List::Pending => {
            if benches {
                let tips = [
                    "ReserveBenchTogglePendingHire.Active",
                    "ReserveBenchTogglePendingHire.Reserve",
                ];
                out.push(switch(p, may, model, tips));
            }
            out.push(Button {
                style: "CrewManagementRemoveButton",
                control: Control::Remove,
                enabled: may,
                tip: None,
                sound: Some(UiSound::Cart),
            });
        }
        List::Crew => {
            if benches {
                let tips = ["ReserveBenchToggle.Active", "ReserveBenchToggle.Reserve"];
                out.push(switch(p, !model.looks_on, model, tips));
            }
            out.push(Button {
                style: "CrewManagementFireButton",
                control: Control::Fire,
                // Somebody in active service has to stay.
                enabled: !model.looks_on && (p.bench || model.crew_size > 1),
                tip: None,
                sound: None,
            });
        }
    }
    out
}

/// The switch between active service and the reserve bench. It looks like what is so now.
fn switch(p: &Person, may: bool, model: &HiringModel, tips: [&'static str; 2]) -> Button {
    Button {
        style: if p.bench {
            "CrewManagementReserveBenchButtonReserve"
        } else {
            "CrewManagementReserveBenchButtonActive"
        },
        control: Control::Bench,
        enabled: may && (!p.bench || !model.full()),
        tip: Some(tips[usize::from(p.bench)]),
        sound: None,
    }
}

fn take_over(p: &Person, how: Replacing, model: &HiringModel) -> Button {
    let can = how.allowed && p.trusted && p.price <= model.balance;
    Button {
        style: "CrewManagementTakeControlButton",
        control: Control::TakeOver,
        enabled: can,
        tip: Some(if can {
            "hireandtakecontrol"
        } else {
            "hireandtakecontroldisabled"
        }),
        sound: Some(UiSound::ConfirmTransaction),
    }
}
