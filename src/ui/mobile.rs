//! The touch layout for phones (the mobile address, see `web::is_mobile`): one screen at a
//! time, switched by a bottom bar: Draft, Graph, Follow and More. What the desktop does with
//! held keys and shortcuts is buttons here:
//!
//! - Draft: tap modes (Choose, Branch, Copy, Set) in place of Shift / Ctrl + click and
//!   Alt + W; holding a pick or ban slot offers Reselect / Delete, tapping it Copy
//!   branch / Step into, as two half-width buttons at the bottom. Tapping an empty slot
//!   chooses it for the next champion (sandbox mode, once).
//! - Graph: moves (parent, child, previous / next at the same depth), zoom and the node
//!   actions, run as their shortcuts would (`Act::key`).
//! - Follow: the next step's prepared values as big buttons, Other, and a preview of the
//!   graph with the lines that still fit.
//! - More: everything else (files, export, versus, fearless, settings); Share copies the
//!   tree's string to the clipboard.
//!
//! The champion grid, the graph, popups and editors are the desktop's own components.

use super::*;
use crate::keys::{Action as Key, ClickKind};
use crate::save::SaveFormat;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Draft,
    Graph,
    Follow,
    More,
}

/// What a tap on a champion does on the Draft screen (Set is the app's set mode).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tap {
    Choose,
    Branch,
    Copy,
}

/// The bottom sheet a held or tapped slot opens: its draft step and node.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sheet {
    tap: bool,
    step: usize,
    node: NodeId,
    value: u8,
}

/// Shared by the screens: the tap mode, a copy waiting for its champion (Copy branch from a
/// slot's sheet, which goes back to Choose once it is done: the slot's node and step), and
/// the node to select again once a slot's reselect is done (so the draft shown stays).
#[derive(Clone, Copy)]
struct MobileState {
    screen: Signal<Screen>,
    tap: Signal<Tap>,
    copy_once: Signal<Option<(NodeId, usize)>>,
    reselect_back: Signal<Option<NodeId>>,
}

fn set_tap(mut tap: Signal<Tap>, to: Tap, act: Act) {
    let was = *tap.peek();
    if was == Tap::Branch && to != Tap::Branch {
        // Ending a batch of branches selects the last one, as releasing Shift does.
        act.branch_release.call(());
    }
    keys::set_tap_mode(Some(match to {
        Tap::Choose => ClickKind::Choose,
        Tap::Branch => ClickKind::Branch,
        Tap::Copy => ClickKind::Copy,
    }));
    tap.set(to);
}

fn step_name(step: usize) -> String {
    DRAFT_ORDER
        .get(step)
        .map(|s| format!("{} {} {}", s.team.label(), s.action.label(), s.number))
        .unwrap_or_else(|| "Start".into())
}

#[component]
pub fn MobileApp() -> Element {
    let ctx = use_context::<Ctx>();
    let screen = use_signal(|| Screen::Draft);
    let tap = use_signal(|| Tap::Choose);
    let copy_once = use_signal(|| None::<(NodeId, usize)>);
    let reselect_back = use_signal(|| None::<NodeId>);
    use_hook(|| keys::set_tap_mode(Some(ClickKind::Choose)));
    use_context_provider(|| MobileState {
        screen,
        tap,
        copy_once,
        reselect_back,
    });
    // A slot's reselect is done (set mode ends, set or cancelled): the line shown before
    // is selected again, as the reselect kept everything after the slot.
    let set_mode = ctx.set_mode;
    use_effect(move || {
        let setting = set_mode();
        let mut back = reselect_back;
        let waiting = *back.peek();
        if !setting && let Some(node) = waiting {
            back.set(None);
            let mut cursor = ctx.cursor;
            if ctx.tree.peek().contains(node) {
                cursor.set(node);
            }
        }
    });
    // An empty slot tapped on the Draft screen takes one champion: once the selection
    // moves (the new line, or anything else), sandbox mode ends.
    use_effect(move || {
        let _ = ctx.cursor.read();
        let (mut sandbox, mut chosen_slot) = (ctx.sandbox, ctx.chosen_slot);
        if chosen_slot.peek().is_some() {
            chosen_slot.set(None);
            sandbox.set(false);
        }
    });
    // A copy started from a slot's sheet ends with its champion: the copy becomes the
    // selected node, and taps choose again.
    let cursor = ctx.cursor;
    use_effect(move || {
        let at = cursor();
        let mut copy_once = copy_once;
        let waiting = *copy_once.peek();
        if let Some((from, _)) = waiting
            && from != at
        {
            copy_once.set(None);
            set_tap(tap, Tap::Choose, ctx.act);
        }
    });
    rsx! {
        div { class: "m-root",
            super::versus::VersusBar {}
            match screen() {
                Screen::Draft => rsx! { DraftScreen {} },
                Screen::Graph => rsx! { GraphScreen {} },
                Screen::Follow => rsx! { FollowScreen {} },
                Screen::More => rsx! { MoreScreen {} },
            }
            BottomBar {}
        }
    }
}

