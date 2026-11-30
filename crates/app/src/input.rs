//! In-game world input: picking, selection (click / box / double-click /
//! control groups), context orders, targeting modes (attack-move, patrol,
//! garrison, rally, abilities, building placement), camera control and global
//! hotkeys. Everything is read from egui's input state after the HUD has been
//! laid out, so clicks on UI panels never reach the world.
//!
//! Coordinates: egui works in points; the camera works in physical pixels
//! (`Client::screen`). `ppp` converts between them.

use crate::camera::Camera;
use crate::client::Session;
use crate::render::PlacementGhost;
use crate::ui::settings::Settings;
use crate::ui::style::pal;
use egui::{Color32, Key, Modifiers, MouseWheelSource, PointerButton, Pos2, Stroke};
use glam::{Mat4, Vec2, Vec3};
use sovereign_sim::prelude::*;
use sovereign_sim::systems::{fog, production};

/// A pending targeted command chosen from the command card or a hotkey.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Targeting {
    None,
    AttackMove,
    Patrol,
    Garrison,
    Rally,
    /// Use the selection's ability with this index at a point.
    Ability(usize),
    /// Place a building with the selected workers.
    Place(BuildingTypeId),
}

/// Transient "order given here" marker drawn on the ground.
pub struct Marker {
    pub pos: Vec2,
    pub time: f64,
    pub color: Color32,
}

pub struct InputState {
    pub targeting: Targeting,
    /// Left press that started in the world (points).
    pub press: Option<Pos2>,
    pub box_active: bool,
    pub right_press: Option<Pos2>,
    /// The current left press is a macOS Control-click acting as a right click.
    ctrl_click: bool,
    pub middle_last: Option<Pos2>,
    pub groups: [Vec<EntityId>; 10],
    last_group_tap: (usize, f64),
    last_click: (f64, Option<EntityId>),
    idle_worker_cycle: usize,
    idle_mil_cycle: usize,
    pub hovered: Option<EntityId>,
    /// Ground point under the cursor (sim coords), if any.
    pub ground: Option<Vec2>,
    pub placement: Option<PlacementGhost>,
    pub placement_error: Option<String>,
    pub markers: Vec<Marker>,
    /// Set by the HUD when a hotkey/click opened the pause menu etc.
    pub open_menu: bool,
    pub toggle_tech: bool,
    pub toggle_scores: bool,
}

impl Default for InputState {
    fn default() -> Self {
        InputState {
            targeting: Targeting::None,
            press: None,
            box_active: false,
            right_press: None,
            ctrl_click: false,
            middle_last: None,
            groups: Default::default(),
            last_group_tap: (usize::MAX, -10.0),
            last_click: (-10.0, None),
            idle_worker_cycle: 0,
            idle_mil_cycle: 0,
            hovered: None,
            ground: None,
            placement: None,
            placement_error: None,
            markers: Vec::new(),
            open_menu: false,
            toggle_tech: false,
            toggle_scores: false,
        }
    }
}

// ---------------------------------------------------------------------------
// Projection helpers
// ---------------------------------------------------------------------------

/// Render-space anchor point used to pick/box-select an entity.
fn anchor(world: &World, defs: &Defs, e: &Entity) -> Vec3 {
    let h = world.map.height_at(e.pos).max(0.0);
    let lift = match e.kind {
        EntityKind::Unit(u) => match defs.unit(u).domain {
            Domain::Air => 4.0,
            _ => defs.unit(u).radius * 1.3 + 0.15,
        },
        EntityKind::Building(_) => 0.8,
    };
    Vec3::new(e.pos.x, h + lift, e.pos.y)
}

/// The camera's view-projection captured once per query, so projecting many
/// entities does not rebuild the matrices for each one.
pub struct Proj {
    vp: Mat4,
    screen: Vec2,
}

impl Proj {
    pub fn new(cam: &Camera, screen: Vec2) -> Proj {
        Proj { vp: cam.view_proj(), screen }
    }

    /// Same mapping as `Camera::world_to_screen` (pixels; None behind the camera).
    #[inline]
    pub fn to_screen(&self, p: Vec3) -> Option<Vec2> {
        let c = self.vp * p.extend(1.0);
        if c.w <= 0.0 {
            return None;
        }
        let n = c.truncate() / c.w;
        Some(Vec2::new((n.x + 1.0) * 0.5 * self.screen.x, (1.0 - n.y) * 0.5 * self.screen.y))
    }
}

/// Ground point under a screen pixel, refined against terrain height.
pub fn ground_at(cam: &Camera, map: &Map, px: Vec2, screen: Vec2) -> Option<Vec2> {
    let mut g = cam.screen_to_ground(px, screen, 0.0)?;
    for _ in 0..3 {
        let h = map.height_at(g).max(-0.15);
        g = cam.screen_to_ground(px, screen, h)?;
    }
    Some(g)
}

pub fn visible_to(defs: &Defs, world: &World, viewer: PlayerId, e: &Entity) -> bool {
    e.on_map() && (e.owner == viewer || fog::is_entity_visible(defs, world, viewer, e))
}

