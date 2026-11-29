//! Healing: garrison, healer/supply auras, `city_heal`, `cavalry_regen`,
//! `Ability::Regenerate` and the optional idle heal (`rules.idle_heal_frac`).
//! All sources are summed, multiplied by `mods.heal_rate` and capped at max hp.
//! Several healer auras covering one unit do not stack (the strongest applies).

use super::*;
use crate::entity::Order;
use crate::map::Map;
use crate::systems::territory;
use rayon::prelude::*;

pub(super) fn update(defs: &Defs, world: &mut World, ctx: &Ctx) {
    let dt = world.dt(defs);
    let heals: Vec<(usize, f32)> = {
        let w: &World = world;
        let aura = aura_rates(defs, w);
        w.entities
            .slots()
            .par_iter()
            .enumerate()
            .filter_map(|(i, s)| {
                let e = s.as_ref()?;
                let rate = heal_rate(defs, w, ctx, &aura, i, e)?;
                let max = w.max_hp(defs, e);
                let mult = w.players[e.owner as usize].mods.heal_rate;
                Some((i, (e.hp + rate * mult * dt).min(max)))
            })
            .collect()
    };
    for (i, hp) in heals {
        if let Some(e) = world.entities.by_index_mut(i) {
            if !e.dead && hp > e.hp {
                e.hp = hp;
            }
        }
    }
}

/// (slot, hp/s) from healer and supply auras, sorted by slot, strongest per slot.
fn aura_rates(defs: &Defs, w: &World) -> Vec<(usize, f32)> {
    let mut out: Vec<(usize, f32)> = Vec::new();
    for (hi, slot) in w.entities.slots().iter().enumerate() {
        let Some(h) = slot else { continue };
        let Some(ut) = h.unit_type() else { continue };
        if h.dead || !h.on_map() || h.owner == NEUTRAL {
            continue;
        }
        for a in &defs.unit(ut).abilities {
            let (radius, rate) = match a {
                Ability::Heal { radius, heal_per_sec } | Ability::Supply { radius, heal_per_sec } => (*radius, *heal_per_sec),
                _ => continue,
            };
            if rate <= 0.0 || radius <= 0.0 {
                continue;
            }
            w.spatial.query(h.pos, radius + 0.5, |j| {
                if j == hi {
                    return;
                }
                let Some(t) = w.entities.by_index(j) else { return };
                if t.is_unit() && !t.dead && t.on_map() && w.is_friendly(h.owner, t.owner) && t.pos.distance(h.pos) <= radius {
                    out.push((j, rate));
                }
            });
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)));
    out.dedup_by_key(|a| a.0);
    out
}

/// Total healing in hp/s (before `heal_rate`) for a damaged unit, or None.
fn heal_rate(defs: &Defs, w: &World, ctx: &Ctx, aura: &[(usize, f32)], i: usize, e: &Entity) -> Option<f32> {
    let ut = e.unit_type()?;
    let u = e.unit.as_ref()?;
    if e.dead || e.owner == NEUTRAL {
        return None;
    }
    let max = w.max_hp(defs, e);
    if e.hp >= max {
        return None;
    }
    let mut rate = 0.0f32;
    if u.garrisoned_in.is_some() {
        // `rules.idle_heal_frac` covers "garrisoned or idle in own territory": a
        // garrison is never slower than idling outside.
        rate += GARRISON_HEAL_FRAC.max(defs.rules.idle_heal_frac) * max;
    } else {
        if let Ok(k) = aura.binary_search_by_key(&i, |a| a.0) {
            rate += aura[k].1;
        }
        let out_of_combat = u.since_combat >= OUT_OF_COMBAT;
        let mut own_territory: Option<bool> = None;
        let mut in_own = || *own_territory.get_or_insert_with(|| territory::owner_at(w, Map::tile_of(e.pos)) == e.owner);
        if Ctx::flag(&ctx.city_heal, e.owner) && in_own() {
            rate += CITY_HEAL_FRAC * max;
        }
        let ud = defs.unit(ut);
        if out_of_combat {
            if is_cavalry(ud.class) && Ctx::flag(&ctx.cavalry_regen, e.owner) {
                rate += CAVALRY_REGEN_FRAC * max;
            }
            for a in &ud.abilities {
                if let Ability::Regenerate { per_sec } = a {
                    rate += per_sec.max(0.0);
                }
            }
            let idle = defs.rules.idle_heal_frac;
            if idle > 0.0 && u.order == Order::Idle && in_own() {
                rate += idle * max;
            }
        }
    }
    (rate > 0.0).then_some(rate)
}
