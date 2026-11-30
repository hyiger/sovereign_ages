# Sovereign Ages — Game Design

Sovereign Ages is an original real-time strategy game about raising a nation
from its founding to the digital age. It belongs to the "history-spanning RTS
with national borders" genre: a compact economy driven by gather-rate caps,
territory that projects from cities and forts, attrition that punishes deep
invasions, eight eras of progress gated by research, governments with heroic
leaders, and a turn-based conquest campaign over a province map. All names,
nations, units, numbers and visuals are original to this project.

Primary mode: **solo play** against computer opponents (skirmish and Grand Campaign).

## 1. Scale and feel

| Quantity | Value |
|---|---|
| Tile | 1 world unit. Maps are 128–288 tiles square. |
| Sim rate | 20 ticks/s, deterministic. |
| Walking speed | civilians 2.2 t/s, infantry 1.9–2.2, cavalry 3.2–3.8, vehicles 2.8–4, ships 2.6–4.5, aircraft 7–10 |
| Unit radius | 0.3 (infantry) – 0.6 (siege/tanks) – 0.9 (large ships) |
| Building footprints | farm 3×3, most buildings 3×3, city 4×4, wonders 5×5 |
| City influence radius | 14 tiles base (grows with Civic research) |
| Typical match | 25–60 minutes on a Medium map |

## 2. Resources and economy

Six resources: **Food, Timber, Ore, Gold, Knowledge, Fuel**.

* **Workers are assigned to gather buildings** and produce income continuously
  while working there (no carrying/drop-off). Income per worker per second =
  `unit.gather_rate × mods.gather_rate[res]`.
* **Gather caps**: each resource has a *per-minute cap* (`Mods::gather_cap`).
  Gathered income beyond the cap is lost. Caps start at `rules.base_gather_cap`
  and are raised mainly by the **Commerce** research track and economy techs.
  The HUD shows each resource's current rate and cap; when a rate is at its
  cap the number turns amber.
* Trickle income (`Effect::Income`, e.g. each City Center gives a little Gold
  and Food) is not subject to caps.
* Sources
  * Food — Farms (3×3, max 5 per city, within 9 tiles of the city, 4 workers
    each) and Fishing Boats on Fish shoals (worked from a Dock).
  * Timber — Lumber Camp placed near Forest tiles; up to 6 workers; the camp
    needs ≥ 4 forest tiles within its work radius (5) to operate at full rate
    (rate scales with forest tiles / 8, clamped 0.5..1).
  * Ore — Mine placed on an Ore deposit; up to 6 workers.
  * Fuel — Oil Well on an Oil deposit (Steam Era+); up to 4 workers.
  * Gold — Caravans trading between two of your Cities/Markets (gold per trip =
    route length × `rules.caravan_gold_per_tile` × `mods.caravan_income`),
    Caravans working Rare resources, City trickle, and Market sales.
  * Knowledge — Scholars working at an Academy (up to 8 per Academy).
* **Market** (one per player is enough): buy/sell Food, Timber, Ore, Fuel for
  Gold in lots of 100. Prices start at `rules.market_base_price` and drift by
  `rules.market_drift` per lot traded (buying raises, selling lowers), recovering
  1 %/10 s toward base. Sale returns 70 % of the buy price before `MarketBonus`.
* **Idle workers** automatically look for the nearest gather building with a
  free slot within 12 tiles after 3 seconds idle; newly trained workers go to
  the building's rally target if it is a gather building.

## 3. Population, cities, territory

* **Population cap**: `rules.base_pop_cap` (30) + Martial track bonuses, capped at
  `rules.max_pop_cap` (200). Units in training reserve population.
* **Cities**: a City Center founds a city. City limit = `rules.base_city_limit` (2)
  + Civic track bonuses. Cities must be ≥ 20 tiles from other cities and may
  be founded in own or unclaimed territory (not enemy territory). Each new city
  costs 25 % more than the previous one. The first city is the **capital**
  (if lost, the oldest remaining city becomes capital).