/// Entity under a screen pixel: units take precedence over buildings.
pub fn pick(defs: &Defs, world: &World, cam: &Camera, viewer: PlayerId, px: Vec2, screen: Vec2) -> Option<EntityId> {
    let (_, right) = cam.ground_axes();
    let right3 = Vec3::new(right.x, 0.0, right.y);
    let eye = cam.eye();
    let proj = Proj::new(cam, screen);
    let reject = screen.y.max(1.0) * 0.25;
    let mut best_unit: Option<(f32, EntityId)> = None;
    for e in world.entities.iter() {
        let Some(ut) = e.unit_type() else { continue };
        if e.dead || !visible_to(defs, world, viewer, e) {
            continue;
        }
        let a = anchor(world, defs, e);
        let Some(sp) = proj.to_screen(a) else { continue };
        // cheap reject before the second projection: no unit is drawn this large
        if sp.distance_squared(px) > reject * reject {
            continue;
        }
        let r = defs.unit(ut).radius.max(0.3);
        let Some(sr) = proj.to_screen(a + right3 * (r + 0.2)) else { continue };
        let rad = sp.distance(sr).max(9.0);
        let d = sp.distance(px);
        if d <= rad {
            // prefer the nearest to the camera, then the closest to the cursor
            let score = a.distance(eye) + d / rad * 2.0;
            if best_unit.is_none_or(|(s, _)| score < s) {
                best_unit = Some((score, e.id));
            }
        }
    }
    if let Some((_, id)) = best_unit {
        return Some(id);
    }
    // buildings: ray against a few horizontal slices of the footprint volume
    for h_off in [0.0f32, 0.8, 1.6, 2.4] {
        let Some(g0) = cam.screen_to_ground(px, screen, 0.0) else { continue };
        let base = world.map.height_at(g0).max(0.0);
        let Some(g) = cam.screen_to_ground(px, screen, base + h_off) else { continue };
        let t = Map::tile_of(g);
        if let Some(id) = world.building_at(t) {
            if let Some(e) = world.entities.get(id) {
                if !e.dead && visible_or_explored_building(defs, world, viewer, e) {
                    return Some(id);
                }
            }
        }
    }
    None
}

fn visible_or_explored_building(defs: &Defs, world: &World, viewer: PlayerId, e: &Entity) -> bool {
    e.owner == viewer || fog::is_entity_visible(defs, world, viewer, e)
}

/// Screen-space (pixels) position of an entity anchor.
pub fn entity_screen(defs: &Defs, world: &World, proj: &Proj, e: &Entity) -> Option<Vec2> {
    proj.to_screen(anchor(world, defs, e))
}

fn in_view(p: Vec2, screen: Vec2) -> bool {
    p.x >= 0.0 && p.y >= 0.0 && p.x <= screen.x && p.y <= screen.y
}

// ---------------------------------------------------------------------------
// Selection helpers
// ---------------------------------------------------------------------------

pub fn own_units(world: &World, viewer: PlayerId, sel: &[EntityId]) -> Vec<EntityId> {
    sel.iter().copied().filter(|id| world.entities.get(*id).is_some_and(|e| e.owner == viewer && e.is_unit() && e.on_map())).collect()
}

pub fn is_worker(defs: &Defs, e: &Entity) -> bool {
    e.unit_type().is_some_and(|u| defs.unit(u).build_rate > 0.0)
}

pub fn is_military(defs: &Defs, e: &Entity) -> bool {
    e.unit_type().is_some_and(|u| defs.unit(u).class.is_military())
}

fn can_capture(defs: &Defs, e: &Entity) -> bool {
    e.unit_type().is_some_and(|u| defs.unit(u).abilities.iter().any(|a| matches!(a, Ability::Capture)))
}

/// Idle own workers (civilians that can gather or build), in slot order.
pub fn idle_workers(defs: &Defs, world: &World, viewer: PlayerId) -> Vec<EntityId> {
    world
        .owned(viewer)
        .filter(|e| e.on_map() && e.unit.as_ref().is_some_and(|u| u.order == Order::Idle && u.queue.is_empty()))
        .filter(|e| e.unit_type().is_some_and(|u| matches!(defs.unit(u).class, UnitClass::Worker | UnitClass::Scholar | UnitClass::Caravan | UnitClass::FishingBoat)))
        .map(|e| e.id)
        .collect()
}

pub fn idle_military(defs: &Defs, world: &World, viewer: PlayerId) -> Vec<EntityId> {
    world
        .owned(viewer)
        .filter(|e| e.on_map() && is_military(defs, e) && e.unit.as_ref().is_some_and(|u| u.order == Order::Idle && u.queue.is_empty()))
        .map(|e| e.id)
        .collect()
}

pub fn centroid(world: &World, ids: &[EntityId]) -> Option<Vec2> {
    let mut s = Vec2::ZERO;
    let mut n = 0.0;
    for id in ids {
        if let Some(e) = world.entities.get(*id) {
            s += e.pos;
            n += 1.0;
        }
    }
    (n > 0.0).then(|| s / n)
}

/// Remove dead / garrisoned / invisible entities from the selection.
pub fn prune_selection(defs: &Defs, s: &mut Session) {
    let w = &s.game.world;
    let viewer = s.viewer;
    s.selection.retain(|id| w.entities.get(*id).is_some_and(|e| !e.dead && e.on_map() && (e.owner == viewer || fog::is_entity_visible(defs, w, viewer, e))));
    for g in s.input.groups.iter_mut() {
        g.retain(|id| w.entities.get(*id).is_some_and(|e| !e.dead));
    }
}

/// Select `ids`; units win over buildings, and only own entities may be multi-selected.
pub fn set_selection(s: &mut Session, ids: Vec<EntityId>) {
    s.selection = ids;
    s.input.targeting = Targeting::None;
}

// ---------------------------------------------------------------------------
// Orders
// ---------------------------------------------------------------------------

fn add_marker(s: &mut Session, pos: Vec2, now: f64, color: Color32) {
    s.input.markers.push(Marker { pos, time: now, color });
    if s.input.markers.len() > 16 {
        s.input.markers.remove(0);
    }
}

/// Right-click context order on an entity or the ground.
pub fn context_order(defs: &Defs, s: &mut Session, target: Option<EntityId>, ground: Option<Vec2>, shift: bool, alt: bool, now: f64) {
    let (cmds, marker) = context_commands(defs, &s.game.world, s.viewer, &s.selection, target, ground, shift, alt);
    for c in cmds {
        s.game.command(s.viewer, c);
    }
    if let Some((p, c)) = marker {
        add_marker(s, p, now, c);
    }
}

