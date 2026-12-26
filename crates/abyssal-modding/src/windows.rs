// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The windows of mods (`docs/specs/lua-mods.md` §11): what scripts have built, apart from any language
//! and from the interface that draws it. The interface reads what is new here, and tells what the
//! player does.

/// A control, by the order in which they were made. Numbers are not used twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WidgetId(pub u32);

/// What a control is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A panel.
    Frame,
    /// Puts its children beside or below one another.
    Group {
        /// Beside one another.
        horizontal: bool,
    },
    /// A text.
    Text,
    /// A button.
    Button,
    /// A box to tick.
    TickBox,
    /// A slider or a scroll bar.
    Slider,
    /// A list that scrolls. Its content is a control of its own.
    List,
    /// What a list shows.
    Content,
    /// A place to type in; with `wrap` it has several lines.
    TextBox,
    /// A number to type in or to change with two buttons.
    Number,
    /// A list of which one line is chosen, folded up.
    DropDown,
    /// A picture of the game's own style.
    Image,
    /// A question over everything else. Its buttons are controls of their own.
    MessageBox,
    /// One a mod has written itself: a bare frame, and what it draws comes with each picture.
    Own,
    /// A button of one.
    BoxButton,
    /// A part of the game's own pause menu.
    PauseMenu,
}

/// Where a control lies in the one around it.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    /// Its size as a part of the control around it.
    pub relative: [f32; 2],
    /// Its size in pixels instead.
    pub absolute: Option<[i32; 2]>,
    /// The name of the point of the outer control it hangs on, `TopLeft` for example.
    pub anchor: String,
    /// The name of its own point that lies there; `None`: the same.
    pub pivot: Option<String>,
    /// A shift, as a part of the outer control.
    pub offset: [f32; 2],
    /// A shift in pixels.
    pub shift: [i32; 2],
    /// The least size in pixels.
    pub min: Option<[i32; 2]>,
    /// The largest size in pixels.
    pub max: Option<[i32; 2]>,
}

impl Default for Place {
    fn default() -> Self {
        Self {
            relative: [1.0, 1.0],
            absolute: None,
            anchor: "TopLeft".to_owned(),
            pivot: None,
            offset: [0.0; 2],
            shift: [0; 2],
            min: None,
            max: None,
        }
    }
}

/// What the player has done to a control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Deed {
    /// Clicked it.
    Clicked,
    /// Ticked or unticked it.
    Ticked,
    /// Moved it.
    Moved,
    /// Typed something.
    Typed,
    /// Pressed Enter in a line.
    Entered,
    /// Began to type in it.
    Focused,
    /// Chose a line of it.
    Chosen,
}

/// How the text of a control lies on the screen, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Writing {
    /// The size of the whole text.
    pub size: [f32; 2],
    /// The height of a line.
    pub line: f32,
    /// The top of the caret.
    pub caret: f32,
}

impl Default for Writing {
    fn default() -> Self {
        Self {
            size: [0.0; 2],
            line: 18.0,
            caret: 0.0,
        }
    }
}

/// A control.
#[derive(Debug, Clone, PartialEq)]
pub struct Widget<F> {
    /// What it is.
    pub kind: Kind,
    /// The one around it; `None`: the screen.
    pub parent: Option<WidgetId>,
    /// Those in it, in their order.
    pub children: Vec<WidgetId>,
    /// Where it lies.
    pub place: Place,
    /// The name of its style; `None`: that of its kind.
    pub style: Option<String>,
    /// Its text.
    pub text: String,
    /// What stands above the text of a message box.
    pub title: String,
    /// The name of the font.
    pub font: Option<String>,
    /// The name of the place of the text.
    pub align: String,
    /// The text goes on in the next line.
    pub wrap: bool,
    /// The colour of the text.
    pub text_color: Option<[u8; 4]>,
    /// Its own colour.
    pub color: Option<[u8; 4]>,
    /// What is shown when the mouse is on it.
    pub tooltip: Option<String>,
    /// The player can use it.
    pub enabled: bool,
    /// It is shown.
    pub visible: bool,
    /// It is ticked.
    pub ticked: bool,
    /// Where a slider stands, from 0 to 1.
    pub value: f32,
    /// What the ends of a slider mean.
    pub range: [f32; 2],
    /// A slider goes in steps of this size, as a part of the whole; a number in steps as large as this.
    pub step: f32,
    /// How many digits a number shows behind the point.
    pub decimals: usize,
    /// The lines to choose from.
    pub entries: Vec<String>,
    /// The chosen one.
    pub chosen: Option<usize>,
    /// The space between the children of a group, as a part of its size and in pixels.
    pub spacing: (f32, i32),
    /// The children of a group fill it.
    pub stretch: bool,
    /// What is called when the player does something.
    pub deeds: Vec<(Deed, F)>,
    /// Where and how large it is on the screen, as far as the interface has said it.
    pub shown: Option<[i32; 4]>,
    /// How large its text is, how high one line, and where the caret is, as the interface has said.
    pub writing: Writing,
}