#[component]
fn BottomBar() -> Element {
    let m = use_context::<MobileState>();
    let mut screen = m.screen;
    let current = screen();
    let items = [
        (Screen::Draft, "Draft"),
        (Screen::Graph, "Graph"),
        (Screen::Follow, "Follow"),
        (Screen::More, "More"),
    ];
    rsx! {
        nav { class: "m-nav", "aria-label": "Panels",
            for (s, label) in items {
                button {
                    key: "{label}",
                    class: if s == current { "m-nav-item active" } else { "m-nav-item" },
                    "aria-current": if s == current { "page" } else { "false" },
                    onclick: move |_| screen.set(s),
                    NavIcon { screen: s }
                    "{label}"
                }
            }
        }
    }
}

#[component]
fn NavIcon(screen: Screen) -> Element {
    rsx! {
        svg {
            width: "22", height: "22", view_box: "0 0 24 24", fill: "none", stroke: "currentColor",
            stroke_width: "2", stroke_linecap: "round", stroke_linejoin: "round", "aria-hidden": "true",
            match screen {
                Screen::Draft => rsx! {
                    rect { x: "3", y: "3", width: "7", height: "7", rx: "1.5" }
                    rect { x: "14", y: "3", width: "7", height: "7", rx: "1.5" }
                    rect { x: "3", y: "14", width: "7", height: "7", rx: "1.5" }
                    rect { x: "14", y: "14", width: "7", height: "7", rx: "1.5" }
                },
                Screen::Graph => rsx! {
                    circle { cx: "5", cy: "12", r: "2.5" }
                    circle { cx: "19", cy: "5", r: "2.5" }
                    circle { cx: "19", cy: "19", r: "2.5" }
                    path { d: "M7.5 12h4l5-6M11.5 12l5 6" }
                },
                Screen::Follow => rsx! { path { d: "M7 4l12 8-12 8z" } },
                Screen::More => rsx! {
                    circle { cx: "5", cy: "12", r: "1.6" }
                    circle { cx: "12", cy: "12", r: "1.6" }
                    circle { cx: "19", cy: "12", r: "1.6" }
                },
            }
        }
    }
}

/// The top bar: the tab switcher, Undo, Redo and Save (or Find, on the Graph screen).
#[component]
fn Header(find: bool) -> Element {
    let ctx = use_context::<Ctx>();
    let act = ctx.act;
    let mut open = use_signal(|| false);
    let tabs = ctx.tab_list.read().clone();
    let active = (ctx.active_tab)();
    let current = tabs.iter().find(|t| t.id == active);
    let name = current.map(|t| t.name.clone()).unwrap_or_default();
    let dirty = current.is_some_and(|t| t.dirty);
    rsx! {
        header { class: "m-header",
            button {
                class: "m-tab-button",
                "aria-label": "Tabs",
                onclick: move |_| open.toggle(),
                span { class: "m-tab-name", "{name}" }
                if dirty {
                    span { class: "m-dot", "•" }
                }
                svg { width: "14", height: "14", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "2.5", stroke_linecap: "round", "aria-hidden": "true",
                    path { d: "M6 9l6 6 6-6" }
                }
            }
            button { class: "m-icon-btn", "aria-label": "Undo", onclick: move |_| act.key.call(Key::Undo),
                svg { width: "20", height: "20", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "2", stroke_linecap: "round", stroke_linejoin: "round", "aria-hidden": "true",
                    path { d: "M9 14L4 9l5-5" } path { d: "M4 9h10a6 6 0 0 1 0 12h-3" }
                }
            }
            button { class: "m-icon-btn", "aria-label": "Redo", onclick: move |_| act.key.call(Key::Redo),
                svg { width: "20", height: "20", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "2", stroke_linecap: "round", stroke_linejoin: "round", "aria-hidden": "true",
                    path { d: "M15 14l5-5-5-5" } path { d: "M20 9H10a6 6 0 0 0 0 12h3" }
                }
            }
            if find {
                button { class: "m-icon-btn", "aria-label": "Find in the graph", onclick: move |_| act.key.call(Key::Find),
                    svg { width: "20", height: "20", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "2", stroke_linecap: "round", "aria-hidden": "true",
                        circle { cx: "11", cy: "11", r: "7" } path { d: "M20 20l-3.5-3.5" }
                    }
                }
            } else {
                button { class: "m-icon-btn", "aria-label": "Save", onclick: move |_| act.save_as.call(SaveFormat::Compact),
                    svg { width: "20", height: "20", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "2", stroke_linecap: "round", stroke_linejoin: "round", "aria-hidden": "true",
                        path { d: "M12 3v12" } path { d: "M7 10l5 5 5-5" } path { d: "M5 21h14" }
                    }
                }
            }
        }
        if open() {
            div { class: "m-backdrop", onclick: move |_| open.set(false) }
            div { class: "m-sheet", role: "dialog", "aria-label": "Tabs",
                span { class: "m-sheet-handle" }
                div { class: "m-tab-list",
                    for t in tabs.iter().cloned() {
                        button {
                            key: "{t.id}",
                            class: if t.id == active { "m-tab-row active" } else { "m-tab-row" },
                            onclick: move |_| {
                                act.switch_tab.call(t.id);
                                open.set(false);
                            },
                            span { class: "m-tab-name", "{t.name}" }
                            if t.dirty { span { class: "m-dot", "•" } }
                        }
                    }
                }
                div { class: "m-sheet-buttons",
                    button { class: "m-big", onclick: move |_| { act.new_tab.call(()); open.set(false); },
                        span { class: "m-big-label", "New tab" }
                    }
                    button { class: "m-big danger", onclick: move |_| { act.request_close.call(active); open.set(false); },
                        span { class: "m-big-label", "Close tab" }
                        span { class: "m-big-sub", "asks first if unsaved" }
                    }
                }
            }
        }
    }
}