/// The commands a right-click would issue for the current selection.
#[allow(clippy::too_many_arguments)]
pub fn context_commands(
    defs: &Defs,
    w: &World,
    viewer: PlayerId,
    selection: &[EntityId],
    target: Option<EntityId>,
    ground: Option<Vec2>,
    shift: bool,
    alt: bool,
) -> (Vec<Command>, Option<(Vec2, Color32)>) {
    let mut cmds = Vec::new();
    let units = own_units(w, viewer, selection);
    if units.is_empty() {
        // buildings selected: set rally point
        let pos = target.and_then(|t| w.entities.get(t)).map(|e| e.pos).or(ground);
        let Some(pos) = pos else { return (cmds, None) };
        for b in selection {
            if w.entities.get(*b).is_some_and(|e| e.owner == viewer && e.is_building() && e.building_type().is_some_and(|bt| !defs.building_trains[bt.idx()].is_empty())) {
                cmds.push(Command::SetRally { building: *b, pos });
            }
        }
        let m = (!cmds.is_empty()).then_some((pos, pal::GOLD));
        return (cmds, m);
    }
    if let Some(tid) = target {
        let Some(t) = w.entities.get(tid) else { return (cmds, None) };
        let rel = w.relation(viewer, t.owner);
        let tpos = t.pos;
        match rel {
            Relation::Enemy => {
                let low = match t.kind {
                    EntityKind::Building(b) => t.hp < w.building_type_stat(defs, t.owner, b, BuildingStat::Hp) * defs.rules.capture_hp_frac,
                    _ => false,
                };
                let any_capture = units.iter().any(|u| w.entities.get(*u).is_some_and(|e| can_capture(defs, e)));
                let wonder = t.building_type().is_some_and(|b| defs.building(b).category == BuildingCategory::Wonder);
                if t.is_building() && low && any_capture && !wonder {
                    cmds.push(Command::Capture { units, target: tid });
                } else {
                    cmds.push(Command::Attack { units, target: tid, queue: shift });
                }
                return (cmds, Some((tpos, pal::RED)));
            }
            Relation::Own | Relation::Ally if t.is_building() => {
                let bt = t.building_type().unwrap();
                let bd = defs.building(bt);
                let max_hp = w.building_type_stat(defs, t.owner, bt, BuildingStat::Hp);
                let damaged = !t.is_constructed() || t.hp < max_hp - 0.5;
                let can_garrison = w.building_type_stat(defs, t.owner, bt, BuildingStat::Garrison) >= 1.0;
                let (mut gatherers, mut builders, mut traders, mut garrison, mut rest) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
                for u in &units {
                    let Some(e) = w.entities.get(*u) else { continue };
                    let ud = defs.unit(e.unit_type().unwrap());
                    let own = rel == Relation::Own;
                    let gather_ok = own
                        && t.is_constructed()
                        && bd.gather.as_ref().is_some_and(|g| match ud.class {
                            UnitClass::Scholar => g.resource == Some(Resource::Knowledge),
                            UnitClass::FishingBoat => g.needs == Some(DepositKind::Fish),
                            UnitClass::Worker => g.resource != Some(Resource::Knowledge) && g.needs != Some(DepositKind::Fish) && g.max_workers > 0,
                            _ => false,
                        });
                    if alt && can_garrison {
                        garrison.push(*u);
                    } else if ud.class == UnitClass::Caravan && own && (bd.is_city || bd.id.contains("market")) {
                        traders.push(*u);
                    } else if ud.build_rate > 0.0 && own && damaged && (!t.is_constructed() || !gather_ok) {
                        builders.push(*u);
                    } else if gather_ok {
                        gatherers.push(*u);
                    } else if ud.build_rate > 0.0 && own && damaged {
                        builders.push(*u);
                    } else {
                        rest.push(*u);
                    }
                }
                if !gatherers.is_empty() {
                    cmds.push(Command::Gather { units: gatherers, building: tid, queue: shift });
                }
                if !builders.is_empty() {
                    cmds.push(Command::Repair { units: builders, target: tid, queue: shift });
                }
                if !garrison.is_empty() {
                    cmds.push(Command::Garrison { units: garrison, target: tid });
                }
                if !traders.is_empty() {
                    // trade route from the farthest other own city/market
                    let from = w
                        .owned(viewer)
                        .filter(|e| e.id != tid && e.is_constructed())
                        .filter(|e| e.building_type().is_some_and(|b| defs.building(b).is_city || defs.building(b).id.contains("market")))
                        .max_by(|a, b| a.pos.distance_squared(tpos).total_cmp(&b.pos.distance_squared(tpos)))
                        .map(|e| e.id);
                    match from {
                        Some(from) => cmds.push(Command::Trade { units: traders, from, to: tid }),
                        None => cmds.push(Command::Move { units: traders, target: tpos, queue: shift, attack_move: false }),
                    }
                }
                if !rest.is_empty() {
                    cmds.push(Command::Move { units: rest, target: tpos, queue: shift, attack_move: false });
                }
                return (cmds, Some((tpos, pal::GREEN)));
            }
            Relation::Own | Relation::Ally => {
                let others: Vec<EntityId> = units.iter().copied().filter(|u| *u != tid).collect();
                if !others.is_empty() {
                    cmds.push(Command::Follow { units: others, target: tid });
                }
                return (cmds, Some((tpos, pal::GREEN)));
            }
            Relation::Neutral => {}
        }
    }
    let Some(g) = ground else { return (cmds, None) };
    // rare resource deposit with caravans
    let tile = Map::tile_of(g);
    if w.map.in_bounds(tile.x, tile.y) {
        if let Some(DepositKind::Rare(_)) = w.map.tile(tile.x, tile.y).deposit {
            let (car, others): (Vec<EntityId>, Vec<EntityId>) =
                units.iter().copied().partition(|u| w.entities.get(*u).and_then(|e| e.unit_type()).is_some_and(|t| defs.unit(t).class == UnitClass::Caravan));
            if !car.is_empty() {
                cmds.push(Command::WorkRare { units: car, tile });
                if !others.is_empty() {
                    cmds.push(Command::Move { units: others, target: g, queue: shift, attack_move: false });
                }
                return (cmds, Some((g, pal::GOLD)));
            }
        }
    }
    cmds.push(Command::Move { units, target: g, queue: shift, attack_move: false });
    (cmds, Some((g, pal::GREEN)))
}