impl<F> Widget<F> {
    /// A control with nothing set.
    #[must_use]
    pub fn new(kind: Kind, parent: Option<WidgetId>, place: Place) -> Self {
        let align = match kind {
            Kind::Button => "Center",
            _ => "CenterLeft",
        };
        Self {
            kind,
            parent,
            children: Vec::new(),
            place,
            style: None,
            text: String::new(),
            title: String::new(),
            font: None,
            align: align.to_owned(),
            wrap: false,
            text_color: None,
            color: None,
            tooltip: None,
            enabled: true,
            visible: true,
            ticked: false,
            value: 0.0,
            range: [0.0, 1.0],
            step: 0.0,
            decimals: 1,
            entries: Vec::new(),
            chosen: None,
            spacing: (0.0, 0),
            stretch: false,
            deeds: Vec::new(),
            shown: None,
            writing: Writing::default(),
        }
    }

    /// What a slider says: its place between the ends of its range.
    #[must_use]
    pub fn reading(&self) -> f32 {
        self.range[0] + self.value * (self.range[1] - self.range[0])
    }

    /// By how much a button changes a number: by its step, else by a hundredth of the range, which is
    /// rounded the more the longer the range is.
    // Matches original behaviour: the steps of number boxes.
    #[must_use]
    pub fn number_step(&self) -> f32 {
        if self.step > 0.0 {
            return self.step;
        }
        let [min, max] = self.range;
        let part = ((max - min - 10.0) / 990.0).clamp(0.0, 1.0);
        let digits = 10.0_f32.powi((3.0 - 3.0 * part) as i32);
        let step = min + (max - min) * 0.01;
        ((step * digits).round() / digits).clamp(0.1, 1000.0)
    }

    /// A number as its box shows it.
    #[must_use]
    pub fn number_text(&self) -> String {
        format!("{:.*}", self.decimals.min(6), self.value)
    }

    /// Where a slider has to stand to say something.
    #[must_use]
    pub fn place_of(&self, reading: f32) -> f32 {
        let length = self.range[1] - self.range[0];
        if length == 0.0 {
            0.0
        } else {
            ((reading - self.range[0]) / length).clamp(0.0, 1.0)
        }
    }
}

/// The parts of the pause menu scripts reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PauseMenu {
    /// The whole menu.
    pub root: WidgetId,
    /// The column of buttons.
    pub list: WidgetId,
}

/// All controls of mods.
#[derive(Debug, Clone)]
pub struct Windows<F> {
    widgets: std::collections::BTreeMap<WidgetId, Widget<F>>,
    next: u32,
    /// What the interface has not seen yet.
    changed: std::collections::BTreeSet<WidgetId>,
    /// And whether they were in the pause menu.
    removed: Vec<(WidgetId, bool)>,
    pause: Option<PauseMenu>,
    /// A script wants the pause menu opened or closed.
    pub toggle_pause: bool,
    /// The size of the screen.
    pub screen: [i32; 2],
}

impl<F> Default for Windows<F> {
    fn default() -> Self {
        Self {
            widgets: std::collections::BTreeMap::new(),
            next: 0,
            changed: std::collections::BTreeSet::new(),
            removed: Vec::new(),
            pause: None,
            toggle_pause: false,
            screen: [1920, 1080],
        }
    }
}

impl<F: Clone> Windows<F> {
    /// Adds a control.
    pub fn add(&mut self, widget: Widget<F>) -> WidgetId {
        let id = WidgetId(self.next);
        self.next += 1;
        if let Some(parent) = widget.parent.and_then(|p| self.widgets.get_mut(&p)) {
            parent.children.push(id);
        }
        self.widgets.insert(id, widget);
        self.changed.insert(id);
        id
    }