/// The draft order around the current step.
#[component]
fn PhaseStrip(step: usize) -> Element {
    let first = step.saturating_sub(3);
    rsx! {
        div { class: "m-phases",
            for (i, s) in DRAFT_ORDER.iter().enumerate().skip(first).take(10) {
                span {
                    key: "{i}",
                    class: "m-phase {s.team.class()}",
                    class: if i < step { "done" },
                    class: if i == step { "now" },
                    "{s.code()}"
                }
            }
        }
    }
}

#[component]
fn DraftScreen() -> Element {
    let ctx = use_context::<Ctx>();
    let m = use_context::<MobileState>();
    let act = ctx.act;
    let mut set_mode = ctx.set_mode;
    let tap = m.tap;
    let step = ctx.line.read().step;
    let modes = [
        ("Choose", Some(Tap::Choose)),
        ("Branch", Some(Tap::Branch)),
        ("Copy", Some(Tap::Copy)),
        ("Set", None),
    ];
    let setting = set_mode();
    let following = ctx.follow.read().is_some();
    let target = ctx.line.read().set_target.clone();
    let chosen = if (ctx.sandbox)() { (ctx.chosen_slot)() } else { None };
    let hint = if let Some(k) = chosen {
        format!("Tap a champion for {}: the empty steps before it become empty nodes. Tap the slot again to cancel.", step_name(k))
    } else if setting {
        format!("Tap a champion: it replaces the value of {target}, keeping its branches. Tap Choose to cancel.")
    } else if let Some((_, at)) = *m.copy_once.read() {
        format!("Copy the branch at {}: tap the champion to put in its place. Tap Choose to cancel.", step_name(at))
    } else {
        match tap() {
            Tap::Choose => "Tap a champion: it becomes the next pick or ban, following a prepared branch when there is one.".to_string(),
            Tap::Branch => "Tap champions to add each as a branch here, without moving. Tap Choose when done.".to_string(),
            Tap::Copy => "Tap a champion: copies the selected node and everything below it with that champion in its place.".to_string(),
        }
    };
    rsx! {
        section { class: "m-screen m-draft",
            Header { find: false }
            PhaseStrip { step }
            Teams {}
            p { class: "m-note", "Hold a slot: reselect / delete · Tap: copy / step in · Tap an empty slot to fill it" }
            if !following {
                div { class: "m-modes", role: "group", "aria-label": "What a tap on a champion does",
                    for (label, mode) in modes {
                        {
                            let on = match mode {
                                Some(t) => !setting && chosen.is_none() && tap() == t,
                                None => setting,
                            };
                            rsx! {
                                button {
                                    key: "{label}",
                                    class: if on { "m-mode active" } else { "m-mode" },
                                    "aria-pressed": "{on}",
                                    onclick: move |_| {
                                        let mut copy_once = m.copy_once;
                                        copy_once.set(None);
                                        let (mut sandbox, mut chosen_slot) = (ctx.sandbox, ctx.chosen_slot);
                                        if chosen_slot.peek().is_some() {
                                            chosen_slot.set(None);
                                            sandbox.set(false);
                                        }
                                        match mode {
                                            Some(t) => {
                                                set_mode.set(false);
                                                set_tap(tap, t, act);
                                            }
                                            None => {
                                                if *ctx.cursor.peek() == ctx.tree.peek().root() {
                                                    act.show_notice.call("Select a node first: the start has no value to set.".into());
                                                } else {
                                                    set_tap(tap, Tap::Choose, act);
                                                    set_mode.set(true);
                                                }
                                            }
                                        }
                                    },
                                    "{label}"
                                }
                            }
                        }
                    }
                }
                p { class: if setting || chosen.is_some() || m.copy_once.read().is_some() { "m-hint active" } else { "m-hint" }, "aria-live": "polite", "{hint}" }
            }
            div { class: "m-pool", super::pool::ChampionPool {} }
        }
    }
}