* **Territory**: buildings with `influence > 0` (City Centers, Forts, Towers,
  some wonders) project influence over tiles within `influence × mods.influence`
  tiles. Each tile goes to the player with the strongest influence
  (strength = 1 − d/r, cities ×1.5); ties keep the previous owner. Buildings
  with `own_territory` placement can only be built inside your territory.
* **Attrition**: enemy *military* land units inside your territory take
  `rules.attrition_frac_per_sec × max_hp × attacker_mods.attrition ×
  (1 − victim_mods.attrition_resist)` damage per second after
  `rules.attrition_grace` seconds. Units within a friendly Supply Wagon's aura
  are immune. Attrition cannot kill a unit below 10 % hp... except at Civic
  level 5+ where it can (Special `lethal_attrition`).
* **Capture**: units with `Ability::Capture` (most infantry) can capture an
  enemy City Center whose hp is below `rules.capture_hp_frac` by standing
  adjacent for `rules.capture_time` seconds while no enemy military unit is
  within 6 tiles of the city. The city changes owner at 50 % hp together with
  every building whose `city` is that city; its garrison is ejected. Other
  buildings can be captured the same way if they are not Wonders.
* **Cities cannot be destroyed by damage** — a City Center's hp never drops below 1
  from attacks; it must be captured (its owner may still delete it). All other
  buildings are destroyed at 0 hp.

## 4. Eras and research

Eight eras: **Founding, Bronze, Iron, Feudal, Renaissance, Steam, Machine,
Digital** (indices 0–7). Advancing is researched at a City Center (cost and time
from `eras.ron`) and requires `min_techs` researched non-upgrade techs.

Four **research tracks** are researched at the **Academy**: Martial, Civic,
Commerce, Science. Each has levels 1–7; level *L* requires era ≥ *L* − 1
(level 1 is available in the Founding Era) and level *L−1*.

| Track | Each level grants (typical) |
|---|---|
| Martial | +pop cap (+15 at L1…), cheaper line upgrades, military hp +3 % |
| Civic | +1 city at L1/L3/L5, +territory (+10 %), +attrition (+25 %), governments tier at L1/L3/L5 |
| Commerce | +gather caps (≈ +35 % each level), caravan income +10 % |
| Science | research cost −5 %, build speed +5 %, Knowledge cap +, unlocks Oil at Steam |

Building-specific techs (Granary, Lumber Mill, Foundry, Temple, Academy…) add
gather-rate bonuses, healing, building hp, etc.

**Unit lines** upgrade in place: each line has one standard unit per era it
spans; researching the generated `upgrade_<unit>` tech at a building that trains
the line upgrades all future production of that line (existing units also
convert: hp keeps its fraction). Nation-unique units replace the same-era tier.

## 5. Military

Armor classes: Civilian, Infantry, Ranged, Cavalry, Siege, Armored, Ship,
Aircraft, Building. Damage = `attack.damage × bonus_vs[target class] × (1 −
target armor)`, minimum 1. Rock-paper-scissors core:

* Heavy infantry (spears/pikes/…/anti-tank) ×2 vs Cavalry and ×1.5 vs Armored (late).
* Light infantry (raiders/skirmishers) ×1.5 vs Ranged and Siege; captures fast.
* Ranged infantry (archers → musketeers → riflemen → machine gunners) ×1.5 vs Infantry.
* Light cavalry ×2 vs Ranged and Siege; fast raiders.
* Heavy cavalry ×1.5 vs Infantry; strong charge (no bonus vs spears).
* Ranged cavalry: kiting, ×1.25 vs Infantry.
* Siege (rams → catapults → cannons → artillery) ×4 vs Building, splash; weak in melee.
* Armor (Machine+) strong all-rounder, weak to anti-tank infantry and aircraft.
* Ships: light ships fast vs boats/subs; heavy ships bombard land and ships.
* Aircraft (Machine+): fighters ×2 vs Aircraft; bombers ×3 vs Building/Armored; need Airfield; AntiAir ×3 vs Aircraft.