    /// A control.
    #[must_use]
    pub fn get(&self, id: WidgetId) -> Option<&Widget<F>> {
        self.widgets.get(&id)
    }

    /// A control that a script changes.
    pub fn change(&mut self, id: WidgetId) -> Option<&mut Widget<F>> {
        let widget = self.widgets.get_mut(&id)?;
        self.changed.insert(id);
        Some(widget)
    }

    /// A control that the interface changes: it knows of it.
    pub fn note(&mut self, id: WidgetId) -> Option<&mut Widget<F>> {
        self.widgets.get_mut(&id)
    }

    /// Removes a control with everything in it; gives back what its deeds called.
    pub fn remove(&mut self, id: WidgetId) -> Vec<F> {
        let mut functions = Vec::new();
        let in_menu = self.in_pause_menu(id);
        let Some(widget) = self.widgets.remove(&id) else {
            return functions;
        };
        if let Some(parent) = widget.parent.and_then(|p| self.widgets.get_mut(&p)) {
            parent.children.retain(|c| *c != id);
        }
        self.changed.remove(&id);
        self.removed.push((id, in_menu));
        functions.extend(widget.deeds.into_iter().map(|(_, f)| f));
        for child in widget.children {
            // Its outer one is gone already.
            let at = self.removed.len();
            functions.extend(self.remove(child));
            { self.removed.iter_mut().skip(at) }.for_each(|r| r.1 = in_menu);
        }
        functions
    }

    /// The content of a list, or the control itself.
    #[must_use]
    pub fn content(&self, id: WidgetId) -> WidgetId {
        let list = self.widgets.get(&id).filter(|w| w.kind == Kind::List);
        list.and_then(|w| w.children.first()).copied().unwrap_or(id)
    }

    /// Sets what to call when the player does something; gives back what was called before.
    pub fn set_deed(&mut self, id: WidgetId, deed: Deed, function: Option<F>) -> Option<F> {
        let deeds = &mut self.widgets.get_mut(&id)?.deeds;
        let old = { deeds.iter() }
            .position(|(d, _)| *d == deed)
            .map(|i| deeds.remove(i).1);
        deeds.extend(function.map(|f| (deed, f)));
        old
    }

    /// What to call when the player does something.
    #[must_use]
    pub fn deed(&self, id: WidgetId, deed: Deed) -> Option<F> {
        let widget = self.widgets.get(&id)?;
        { widget.deeds.iter() }
            .find(|(d, _)| *d == deed)
            .map(|(_, f)| f.clone())
    }

    /// The pause menu, while it is open.
    #[must_use]
    pub fn pause_menu(&self) -> Option<PauseMenu> {
        self.pause
    }

    /// The pause menu has opened: makes the controls that stand for it. The column of buttons lies where
    /// scripts look for it: the first in the second.
    pub fn open_pause_menu(&mut self) -> Vec<F> {
        let old = self.close_pause_menu();
        let make = |parent| Widget::new(Kind::PauseMenu, parent, Place::default());
        let root = self.add(make(None));
        self.add(make(Some(root)));
        let inner = self.add(make(Some(root)));
        let list = self.add(make(Some(inner)));
        self.pause = Some(PauseMenu { root, list });
        old
    }

    /// The pause menu has closed: what scripts have put into it is gone.
    pub fn close_pause_menu(&mut self) -> Vec<F> {
        self.pause
            .take()
            .map_or_else(Vec::new, |p| self.remove(p.root))
    }

    /// Whether a control is in the pause menu, not in a window of its own. A question asked while the menu is open
    /// belongs to it.
    #[must_use]
    pub fn in_pause_menu(&self, mut id: WidgetId) -> bool {
        let Some(menu) = self.pause else {
            return false;
        };
        loop {
            if id == menu.root {
                return true;
            }
            let Some(widget) = self.widgets.get(&id) else {
                return false;
            };
            match widget.parent {
                Some(outer) => id = outer,
                None => return widget.kind == Kind::MessageBox,
            }
        }
    }