/// macOS: a Control-click (without Cmd) is the platform's secondary click.
pub fn mac_ctrl_click(m: Modifiers) -> bool {
    cfg!(target_os = "macos") && m.ctrl && !m.mac_cmd
}

/// A widget was "right-clicked": a real secondary click, or a macOS Control-click.
pub fn secondary_clicked(ui: &egui::Ui, resp: &egui::Response) -> bool {
    resp.secondary_clicked() || (resp.clicked() && ui.input(|i| mac_ctrl_click(i.modifiers)))
}

/// A widget was left-clicked (and not by a macOS Control-click).
pub fn primary_clicked(ui: &egui::Ui, resp: &egui::Response) -> bool {
    resp.clicked() && !ui.input(|i| mac_ctrl_click(i.modifiers))
}

/// Targeting modes that can be aimed at a bare map point (e.g. on the minimap).
pub fn targets_ground(t: Targeting) -> bool {
    matches!(t, Targeting::AttackMove | Targeting::Patrol | Targeting::Rally)
}

/// Execute the current targeting mode at the cursor (left click).
pub fn apply_targeting(defs: &Defs, s: &mut Session, target: Option<EntityId>, ground: Option<Vec2>, shift: bool, now: f64) {
    let viewer = s.viewer;
    let units = own_units(&s.game.world, viewer, &s.selection);
    let keep = shift;
    match s.input.targeting {
        Targeting::None => {}
        Targeting::AttackMove => {
            if let Some(t) = target.filter(|t| s.game.world.entities.get(*t).is_some_and(|e| s.game.world.is_enemy(viewer, e.owner))) {
                s.game.command(viewer, Command::Attack { units, target: t, queue: shift });
                let p = s.game.world.entities.get(t).unwrap().pos;
                add_marker(s, p, now, pal::RED);
            } else if let Some(g) = ground {
                s.game.command(viewer, Command::Move { units, target: g, queue: shift, attack_move: true });
                add_marker(s, g, now, pal::RED);
            }
        }
        Targeting::Patrol => {
            if let Some(g) = ground {
                s.game.command(viewer, Command::Patrol { units, target: g });
                add_marker(s, g, now, pal::BLUE);
            }
        }
        Targeting::Garrison => {
            if let Some(t) = target {
                s.game.command(viewer, Command::Garrison { units, target: t });
                let p = s.game.world.entities.get(t).map_or(Vec2::ZERO, |e| e.pos);
                add_marker(s, p, now, pal::GREEN);
            }
        }
        Targeting::Rally => {
            let pos = target.and_then(|t| s.game.world.entities.get(t)).map(|e| e.pos).or(ground);
            if let Some(pos) = pos {
                let blds: Vec<EntityId> =
                    s.selection.iter().copied().filter(|id| s.game.world.entities.get(*id).is_some_and(|e| e.owner == viewer && e.is_building())).collect();
                for b in blds {
                    s.game.command(viewer, Command::SetRally { building: b, pos });
                }
                add_marker(s, pos, now, pal::GOLD);
            }
        }
        Targeting::Ability(i) => {
            let pos = target.and_then(|t| s.game.world.entities.get(t)).map(|e| e.pos).or(ground);
            s.game.command(viewer, Command::UseAbility { units, ability: i, target: pos });
            if let Some(p) = pos {
                add_marker(s, p, now, pal::GOLD);
            }
        }
        Targeting::Place(bt) => {
            if let Some(ghost) = s.input.placement {
                if ghost.valid {
                    let builders: Vec<EntityId> = units.iter().copied().filter(|u| s.game.world.entities.get(*u).is_some_and(|e| is_worker(defs, e))).collect();
                    s.game.command(viewer, Command::Build { units: builders, building: bt, origin: ghost.origin, queue: shift });
                    let c = Map::footprint_center(ghost.origin, defs.building(bt).footprint);
                    add_marker(s, c, now, pal::GOLD);
                    if keep {
                        return;
                    }
                } else {
                    crate::audio::cue(crate::audio::Cue::PlaceBlocked);
                    return; // invalid site: stay in placement mode
                }
            }
        }
    }
    if !keep {
        s.input.targeting = Targeting::None;
    }
}

// ---------------------------------------------------------------------------
// Frame handler
// ---------------------------------------------------------------------------

/// Pressed key events this frame (key, modifiers), excluding repeats.
fn pressed_keys(ctx: &egui::Context) -> Vec<(Key, Modifiers)> {
    ctx.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. } => Some((*key, *modifiers)),
                _ => None,
            })
            .collect()
    })
}

/// Remove a key press from this frame's input (so later handlers ignore it);
/// returns its modifiers if it was pressed.
pub fn take_key(ctx: &egui::Context, key: Key) -> Option<Modifiers> {
    ctx.input_mut(|i| {
        let pos = i.events.iter().position(|e| matches!(e, egui::Event::Key { key: k, pressed: true, repeat: false, modifiers, .. } if *k == key && !modifiers.command && !modifiers.ctrl))?;
        let m = match &i.events[pos] {
            egui::Event::Key { modifiers, .. } => *modifiers,
            _ => Modifiers::NONE,
        };
        i.events.remove(pos);
        Some(m)
    })
}

const DIGITS: [Key; 10] = [Key::Num0, Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];

pub struct FrameCtx<'a> {
    pub defs: &'a Defs,
    pub settings: &'a Settings,
    /// Window size in physical pixels.
    pub screen: Vec2,
    pub dt: f32,
    /// A modal (pause menu, dialog) is open: no world interaction.
    pub blocked: bool,
}