Buildings with attacks (City Center, Tower, Fort) shoot arrows/bullets; each
garrisoned unit adds +1 projectile (max 5 per volley).

Stances: Aggressive (chase within sight), Defensive (engage within range+3 then
return home), Stand Ground, Passive (civilians, scouts, spies).

**Explore** (any unit that can move; X or the command card, Shift queues it after
the current orders; pressing it again on a unit already exploring keeps its way).
The unit scouts on its own: it heads for an unexplored tile it can reach in its own
domain (land units over land, fords and bridges, never ferried; ships over water;
aircraft anywhere) and picks the next one as soon as it has seen the current one,
so that it does not walk over land it has already discovered:
* It sweeps in lanes, like a lawnmower or a hand kept on a maze wall: each unit keeps
  the land explored before (or the map's edge) about one sight radius away on one
  side, left or right at random per unit, so each lane just touches the last and no
  strip is left between them. On open land it circles the unknown from its rim
  inward; at a coast, the map's edge or a dead end it turns along it.
* A small unexplored pocket within reach (a corner, a cove, a gap between lanes) is
  finished before it moves on, instead of being fetched later by a long walk back.
* Among the targets that fit, it prefers short paths, little of them over land
  already explored, its current heading (no zig-zag back over known ground) and,
  a little, unknown land around the target. The target is drawn at random among the
  few that score about as well as the best, and the side kept to is drawn per unit,
  so two scouts or two games take different routes. The randomness comes from the
  match seed, the unit and a per-unit counter, so it is deterministic.
* Explorers of the same player share the work: land near the target of another
  explorer that is nearer to it is left to that one (an explorer with nothing else
  left is done), and targets close to others' are avoided (several scouts fan out).

On Medium land maps a lone scout walks about a fifth of its way over land it had
discovered before (the order before the lane sweeps: two fifths; walking to the
nearest unexplored tile every time: a third) and finishes a fifth sooner; in the
first minutes it discovers a little less, as it finishes the land around home first.

The unit walks the search's own route, which goes around known dangers — enemy
towers, forts and cities seen or remembered, and enemy armies in sight, within their
attack range + 4 tiles — and plans again when a newly seen tower or city lies across
the rest of its way, when an enemy army it sees stands across the next stretch of its
way (also on the way home), or when it is hit. Land inside the zone of an enemy
building is only looked at from outside it; what cannot be seen from there is
guarded and left alone. When targets are otherwise alike, enemy territory is avoided
(land military units suffer attrition there). A walk that fails or a unit stuck at
the end of its way plans again and avoids that target from then on (three picks in a
row without getting anywhere end exploring). When nothing the unit can reach is left
unexplored (other islands may remain), the owner is told once ("Scout finished
exploring and is returning home", or "Scout explored all it can safely reach and is
returning home" when guarded land is left) and the unit walks home along a planned
route to its nearest city (else the nearest tile of its own territory; else it stays
put) and goes Idle; with an order queued behind Explore it carries on with that
instead. Any new order replaces Explore; garrisoning drops it. Explorers never chase:
only an Aggressive military explorer that is attacked fights back (within 8 tiles of
where the fight began, also on its way home), then resumes.

## 6. Governments and leaders

A **Capitol** building (one per player) lets you adopt a government. Tiers unlock
with Civic track levels 1, 3, 5 (`Effect::UnlockGovernmentTier`). Each tier has
two governments; adopting one replaces the previous government and grants its
**Leader** (a hero unit, pop 0, respawns at the Capitol 60 s after death).
Leaders have one active ability (Rally, Forced March, Entrench) plus a passive
aura defined by the government.

## 7. Wonders

Ten original wonders across the eras (e.g. *The Ember Ziggurat*, *The Tide
Colossus*, *The Hall of Ten Thousand Scrolls*…). One of each per match (the
first to complete it owns it). Each grants empire-wide effects while standing
and **wonder points** (more for later eras). Wonders are 5×5 and project
territory.

## 8. Nations

Eighteen original nations, each with 2–3 **powers** (data-driven `Effect`s,
some using `Special` keys below) and 1–2 **unique units** replacing a standard
tier. Nations are fictional cultures with invented names; no real-world nation
or a specific existing game's roster is used.

### Special effect keys (implemented in code)

| Key | System | Meaning |
|---|---|---|
| `free_first_farm` | production | first farm of each city is free |
| `instant_upgrade` | production | line upgrades complete instantly |
| `fast_capture` | combat | capture time halved |
| `city_heal` | combat | units in own territory heal 1 % hp/s |
| `no_attrition_taken` | territory | own units ignore attrition |
| `lethal_attrition` | territory | attrition can kill |
| `ship_cost_half_timber` | production | ships cost 50 % less Timber |
| `scholar_double` | economy | scholars gather ×1.5 Knowledge |
| `caravan_vision` | fog | caravans have +50 % sight and reveal route |
| `start_extra_city` | game setup | start with a second (village) City Center |
| `free_workers_on_city` | production | each new city spawns 2 free workers |
| `loot_on_kill` | combat | gain 25 % of killed unit's cost as Gold |
| `knowledge_from_buildings` | economy | +1 Knowledge/min per standing building |
| `fast_build` | production | builders work +25 % faster |
| `border_forts` | territory | forts/towers project +50 % influence |
| `cavalry_regen` | combat | cavalry regenerate 0.5 % hp/s out of combat |

## 9. Victory

Conquest (all enemy cities destroyed/captured and no enemy units able to found
cities), Territory (hold `territory_frac` of land for `territory_hold` s),
Wonder (accumulate `wonder_points`), Time limit (highest score). A player is
eliminated when they have no cities and no worker units (or after 60 s with no
cities). Score = 1 per 10 resources gathered + 5/unit killed + 25/building razed
+ 100/era + territory % × 5 + wonder points × 20.

## 10. AI

Six difficulties (Easiest → Toughest) and five personalities. Difficulty scales
reaction time (think every 2.0 s → 0.4 s), economic efficiency (worker targets,
idle detection), army composition quality (counters), attack timing, and at
Tough/Toughest a gather bonus (+15 %/+30 % gather rate of every resource,
applied in `Mods::compute` for `Controller::Ai`; caps unchanged). The AI follows a build
order (workers → farms/lumber/mine → barracks → academy → second city …),
expands to new cities when the city limit allows, researches tracks, advances
eras, builds counters to the enemy's army, defends its cities, and launches
attack waves with siege at its target city. Its scout circles home, visits far
points and stale enemy cities, then explores on its own (the Explore order). It
uses only `Command`s.

## 11. Grand Campaign

A turn-based conquest of a fictional continent of ~30 provinces split among up to
6 empires. Each turn: collect **tribute** from provinces, buy reinforcements
and **bonus cards**, move armies one province. Attacking an enemy province
starts a real-time battle on a map matching the province terrain (or
auto-resolve). The defender starts with a fortified city; attacker starts
with its army plus workers. Capturing every enemy capital or holding 75 % of
provinces wins. Campaign state is saved between battles.

## 12. Controls (macOS)

Left-click select, drag box-select, Shift add, double-click select all of type
on screen. Right-click context order (move/attack/gather/build/garrison).
A attack-move, S stop, X explore, Shift queues, ⌘/Ctrl+1–9 assign control group, 1–9 recall
(double-tap centres), . (period) cycle idle workers, , (comma) idle military, H home
city, Space last notification, F1–F4 game speed, P/Esc pause/menu. WASD/arrows or
edge-scroll pan, wheel/pinch zoom, Q/E rotate (middle-drag rotate).