    /// The controls that are new or changed since the last time, in the pause menu or outside of it.
    pub fn take_changed(&mut self, in_menu: bool) -> Vec<WidgetId> {
        let all = std::mem::take(&mut self.changed);
        let (mine, others): (Vec<_>, Vec<_>) =
            { all.into_iter() }.partition(|id| self.in_pause_menu(*id) == in_menu);
        self.changed.extend(others);
        mine
    }

    /// The controls that have gone since the last time.
    pub fn take_removed(&mut self, in_menu: bool) -> Vec<WidgetId> {
        let all = std::mem::take(&mut self.removed);
        let (mine, others): (Vec<_>, Vec<_>) = all.into_iter().partition(|r| r.1 == in_menu);
        self.removed = others;
        mine.into_iter().map(|r| r.0).collect()
    }

    /// The size of a control on the screen: what the interface has said, else what its place comes to.
    #[must_use]
    pub fn size(&self, id: WidgetId) -> [i32; 2] {
        let Some(widget) = self.widgets.get(&id) else {
            return self.screen;
        };
        if let Some([_, _, w, h]) = widget.shown {
            return [w, h];
        }
        let place = &widget.place;
        let outer = widget.parent.map_or(self.screen, |p| self.size(p));
        let mut size = place
            .absolute
            .unwrap_or_else(|| [0, 1].map(|i| (outer[i] as f32 * place.relative[i]) as i32));
        for (i, length) in size.iter_mut().enumerate() {
            let least = place.min.map_or(0, |m| m[i]);
            let most = place.max.map_or(i32::MAX, |m| m[i]).max(least);
            *length = (*length).clamp(least, most);
        }
        size
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn widget(kind: Kind, parent: Option<WidgetId>, size: [f32; 2]) -> Widget<u8> {
        let place = Place {
            relative: size,
            ..Place::default()
        };
        Widget::new(kind, parent, place)
    }

    #[test]
    fn a_window_and_its_end() {
        let mut w = Windows::default();
        let frame = w.add(widget(Kind::Frame, None, [0.5, 0.5]));
        let mut button = widget(Kind::Button, Some(frame), [1.0, 0.1]);
        button.deeds.push((Deed::Clicked, 7));
        let button = w.add(button);
        assert_eq!(w.take_changed(false), [frame, button]);
        assert_eq!(w.size(button), [960, 54]);
        assert_eq!(w.deed(button, Deed::Clicked), Some(7));
        assert_eq!(w.deed(button, Deed::Moved), None);
        w.change(button).unwrap().text = "Go".to_owned();
        w.note(frame).unwrap().shown = Some([10, 10, 300, 200]);
        assert_eq!(w.take_changed(false), [button]);
        assert_eq!(w.size(button), [300, 20]);
        assert_eq!(w.remove(frame), [7]);
        assert_eq!(w.take_removed(false), [frame, button]);
        assert!(w.get(button).is_none());
    }

    #[test]
    fn the_pause_menu_is_built_as_scripts_expect() {
        let mut w: Windows<u8> = Windows::default();
        w.open_pause_menu();
        let menu = w.pause_menu().unwrap();
        let second = w.get(menu.root).unwrap().children[1];
        assert_eq!(w.get(second).unwrap().children[0], menu.list);
        let button = w.add(widget(Kind::Button, Some(menu.list), [1.0, 0.1]));
        w.close_pause_menu();
        assert!(w.pause_menu().is_none() && w.get(button).is_none());
    }

    #[test]
    fn a_number_goes_in_steps() {
        let mut w = widget(Kind::Number, None, [1.0, 1.0]);
        w.range = [0.0, 100.0];
        assert_eq!(w.number_step(), 1.0);
        w.range = [0.0, 5.0];
        assert_eq!(w.number_step(), 0.1);
        w.range = [0.0, 100_000.0];
        assert_eq!(w.number_step(), 1000.0);
        w.step = 0.5;
        assert_eq!(w.number_step(), 0.5);
        w.value = 2.25;
        w.decimals = 0;
        assert_eq!(w.number_text(), "2");
    }

    #[test]
    fn a_slider_says_its_place_in_the_range() {
        let mut w = widget(Kind::Slider, None, [1.0, 1.0]);
        w.range = [10.0, 30.0];
        w.value = 0.25;
        assert_eq!(w.reading(), 15.0);
        assert_eq!(w.place_of(20.0), 0.5);
        assert_eq!(w.place_of(99.0), 1.0);
    }
}