/// Handle world input for one frame. Call after all HUD panels/windows are laid out.
pub fn handle(ctx: &egui::Context, s: &mut Session, f: &FrameCtx) {
    let defs = f.defs;
    let ppp = ctx.pixels_per_point();
    let screen = f.screen;
    let now = ctx.input(|i| i.time);
    let to_px = |p: Pos2| Vec2::new(p.x * ppp, p.y * ppp);
    s.camera.aspect = screen.x / screen.y.max(1.0);
    prune_selection(defs, s);

    let (pointer, mods, scroll, zoom, mut primary_pressed, mut primary_released, primary_down, mut sec_pressed, mut sec_released, middle_down, dbl) = ctx.input(|i| {
        (
            i.pointer.latest_pos(),
            i.modifiers,
            i.smooth_scroll_delta,
            i.zoom_delta(),
            i.pointer.primary_pressed(),
            i.pointer.primary_released(),
            i.pointer.primary_down(),
            i.pointer.secondary_pressed(),
            i.pointer.secondary_released(),
            i.pointer.middle_down(),
            i.pointer.button_double_clicked(PointerButton::Primary),
        )
    });
    // macOS: Control-click is the system secondary click (one-button mice, trackpads
    // without two-finger click), so it issues context orders like a right click.
    if primary_pressed && mac_ctrl_click(mods) {
        primary_pressed = false;
        sec_pressed = true;
        s.input.ctrl_click = true;
    }
    if primary_released && s.input.ctrl_click {
        primary_released = false;
        sec_released = true;
        s.input.ctrl_click = false;
    }
    let over_ui = ctx.is_pointer_over_egui() || ctx.egui_is_using_pointer();
    let typing = ctx.text_edit_focused();

    // ---- hover & ground ------------------------------------------------------
    let world_pointer = pointer.filter(|_| !over_ui && !f.blocked);
    s.input.hovered = None;
    s.input.ground = None;
    s.input.placement = None;
    s.input.placement_error = None;
    // minimised / zero-sized window: nothing to pick or project
    if screen.x < 2.0 || screen.y < 2.0 {
        return;
    }
    if let Some(p) = world_pointer {
        let px = to_px(p);
        s.input.ground = ground_at(&s.camera, &s.game.world.map, px, screen);
        s.input.hovered = pick(defs, &s.game.world, &s.camera, s.viewer, px, screen);
    }

    // ---- placement ghost -------------------------------------------------------
    if let Targeting::Place(bt) = s.input.targeting {
        if let Some(g) = s.input.ground {
            let fp = defs.building(bt).footprint;
            let origin = Map::footprint_origin(g, fp);
            let res = production::can_place(defs, &s.game.world, s.viewer, bt, origin);
            s.input.placement_error = res.as_ref().err().cloned();
            s.input.placement = Some(PlacementGhost { building: bt, origin, valid: res.is_ok() });
        }
    }

    // ---- camera ----------------------------------------------------------------
    if !f.blocked {
        camera_control(ctx, s, f, pointer, over_ui, typing, scroll, zoom, middle_down);
    }

    if f.blocked {
        s.input.press = None;
        s.input.box_active = false;
        return;
    }

    // ---- mouse -------------------------------------------------------------------
    if primary_pressed {
        s.input.press = world_pointer;
        s.input.box_active = false;
    } else if !primary_down && !primary_released && s.input.press.is_some() {
        // the button was released outside the window: drop the pending click/box
        s.input.press = None;
        s.input.box_active = false;
    }
    if let (Some(start), Some(cur)) = (s.input.press, pointer) {
        if primary_down && s.input.targeting == Targeting::None && start.distance(cur) > 5.0 {
            s.input.box_active = true;
        }
    }
    if primary_released {
        if let Some(start) = s.input.press.take() {
            let cur = pointer.unwrap_or(start);
            if s.input.box_active {
                box_select(defs, s, to_px(start), to_px(cur), screen, mods.shift);
            } else if s.input.targeting != Targeting::None && !s.spectating() {
                let target = s.input.hovered;
                let ground = s.input.ground;
                apply_targeting(defs, s, target, ground, mods.shift, now);
            } else {
                // Cmd-click on macOS (Control-click is the right click there), Ctrl-click elsewhere
                click_select(defs, s, s.input.hovered, mods.shift, mods.command, dbl || (now - s.input.last_click.0 < 0.35 && s.input.last_click.1 == s.input.hovered && s.input.hovered.is_some()), screen, now);
            }
        }
        s.input.box_active = false;
    }
    if sec_pressed {
        s.input.right_press = world_pointer;
    }
    if sec_released && s.input.right_press.take().is_some() {
        if s.input.targeting != Targeting::None {
            s.input.targeting = Targeting::None;
        } else if !s.spectating() {
            let (t, g) = (s.input.hovered, s.input.ground);
            context_order(defs, s, t, g, mods.shift, mods.alt, now);
        }
    }

    // ---- hotkeys -----------------------------------------------------------------
    if !typing {
        hotkeys(ctx, s, f, now);
    }

    // ---- cursor ------------------------------------------------------------------
    if world_pointer.is_some() {
        match s.input.targeting {
            Targeting::None => {
                if let Some(h) = s.input.hovered {
                    let enemy = s.game.world.entities.get(h).is_some_and(|e| s.game.world.is_enemy(s.viewer, e.owner));
                    if enemy && !own_units(&s.game.world, s.viewer, &s.selection).is_empty() {
                        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                    } else {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                }
            }
            Targeting::Place(_) => ctx.set_cursor_icon(egui::CursorIcon::Move),
            _ => ctx.set_cursor_icon(egui::CursorIcon::Crosshair),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn camera_control(
    ctx: &egui::Context,
    s: &mut Session,
    f: &FrameCtx,
    pointer: Option<Pos2>,
    over_ui: bool,
    typing: bool,
    scroll: egui::Vec2,
    zoom: f32,
    middle_down: bool,
) {
    let dt = f.dt.min(0.1);
    let mut pan = Vec2::ZERO;
    let has_units = !own_units(&s.game.world, s.viewer, &s.selection).is_empty();
    if !typing {
        ctx.input(|i| {
            let d = |k: Key| i.key_down(k) && !i.modifiers.command && !i.modifiers.ctrl;
            if d(Key::ArrowUp) || (f.settings.wasd_pan && d(Key::W)) {
                pan.y += 1.0;
            }
            if d(Key::ArrowDown) || (f.settings.wasd_pan && !has_units && d(Key::S)) {
                pan.y -= 1.0;
            }
            if d(Key::ArrowLeft) || (f.settings.wasd_pan && !has_units && s.input.targeting == Targeting::None && d(Key::A)) {
                pan.x -= 1.0;
            }
            if d(Key::ArrowRight) || (f.settings.wasd_pan && d(Key::D)) {
                pan.x += 1.0;
            }
            if d(Key::Q) {
                s.camera.yaw -= 1.8 * dt;
            }
            if d(Key::E) {
                s.camera.yaw += 1.8 * dt;
            }
        });
    }
    pan *= f.settings.pan_speed;
    // edge scrolling
    if f.settings.edge_scroll && ctx.input(|i| i.focused) {
        if let Some(p) = pointer {
            let r = ctx.content_rect();
            let m = 4.0;
            let k = f.settings.edge_scroll_speed;
            if p.x <= r.left() + m {
                pan.x -= k;
            }
            if p.x >= r.right() - m {
                pan.x += k;
            }
            if p.y <= r.top() + m {
                pan.y += k;
            }
            if p.y >= r.bottom() - m {
                pan.y -= k;
            }
        }
    }
    if pan != Vec2::ZERO {
        s.camera.pan(-pan.x * 900.0 * dt, pan.y * 900.0 * dt);
    }
    // middle-drag rotates (and tilts)
    if middle_down {
        if let (Some(p), Some(last)) = (pointer, s.input.middle_last) {
            let d = p - last;
            s.camera.yaw += d.x * 0.008;
            s.camera.pitch = (s.camera.pitch - d.y * 0.004).clamp(0.55, 1.3);
        }
        s.input.middle_last = if over_ui && s.input.middle_last.is_none() { None } else { pointer };
    } else {
        s.input.middle_last = None;
    }
    // scroll: a mouse wheel zooms; on a trackpad (macOS reports the source) two-finger
    // scrolling drags the map and pinching zooms, unless the player prefers scroll-to-zoom
    if !over_ui {
        let source = ctx.input(|i| i.scroll_source());
        let trackpad = matches!(source, Some(MouseWheelSource::Trackpad | MouseWheelSource::Momentum));
        if trackpad && f.settings.trackpad_pan {
            if scroll != egui::Vec2::ZERO {
                s.camera.pan(scroll.x, scroll.y);
            }
        } else if scroll.y.abs() > 0.0 {
            s.camera.zoom(scroll.y / 50.0);
        }
        // trackpad two-finger rotation turns the map with the fingers
        let rot = ctx.input(|i| i.rotation_delta());
        if rot.abs() > 1e-5 {
            s.camera.yaw -= rot;
        }
        if (zoom - 1.0).abs() > 1e-4 {
            s.camera.distance = (s.camera.distance / zoom).clamp(s.camera.min_distance, s.camera.max_distance);
        }
    }
    let (mw, mh) = (s.game.world.map.w as f32, s.game.world.map.h as f32);
    s.camera.clamp_to(mw, mh);
}

fn box_select(defs: &Defs, s: &mut Session, a: Vec2, b: Vec2, screen: Vec2, shift: bool) {
    let min = a.min(b);
    let max = a.max(b);
    let w = &s.game.world;
    let proj = Proj::new(&s.camera, screen);
    let inside = |e: &Entity| entity_screen(defs, w, &proj, e).is_some_and(|p| p.x >= min.x && p.x <= max.x && p.y >= min.y && p.y <= max.y);
    let mut units: Vec<EntityId> = w.owned(s.viewer).filter(|e| e.is_unit() && e.on_map() && inside(e)).map(|e| e.id).collect();
    if units.is_empty() {
        units = w.owned(s.viewer).filter(|e| e.is_building() && inside(e)).map(|e| e.id).collect();
    }
    if shift {
        let mut sel: Vec<EntityId> = s.selection.iter().copied().filter(|id| w.entities.get(*id).is_some_and(|e| e.owner == s.viewer)).collect();
        for u in units {
            if !sel.contains(&u) {
                sel.push(u);
            }
        }
        set_selection(s, sel);
    } else if !units.is_empty() || !shift {
        set_selection(s, units);
    }
}

#[allow(clippy::too_many_arguments)]
fn click_select(defs: &Defs, s: &mut Session, hit: Option<EntityId>, shift: bool, ctrl: bool, double: bool, screen: Vec2, now: f64) {
    s.input.last_click = (now, hit);
    let viewer = s.viewer;
    let Some(id) = hit else {
        if !shift {
            set_selection(s, Vec::new());
        }
        return;
    };
    let w = &s.game.world;
    let Some(e) = w.entities.get(id) else { return };
    let own = e.owner == viewer;
    if (double || ctrl) && own {
        // all own entities of this type visible on screen
        let kind = e.kind;
        let proj = Proj::new(&s.camera, screen);
        let mut sel: Vec<EntityId> = w
            .owned(viewer)
            .filter(|o| o.kind == kind && o.on_map())
            .filter(|o| entity_screen(defs, w, &proj, o).is_some_and(|p| in_view(p, screen)))
            .map(|o| o.id)
            .collect();
        if shift {
            for x in s.selection.iter() {
                if !sel.contains(x) {
                    sel.push(*x);
                }
            }
        }
        set_selection(s, sel);
        return;
    }
    if shift && own {
        let mut sel: Vec<EntityId> = s.selection.iter().copied().filter(|x| w.entities.get(*x).is_some_and(|e| e.owner == viewer)).collect();
        if let Some(i) = sel.iter().position(|x| *x == id) {
            sel.remove(i);
        } else {
            sel.push(id);
        }
        set_selection(s, sel);
    } else {
        set_selection(s, vec![id]);
    }
}

fn hotkeys(ctx: &egui::Context, s: &mut Session, f: &FrameCtx, now: f64) {
    let defs = f.defs;
    let viewer = s.viewer;
    let spectator = s.spectating();
    for (key, m) in pressed_keys(ctx) {
        let cmd = m.command || m.ctrl;
        if let Some(d) = DIGITS.iter().position(|k| *k == key) {
            if cmd {
                // only own entities can be grouped (an inspected enemy is not)
                let w = &s.game.world;
                s.input.groups[d] = s.selection.iter().copied().filter(|id| w.entities.get(*id).is_some_and(|e| e.owner == viewer)).collect();
            } else if m.shift {
                let mut sel = s.selection.clone();
                for id in &s.input.groups[d] {
                    if !sel.contains(id) {
                        sel.push(*id);
                    }
                }
                set_selection(s, sel);
            } else if !s.input.groups[d].is_empty() {
                set_selection(s, s.input.groups[d].clone());
                if s.input.last_group_tap.0 == d && now - s.input.last_group_tap.1 < 0.45 {
                    if let Some(c) = centroid(&s.game.world, &s.selection) {
                        s.camera.target = c;
                    }
                }
                s.input.last_group_tap = (d, now);
            }
            continue;
        }
        if cmd {
            continue;
        }
        match key {
            Key::Escape => {
                if s.input.targeting != Targeting::None {
                    s.input.targeting = Targeting::None;
                } else {
                    s.input.open_menu = true;
                }
            }
            Key::A => {
                if !spectator && !own_units(&s.game.world, viewer, &s.selection).is_empty() {
                    s.input.targeting = Targeting::AttackMove;
                }
            }
            Key::S => {
                let units = own_units(&s.game.world, viewer, &s.selection);
                if !units.is_empty() && !spectator {
                    s.game.command(viewer, Command::Stop { units });
                }
            }
            Key::H => {
                let cap = s.game.world.player(viewer).capital.filter(|c| s.game.world.entities.alive(*c));
                let cap = cap.or_else(|| s.game.world.cities(defs, viewer).next().map(|e| e.id));
                if let Some(c) = cap {
                    let pos = s.game.world.entities.get(c).unwrap().pos;
                    s.camera.target = pos;
                    set_selection(s, vec![c]);
                }
            }
            Key::Period => cycle_idle(defs, s, true, m.shift),
            Key::Comma => cycle_idle(defs, s, false, m.shift),
            Key::Delete | Key::Backspace => {
                let own: Vec<EntityId> = s.selection.iter().copied().filter(|id| s.game.world.entities.get(*id).is_some_and(|e| e.owner == viewer)).collect();
                if !own.is_empty() && !spectator {
                    s.game.command(viewer, Command::Delete { entities: own });
                    s.selection.clear();
                }
            }
            Key::F1 => s.speed = 0.5,
            Key::F2 => s.speed = 1.0,
            Key::F3 => s.speed = 1.5,
            Key::F4 => s.speed = 2.0,
            Key::T => s.input.toggle_tech = true,
            Key::P | Key::Pause => s.paused = !s.paused,
            Key::Tab => s.input.toggle_scores = true,
            Key::Space => {
                if let Some(p) = s.hud.last_alert {
                    s.camera.target = p;
                }
            }
            _ => {}
        }
    }
}

/// Select the next idle worker (or military unit) and centre on it; with
/// `all`, select every idle one.
pub fn cycle_idle(defs: &Defs, s: &mut Session, workers: bool, all: bool) {
    let list = if workers { idle_workers(defs, &s.game.world, s.viewer) } else { idle_military(defs, &s.game.world, s.viewer) };
    if list.is_empty() {
        return;
    }
    if all {
        if let Some(c) = centroid(&s.game.world, &list) {
            s.camera.target = c;
        }
        set_selection(s, list);
        return;
    }
    let cyc = if workers { &mut s.input.idle_worker_cycle } else { &mut s.input.idle_mil_cycle };
    *cyc = (*cyc + 1) % list.len();
    let id = list[*cyc];
    if let Some(e) = s.game.world.entities.get(id) {
        s.camera.target = e.pos;
    }
    set_selection(s, vec![id]);
}

// ---------------------------------------------------------------------------
// Overlays (box, markers, targeting hint)
// ---------------------------------------------------------------------------

pub fn draw_overlays(ctx: &egui::Context, s: &mut Session, defs: &Defs, screen: Vec2) {
    let ppp = ctx.pixels_per_point();
    let painter = ctx.layer_painter(egui::LayerId::background());
    let now = ctx.input(|i| i.time);
    // box selection
    if s.input.box_active {
        if let (Some(a), Some(b)) = (s.input.press, ctx.input(|i| i.pointer.latest_pos())) {
            let r = egui::Rect::from_two_pos(a, b);
            painter.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(232, 186, 92, 28));
            painter.rect_stroke(r, 0.0, Stroke::new(1.0, pal::GOLD), egui::StrokeKind::Inside);
        }
    }
    // order markers: shrinking ring on the ground (few and short-lived)
    s.input.markers.retain(|m| now - m.time < 0.7);
    for m in &s.input.markers {
        let t = ((now - m.time) / 0.7) as f32;
        let h = s.game.world.map.height_at(m.pos).max(0.0) + 0.05;
        let pts: Vec<Pos2> = (0..12)
            .filter_map(|i| {
                let a = i as f32 / 12.0 * std::f32::consts::TAU;
                let r = 1.1 * (1.0 - t * 0.7);
                s.camera.world_to_screen(Vec3::new(m.pos.x + a.cos() * r, h, m.pos.y + a.sin() * r), screen).map(|p| Pos2::new(p.x / ppp, p.y / ppp))
            })
            .collect();
        if pts.len() == 12 {
            let a = ((1.0 - t) * 255.0) as u8;
            painter.add(egui::Shape::closed_line(pts, Stroke::new(2.0, Color32::from_rgba_unmultiplied(m.color.r(), m.color.g(), m.color.b(), a))));
        }
    }
    // targeting hint near the cursor
    if let Some(p) = ctx.input(|i| i.pointer.latest_pos()) {
        let hint = match s.input.targeting {
            Targeting::None => None,
            Targeting::AttackMove => Some(("Attack-move: click a target or ground".to_string(), pal::RED)),
            Targeting::Patrol => Some(("Patrol: click a destination".to_string(), pal::BLUE)),
            Targeting::Garrison => Some(("Garrison: click a building".to_string(), pal::GREEN)),
            Targeting::Rally => Some(("Rally point: click a location".to_string(), pal::GOLD)),
            Targeting::Ability(_) => Some(("Ability: click a location".to_string(), pal::GOLD)),
            Targeting::Place(bt) => {
                let name = defs.building(bt).name.clone();
                match &s.input.placement_error {
                    Some(e) => Some((format!("{name}: {e}"), pal::RED)),
                    None => Some((format!("Place {name} (Shift: keep placing, right-click: cancel)"), pal::GREEN)),
                }
            }
        };
        if let Some((text, col)) = hint {
            let font = egui::FontId::proportional(13.0);
            let g = painter.layout_no_wrap(text, font, col);
            let r = egui::Rect::from_min_size(p + egui::vec2(18.0, 20.0), g.size()).expand(4.0);
            painter.rect_filled(r, 3.0, Color32::from_rgba_unmultiplied(18, 15, 12, 228));
            painter.galley(r.min + egui::vec2(4.0, 4.0), g, col);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> (Defs, World) {
        let defs = sovereign_sim::data::load_embedded();
        let w = World::new_flat(&defs, 64, 64, 2);
        (defs, w)
    }

    #[test]
    fn context_orders_follow_target() {
        let (defs, mut w) = world();
        let worker = defs.line_tiers[defs.line_id("worker").unwrap().idx()][0];
        let spear = defs.line_tiers[defs.line_id("heavy_inf").unwrap().idx()][0];
        let farm = defs.building_id("farm").unwrap();
        let city = defs.city_building().unwrap();
        let wk = w.spawn_unit(&defs, 0, worker, Vec2::new(10.0, 10.0));
        let enemy = w.spawn_unit(&defs, 1, spear, Vec2::new(30.0, 30.0));
        let f = w.spawn_building(&defs, 0, farm, IVec2::new(14, 14), true);
        let site = w.spawn_building(&defs, 0, farm, IVec2::new(20, 14), false);
        let c = w.spawn_building(&defs, 0, city, IVec2::new(2, 30), true);
        let sel = vec![wk];
        let cmd = |t: Option<EntityId>, g: Option<Vec2>, alt: bool| context_commands(&defs, &w, 0, &sel, t, g, false, alt).0;
        assert!(matches!(cmd(Some(f), None, false).as_slice(), [Command::Gather { .. }]));
        assert!(matches!(cmd(Some(site), None, false).as_slice(), [Command::Repair { .. }]));
        assert!(matches!(cmd(Some(enemy), None, false).as_slice(), [Command::Attack { .. }]));
        assert!(matches!(cmd(Some(c), None, true).as_slice(), [Command::Garrison { .. }]));
        assert!(matches!(cmd(None, Some(Vec2::new(5.0, 5.0)), false).as_slice(), [Command::Move { attack_move: false, .. }]));
        // buildings only: rally point
        let (cmds, _) = context_commands(&defs, &w, 0, &[c], None, Some(Vec2::new(8.0, 8.0)), false, false);
        assert!(matches!(cmds.as_slice(), [Command::SetRally { .. }]));
        // enemy units are never ordered
        let (cmds, _) = context_commands(&defs, &w, 0, &[enemy], None, Some(Vec2::new(8.0, 8.0)), false, false);
        assert!(cmds.is_empty());
    }

    #[test]
    fn clockwise_finger_rotation_turns_the_map_clockwise() {
        // the rotate gesture applies `yaw -= rot` with egui's clockwise-positive rot
        let screen = Vec2::new(1280.0, 800.0);
        let mut cam = Camera::default();
        cam.jump_to(Vec2::new(64.0, 64.0));
        cam.aspect = screen.x / screen.y;
        let c = cam.world_to_screen(Vec3::new(64.0, 0.0, 64.0), screen).unwrap();
        let p = Vec3::new(70.0, 0.0, 64.0);
        let a = cam.world_to_screen(p, screen).unwrap() - c;
        cam.yaw -= 0.05;
        let b = cam.world_to_screen(p, screen).unwrap() - c;
        // screen y points down: a positive cross product is a visually clockwise turn
        assert!(a.perp_dot(b) > 0.0, "{a:?} -> {b:?}");
    }

    #[test]
    fn pick_finds_unit_under_its_projection_and_building_footprint() {
        let (defs, mut w) = world();
        let spear = defs.line_tiers[defs.line_id("heavy_inf").unwrap().idx()][0];
        let farm = defs.building_id("farm").unwrap();
        let u = w.spawn_unit(&defs, 0, spear, Vec2::new(32.0, 32.0));
        let b = w.spawn_building(&defs, 0, farm, IVec2::new(40, 40), true);
        let mut cam = Camera::default();
        cam.jump_to(Vec2::new(34.0, 34.0));
        let screen = Vec2::new(1280.0, 800.0);
        cam.aspect = screen.x / screen.y;
        let px = entity_screen(&defs, &w, &Proj::new(&cam, screen), w.entities.get(u).unwrap()).unwrap();
        // the cached projection matches the camera's own
        let direct = cam.world_to_screen(anchor(&w, &defs, w.entities.get(u).unwrap()), screen).unwrap();
        assert!(px.distance(direct) < 1e-3);
        assert_eq!(pick(&defs, &w, &cam, 0, px, screen), Some(u));
        let bc = cam.world_to_screen(Vec3::new(41.5, w.map.height_at(Vec2::new(41.5, 41.5)), 41.5), screen).unwrap();
        assert_eq!(pick(&defs, &w, &cam, 0, bc, screen), Some(b));
        // ground pick round-trips through the projection
        let g = ground_at(&cam, &w.map, bc, screen).unwrap();
        assert!(g.distance(Vec2::new(41.5, 41.5)) < 0.05, "{g:?}");
    }
}