/// The two teams' bans and picks on the selected line (or the draft followed), with the
/// hold and tap gestures.
#[component]
fn Teams() -> Element {
    let ctx = use_context::<Ctx>();
    let m = use_context::<MobileState>();
    let act = ctx.act;
    let (values, ids) = {
        let l = ctx.line.read();
        (l.values.clone(), l.path_ids.clone())
    };
    let next = values.len();
    let following = ctx.follow.read().is_some();
    let mut sheet = use_signal(|| None::<Sheet>);
    // The slot pressed now (and which press, for the hold timer), whether the press was
    // handled when the finger lifted (so the click after it isn't a second tap), and
    // whether the sheet was just opened by a press on a slot: the click that ends that
    // press can land on the sheet's backdrop, which must not close it.
    let mut pressed = use_signal(|| None::<(usize, u64)>);
    let mut press_no = use_signal(|| 0u64);
    let mut handled_up = use_signal(|| false);
    let mut just_opened = use_signal(|| false);
    let mut sandbox = ctx.sandbox;
    let mut chosen_slot = ctx.chosen_slot;
    let chosen = if sandbox() { chosen_slot() } else { None };

    let slot = move |step: usize| {
        let value = values.get(step).copied();
        let node = ids.get(step).copied();
        let filled = value.is_some() && node.is_some();
        let ban = DRAFT_ORDER[step].action == crate::draft::Action::Ban;
        let class = format!(
            "m-slot {} {}{}{}{}",
            if ban { "ban" } else { "pick" },
            if filled { "filled" } else { "empty" },
            if step == next { " next" } else { "" },
            if sheet.read().is_some_and(|s| s.step == step) { " held" } else { "" },
            if chosen == Some(step) { " chosen" } else { "" },
        );
        // A tap: a filled slot opens its sheet; an empty one is chosen for the next
        // champion (sandbox mode: the steps before it that have nothing become empty
        // nodes), or unchosen when it already is.
        let mut tap = move || {
            if following {
                return;
            }
            if filled {
                just_opened.set(true);
                sheet.set(Some(Sheet { tap: true, step, node: node.unwrap(), value: value.unwrap() }));
            } else if *sandbox.peek() && *chosen_slot.peek() == Some(step) {
                sandbox.set(false);
                chosen_slot.set(None);
            } else {
                let mut set_mode = ctx.set_mode;
                set_mode.set(false);
                sandbox.set(true);
                chosen_slot.set(Some(step));
            }
        };
        rsx! {
            button {
                key: "{step}",
                class: "{class}",
                "aria-label": "{step_name(step)}",
                oncontextmenu: move |e: MouseEvent| e.prevent_default(),
                onpointerdown: move |_| {
                    handled_up.set(false);
                    if following {
                        return;
                    }
                    let n = *press_no.peek() + 1;
                    press_no.set(n);
                    pressed.set(Some((step, n)));
                    if !filled {
                        return;
                    }
                    spawn(async move {
                        crate::web::sleep(std::time::Duration::from_millis(450)).await;
                        if *pressed.peek() == Some((step, n)) {
                            pressed.set(None);
                            just_opened.set(true);
                            sheet.set(Some(Sheet { tap: false, step, node: node.unwrap(), value: value.unwrap() }));
                        }
                    });
                },
                // The tap counts when the finger lifts: phones may hold back or drop the
                // click that would follow.
                onpointerup: move |_| {
                    if pressed.peek().is_some_and(|(s, _)| s == step) {
                        pressed.set(None);
                        handled_up.set(true);
                        tap();
                    }
                },
                // Keyboard (or a click without pointer events).
                onclick: move |_| {
                    if *handled_up.peek() {
                        handled_up.set(false);
                    } else if pressed.peek().is_none() && sheet.peek().is_none() {
                        tap();
                    }
                },
                onpointerleave: move |_| pressed.set(None),
                onpointercancel: move |_| pressed.set(None),
                if let Some(v) = value {
                    ValueIcon { value: v }
                }
            }
        }
    };
    let steps_of = |team: Team, action: crate::draft::Action| -> Vec<usize> {
        let mut s: Vec<(u8, usize)> = DRAFT_ORDER
            .iter()
            .enumerate()
            .filter(|(_, d)| d.team == team && d.action == action)
            .map(|(i, d)| (d.number, i))
            .collect();
        s.sort();
        s.into_iter().map(|(_, i)| i).collect()
    };
    let names = {
        let t = ctx.tree.read();
        let [blue, red] = t.team_names();
        (blue.clone(), red.clone())
    };
    let title = |team: Team, name: &str| {
        if name.is_empty() {
            team.label().to_string()
        } else {
            format!("{name} · {}", team.label())
        }
    };

    let current = sheet();
    let groups = ctx.tree.read().groups().clone();
    rsx! {
        section { class: "m-teams", "aria-label": "Teams",
            for team in [Team::Blue, Team::Red] {
                div { key: "{team.class()}", class: "m-team {team.class()}",
                    div { class: "m-team-title", {title(team, if team == Team::Blue { &names.0 } else { &names.1 })} }
                    div { class: "m-slots",
                        for step in steps_of(team, crate::draft::Action::Ban) { {slot(step)} }
                    }
                    div { class: "m-slots",
                        for step in steps_of(team, crate::draft::Action::Pick) { {slot(step)} }
                    }
                }
            }
        }
        if let Some(s) = current {
            div {
                class: "m-backdrop",
                // A press that starts here is a real tap; the click that ends the press
                // that opened the sheet can land here too, and doesn't close it.
                onpointerdown: move |_| just_opened.set(false),
                onclick: move |_| {
                    if *just_opened.peek() {
                        just_opened.set(false);
                    } else {
                        sheet.set(None);
                    }
                },
            }
            div { class: "m-sheet", role: "dialog", "aria-label": "{step_name(s.step)}",
                span { class: "m-sheet-handle" }
                div { class: "m-sheet-head",
                    div { class: "m-sheet-icon", ValueIcon { value: s.value } }
                    div { class: "m-sheet-text",
                        span { class: "m-sheet-title", "{value_name(&groups, s.value)}" }
                        span { class: "m-sheet-sub", {format!("{} · {}", step_name(s.step), if s.tap { "tapped" } else { "held" })} }
                    }
                }
                div { class: "m-sheet-buttons",
                    if s.tap {
                        button {
                            class: "m-big",
                            onclick: move |_| {
                                let mut cursor = ctx.cursor;
                                let mut extra = ctx.extra;
                                let mut copy_once = m.copy_once;
                                let mut set_mode = ctx.set_mode;
                                set_mode.set(false);
                                extra.set(Vec::new());
                                cursor.set(s.node);
                                copy_once.set(Some((s.node, s.step)));
                                set_tap(m.tap, Tap::Copy, act);
                                sheet.set(None);
                            },
                            span { class: "m-big-label", "Copy branch" }
                            span { class: "m-big-sub", "then reselect" }
                        }
                        button {
                            class: "m-big",
                            onclick: move |_| {
                                let mut cursor = ctx.cursor;
                                let mut extra = ctx.extra;
                                extra.set(Vec::new());
                                cursor.set(s.node);
                                sheet.set(None);
                            },
                            span { class: "m-big-label", "Step into" }
                            span { class: "m-big-sub", "select this node" }
                        }
                    } else {
                        button {
                            class: "m-big",
                            onclick: move |_| {
                                let mut cursor = ctx.cursor;
                                let mut extra = ctx.extra;
                                let mut set_mode = ctx.set_mode;
                                let mut back = m.reselect_back;
                                back.set(Some(*ctx.cursor.peek()));
                                extra.set(Vec::new());
                                cursor.set(s.node);
                                set_tap(m.tap, Tap::Choose, act);
                                set_mode.set(true);
                                sheet.set(None);
                            },
                            span { class: "m-big-label", "Reselect" }
                            span { class: "m-big-sub", "tap a new champion" }
                        }
                        button {
                            class: "m-big danger",
                            onclick: move |_| {
                                act.delete_node.call(s.node);
                                sheet.set(None);
                            },
                            span { class: "m-big-label", "Delete" }
                            span { class: "m-big-sub", "and everything after" }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn GraphScreen() -> Element {
    let ctx = use_context::<Ctx>();
    let act = ctx.act;
    let mut ui_settings = ctx.ui_settings;
    let mut selecting = use_signal(keys::tap_select);
    use_drop(move || keys::set_tap_select(false));
    let (name, where_, branches) = {
        let t = ctx.tree.read();
        let at = (ctx.cursor)();
        let node = t.get(at);
        let depth = t.path(at).len().saturating_sub(1);
        let name = match node {
            Some(_) if at == t.root() => "Start".to_string(),
            Some(n) => value_name(t.groups(), n.value()),
            None => String::new(),
        };
        let kids = node.map_or(0, |n| n.children().len());
        (
            name,
            if depth == 0 { "Start".to_string() } else { step_name(depth - 1) },
            if kids == 1 { "1 branch".to_string() } else { format!("{kids} branches") },
        )
    };
    let actions: [(&str, Option<Key>); 14] = [
        ("Set", Some(Key::SetValue)),
        ("Empty", Some(Key::EmptyNode)),
        ("Mark", Some(Key::Mark)),
        ("Hide", Some(Key::ToggleHidden)),
        ("Roles", None),
        ("Select", None),
        ("Delete", Some(Key::DeleteNode)),
        ("Copy", Some(Key::Copy)),
        ("Cut", Some(Key::Cut)),
        ("Paste", Some(Key::Paste)),
        ("Clone", Some(Key::DuplicateBranch)),
        ("↑ Move", Some(Key::MoveEarlier)),
        ("↓ Move", Some(Key::MoveLater)),
        ("Flip", None),
    ];
    rsx! {
        section { class: "m-screen m-graph",
            Header { find: true }
            div { class: "m-graph-view", super::tree_panel::TreePanel {} }
            div { class: "m-info",
                span { class: "m-info-name", "{name}" }
                span { "·" } span { "{where_}" } span { "·" } span { "{branches}" }
            }
            div { class: "m-moves", role: "group", "aria-label": "Move the selection and zoom",
                button { class: "m-move", "aria-label": "Previous at this depth", onclick: move |_| act.key.call(Key::PrevBranch), Chevron { d: "M15 6l-6 6 6 6" } }
                button { class: "m-move", "aria-label": "Parent", onclick: move |_| act.key.call(Key::Parent), Chevron { d: "M6 15l6-6 6 6" } }
                button { class: "m-move", "aria-label": "Child", onclick: move |_| act.key.call(Key::Down), Chevron { d: "M6 9l6 6 6-6" } }
                button { class: "m-move", "aria-label": "Next at this depth", onclick: move |_| act.key.call(Key::NextBranch), Chevron { d: "M9 6l6 6-6 6" } }
                span { class: "m-gap" }
                button { class: "m-zoom", "aria-label": "Zoom out", onclick: move |_| act.key.call(Key::ZoomOut), "−" }
                button { class: "m-zoom", "aria-label": "Zoom in", onclick: move |_| act.key.call(Key::ZoomIn), "+" }
            }
            div { class: "m-actions", role: "group", "aria-label": "Selected node",
                for (label, key) in actions {
                    {
                        let on = label == "Select" && selecting();
                        let danger = label == "Delete";
                        rsx! {
                            button {
                                key: "{label}",
                                class: if danger { "m-action danger" } else if on { "m-action active" } else { "m-action" },
                                onclick: move |_| match (label, key) {
                                    (_, Some(k)) => act.key.call(k),
                                    ("Select", _) => {
                                        let next = !*selecting.peek();
                                        keys::set_tap_select(next);
                                        selecting.set(next);
                                        if next {
                                            act.show_notice.call("Select several: tap more nodes at this depth. Tap Select again when done.".into());
                                        }
                                    }
                                    ("Roles", _) => {
                                        let at = *ctx.cursor.peek();
                                        let (w, h) = web_sys::window()
                                            .map(|w| (
                                                w.inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(390.0),
                                                w.inner_height().ok().and_then(|v| v.as_f64()).unwrap_or(800.0),
                                            ))
                                            .unwrap_or((390.0, 800.0));
                                        act.open_roles.call((at, w / 2.0, h / 3.0));
                                    }
                                    _ => {
                                        let v = !ui_settings.peek().graph_vertical;
                                        ui_settings.write().graph_vertical = v;
                                        act.save_settings.call(());
                                    }
                                },
                                "{label}"
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Chevron(d: &'static str) -> Element {
    rsx! {
        svg { width: "20", height: "20", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "2.5", stroke_linecap: "round", stroke_linejoin: "round", "aria-hidden": "true",
            path { d: "{d}" }
        }
    }
}

#[component]
fn FollowScreen() -> Element {
    let ctx = use_context::<Ctx>();
    let m = use_context::<MobileState>();
    let act = ctx.act;
    let mut screen = m.screen;
    let follow = ctx.follow.read().clone();
    let Some(f) = follow else {
        return rsx! {
            section { class: "m-screen m-follow",
                Header { find: false }
                div { class: "m-follow-start",
                    h2 { "Follow mode" }
                    p { "During a real draft, enter each ban and pick as it happens and see what you prepared for it. The tree isn't changed while following." }
                    button { class: "m-big", onclick: move |_| act.start_follow.call(()),
                        span { class: "m-big-label", "Start following" }
                        span { class: "m-big-sub", "from the empty draft" }
                    }
                }
            }
        };
    };
    let tree = ctx.tree.read();
    let groups = tree.groups().clone();
    let step = f.step();
    let next = step.map_or("Draft complete".to_string(), |s| format!("Next: {}", step_name(s)));
    let options: Vec<(u8, usize)> = f
        .options(&tree)
        .into_iter()
        .map(|v| {
            let n = crate::follow::matches(&tree, f.current(), v)
                .into_iter()
                .filter(|&c| tree.get(c).is_some_and(|n| n.value() == v))
                .count();
            (v, n)
        })
        .collect();
    let offers_other = f.offers_other(&tree);
    let fits = f.current().len();
    let off = f.off_tree_at().is_some();
    let after_other = !f.entered.is_empty() && f.is_other(f.entered.len() - 1) && !off;
    let state = if f.entered.is_empty() {
        "Start".to_string()
    } else if off {
        "Off the prepared tree".to_string()
    } else if after_other {
        format!("Other: all {fits} branches")
    } else if fits > 1 {
        format!("{fits} lines fit")
    } else {
        "On the prepared tree".to_string()
    };
    let entered: Vec<(usize, u8, bool)> = f
        .entered
        .iter()
        .enumerate()
        .map(|(i, &v)| (i, v, f.is_other(i)))
        .collect();
    let picking = f.picking_other;
    drop(tree);
    rsx! {
        section { class: "m-screen m-follow",
            header { class: "m-header",
                div { class: "m-follow-title",
                    span { class: "m-follow-label", "▶ Follow mode" }
                    span { class: "m-follow-next", "{next}" }
                }
                button { class: "m-text-btn", disabled: f.entered.is_empty(), onclick: move |_| act.follow_back.call(()), "Back" }
                button { class: "m-text-btn", onclick: move |_| { act.leave_follow.call(()); screen.set(Screen::Graph); }, "Leave" }
            }
            section { class: "m-entered", "aria-label": "The draft so far",
                div { class: "m-entered-head",
                    span { class: "blue", "Blue" }
                    span { class: "m-muted", "{state}" }
                    span { class: "red", "Red" }
                }
                div { class: "m-entered-list",
                    if entered.is_empty() {
                        span { class: "m-muted", "Nothing entered yet: tap what was banned or picked." }
                    }
                    for (i, v, other) in entered {
                        div { key: "{i}", class: "m-entered-item {DRAFT_ORDER[i].team.class()}",
                            div { class: if other { "m-entered-icon other" } else { "m-entered-icon" }, ValueIcon { value: v } }
                            span { "{DRAFT_ORDER[i].code()}" }
                        }
                    }
                }
            }
            div { class: "m-follow-graph", super::tree_panel::TreePanel {} }
            if picking {
                div { class: "m-banner",
                    span {
                        "Other for "
                        b { {step.map(step_name).unwrap_or_default()} }
                        ": tap a champion that isn't prepared. Following then goes on with every prepared branch."
                    }
                    button { class: "m-text-btn", onclick: move |_| act.follow_other.call(()), "Cancel" }
                }
                div { class: "m-pool", super::pool::ChampionPool {} }
            } else if step.is_some() {
                h2 { class: "m-section-title", {format!("Prepared for {}", step.map(step_name).unwrap_or_default())} }
                div { class: "m-options",
                    for (v, n) in options.iter().copied() {
                        button { key: "{v}", class: "m-option", onclick: move |_| act.follow_enter.call(v),
                            div { class: "m-option-icon", ValueIcon { value: v } }
                            span { class: "m-option-name", "{value_name(&groups, v)}" }
                            span { class: "m-muted", if n == 1 { "1 line" } else { "{n} lines" } }
                        }
                    }
                    if offers_other {
                        button { class: "m-option other", onclick: move |_| act.follow_other.call(()),
                            svg { width: "28", height: "28", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "2", stroke_linecap: "round", "aria-hidden": "true",
                                circle { cx: "12", cy: "12", r: "9" } path { d: "M12 8v8M8 12h8" }
                            }
                            span { class: "m-option-name", "Other…" }
                            span { class: "m-muted", "not prepared" }
                        }
                    }
                }
                if options.is_empty() {
                    p { class: "m-note", "Nothing is prepared here. Enter what happened from the Draft screen, or Back takes the last action back; Leave returns to the graph with the last followed node selected." }
                }
            }
        }
    }
}

#[component]
fn MoreScreen() -> Element {
    let ctx = use_context::<Ctx>();
    let act = ctx.act;
    let Ctx {
        mut versus_open,
        save_selection,
        mut fearless_open,
        mut export_kind,
        mut rgroup_editor_open,
        mut sel_editor_open,
        mut marked_only,
        mut help_open,
        mut guide_open,
        fullscreen,
        ..
    } = ctx;
    use crate::export_panel::ExportKind;
    let desktop = desktop_url();
    rsx! {
        section { class: "m-screen m-more",
            header { class: "m-more-head",
                h1 { "More" }
                span { class: "m-muted", {concat!("Recvrve ", env!("CARGO_PKG_VERSION"), " Beta")} }
            }
            div { class: "m-more-list",
                h2 { class: "m-group-title", "Files" }
                div { class: "m-tiles",
                    button { class: "m-tile", onclick: move |_| act.new_tab.call(()), "New tab" }
                    button { class: "m-tile", onclick: move |_| act.load_file.call(()), "Load…" }
                    button { class: "m-tile", onclick: move |_| act.save_as.call(SaveFormat::Compact), "Save (.dts)" }
                    button { class: "m-tile", onclick: move |_| act.save_as.call(SaveFormat::Text), "Save as text (.dtt)" }
                    button { class: "m-tile", onclick: move |_| act.key.call(Key::Merge), "Merge…" }
                    button { class: "m-tile", onclick: move |_| export_kind.set(Some(ExportKind::Tree)), "Export graph" }
                    button { class: "m-tile", onclick: move |_| export_kind.set(Some(ExportKind::Images)), "Export images" }
                    button { class: "m-tile", onclick: move |_| export_kind.set(Some(ExportKind::Pdf)), "Export PDF" }
                }
                h2 { class: "m-group-title", "Draft" }
                div { class: "m-tiles",
                    button { class: "m-tile accent", onclick: move |_| versus_open.set(true), "Versus" }
                    button {
                        class: "m-tile",
                        onclick: move |_| {
                            let selected = save_selection().then(|| *ctx.cursor.peek());
                            crate::web::copy_text(&crate::save::to_text(&ctx.tree.peek(), selected));
                            act.show_notice.call("Copied.".into());
                        },
                        "Share"
                    }
                    button { class: "m-tile", onclick: move |_| fearless_open.set(true), "Fearless" }
                    button { class: "m-tile", onclick: move |_| act.update_counters.call(()), "Update counters" }
                }
                h2 { class: "m-group-title", "Graph" }
                div { class: "m-tiles",
                    button { class: "m-tile", onclick: move |_| act.show_all_hidden.call(()), "Show all hidden" }
                    button { class: if marked_only() { "m-tile active" } else { "m-tile" }, onclick: move |_| marked_only.toggle(), "Marked lines only" }
                    button { class: "m-tile", onclick: move |_| act.hide_unreachable.call(()), "Hide unreachable" }
                    button { class: "m-tile", onclick: move |_| act.remove_conflicts.call(()), "Remove conflicting" }
                    button { class: "m-tile", onclick: move |_| rgroup_editor_open.set(true), "Edit groups" }
                    button { class: "m-tile", onclick: move |_| sel_editor_open.set(true), "Edit filters" }
                    button { class: "m-tile danger", onclick: move |_| act.reset.call(()), "Reset tree" }
                }
                h2 { class: "m-group-title", "App" }
                div { class: "m-tiles",
                    button { class: "m-tile", onclick: move |_| help_open.set(true), "Settings" }
                    button { class: "m-tile", onclick: move |_| guide_open.set(true), "Help & guide" }
                    a { class: "m-tile", href: "{desktop}", "Desktop site" }
                    button { class: "m-tile", onclick: move |_| act.set_fullscreen.call(!fullscreen()), "Full screen" }
                }
            }
        }
    }
}

/// The desktop site for this page: `browser.` in place of `m.` (asking it not to send the
/// phone back here), or this address without `?mobile=1`.
fn desktop_url() -> String {
    let Some(location) = web_sys::window().map(|w| w.location()) else {
        return "/".into();
    };
    let host = location.hostname().unwrap_or_default();
    match host.strip_prefix("m.") {
        Some(rest) => format!("https://browser.{rest}/?desktop=1"),
        None => format!("{}?desktop=1", location.pathname().unwrap_or_else(|_| "/".into())),
    }
}
