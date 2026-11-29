# Sovereign Ages - Content Reference

All names, nations, units and numbers are original to Sovereign Ages. This reference was produced from
`crates/sim/data/*.ron`, which are authoritative; update both together. Resource abbreviations: **F** Food, **T** Timber,
**O** Ore, **G** Gold, **K** Knowledge, **U** Fuel. Times in seconds, distances in tiles, caps and income per minute.

## 1. Global rules

| Rule | Value | Notes |
|---|---|---|
| `ticks_per_second` | 20 |  |
| `start_res` | 150F 150T 50O 30G / 300F 300T 100O 60G / 600F 600T 300O 200G 100K / 4000F 4000T 3000O 3000G 2000K 2000U | Low / Standard / High / Deathmatch |
| `base_pop_cap` | 30 | + Martial track, Royal Census, governments, wonders |
| `max_pop_cap` | 200 | hard limit |
| `base_city_limit` | 2 | +1 at Civic I, III, V |
| `base_gather_cap` | 140F 140T 100O 100G 60K 100U | per minute; x1.05 per era reached, +35 % per Commerce level, + economy techs |
| `start_units` | 5 worker, 1 scout |  |
| `attrition_frac_per_sec` | 0.008 | of max hp per second, x(1 + 0.25 per Civic level of the defender) |
| `attrition_grace` | 4.0 | seconds inside enemy borders before attrition starts |
| `capture_hp_frac` | 0.25 | a city below 25 % hp can be captured |
| `capture_time` | 8.0 | seconds of uncontested occupation (halved by fast_capture) |
| `upgrade_cost_mult` | 3.0 | line upgrade cost = next tier unit cost x 3 |
| `upgrade_time` | 30.0 |  |
| `caravan_gold_per_tile` | 0.2 | ~29 Gold/min per Bronze caravan on any route length |
| `market_base_price` | 100.0 |  |
| `market_drift` | 3.0 |  |
| `cap_per_era_mult` | 1.05 |  |
| `queue_limit` | 5 |  |
| `territory_interval` | 1.0 |  |
| `fog_interval` | 0.25 |  |
| `idle_heal_frac` | 0.003 | hp fraction/s for garrisoned or idle units in own territory |

Economy yardsticks: a worker gathers 0.35/s (21/min) before bonuses, a scholar 0.25 Knowledge/s, a fishing boat 0.4/s.
A full farm (4 workers) yields ~84 Food/min, so the Founding Food cap (140) is reached with ~7 farm workers;
each Commerce level adds 35 % to every cap. A Bronze caravan earns ~29 Gold/min on any route length.

## 2. Eras

| # | Era | Advance cost | Total | x prev | Time | Min techs | Theme |
|---|---|---|---|---|---|---|---|
| 0 | Founding Era | - | - | - | 0 | 0 | Clans settle the first town: stone tools, slings and spears, mud-brick granaries. |
| 1 | Bronze Era | 200F 130T | 330 | - | 40 | 2 | Bronze weapons, the wheel and the horse: chariots, markets, temples and the first galleys. |
| 2 | Iron Era | 250F 150T 100G | 500 | 1.52 | 50 | 4 | Iron arms whole armies; catapults, forts and great galleys project power. |
| 3 | Feudal Era | 300F 200O 150G 100K | 750 | 1.50 | 60 | 7 | Castles, knights, crossbows and trebuchets; spies move in the courts. |
| 4 | Renaissance Era | 400F 300O 250G 170K | 1120 | 1.49 | 70 | 10 | Gunpowder and sail: musketeers, bombards, frigates and explorers. |
| 5 | Steam Era | 550F 300T 350O 280G 200K | 1680 | 1.50 | 80 | 13 | Railways and rifles; ironclads, field cannon and the first oil wells. |
| 6 | Machine Era | 750F 400T 550O 500G 320K | 2520 | 1.50 | 90 | 16 | Engines everywhere: tanks, aircraft, submarines and machine guns. |
| 7 | Digital Era | 1000F 700O 800G 680K 600U | 3780 | 1.50 | 100 | 19 | Missiles, jets, helicopters and networked armies. |

## 3. Units

### 3.1 Lines by era

Standard tiers; a dash means the line does not exist yet and a blank cell means the previous tier continues.
Researching `upgrade_<unit>` at a building that trains the
line (cost = 3x the new tier's cost) upgrades future production and converts existing units.

| Line | 0 Founding | 1 Bronze | 2 Iron | 3 Feudal | 4 Renaissance | 5 Steam | 6 Machine | 7 Digital |
|---|---|---|---|---|---|---|---|---|
| Worker (`worker`) | Worker |  |  |  |  |  |  |  |
| Scholar (`scholar`) | Scholar |  |  |  |  | Scientist |  |  |
| Caravan (`caravan`) | - | Caravan |  |  |  |  | Freight Truck |  |
| Fishing Boat (`fishing_boat`) | Fishing Boat |  |  |  |  | Steam Trawler |  |  |
| Scout (`scout`) | Scout |  |  |  | Explorer |  | Recon Vehicle |  |
| Spy (`spy`) | - | - | - | Spy |  |  | Operative |  |
| Supply (`supply`) | - | Supply Wagon |  |  | Quartermaster Train |  | Supply Truck |  |
| Light Infantry (`light_inf`) | Raider | Skirmisher | Swordsman | Free Blade | Grenadier | Ranger | Shock Trooper | Commando |
| Heavy Infantry (`heavy_inf`) | Spearman | Shieldbearer | Pikeman | Halberdier | Bayonet Guard | Line Guard | Anti-Tank Gunner | Missile Trooper |
| Ranged Infantry (`ranged_inf`) | Slinger | Archer | Composite Archer | Crossbowman | Musketeer | Rifleman | Machine Gunner | Support Gunner |
| Light Cavalry (`light_cav`) | - | Horse Raider | Outrider | Light Lancer | Sabreur | Mounted Rifles | Armored Car | Strike Rover |
| Heavy Cavalry (`heavy_cav`) | - | War Chariot | Mailed Rider | Knight | Cuirassier | Heavy Dragoon |  |  |
| Ranged Cavalry (`ranged_cav`) | - | Chariot Archer | Horse Archer | Mounted Crossbow | Carbineer | Dragoon Gunner |  |  |
| Siege (`siege`) | - | Battering Ram | Catapult | Trebuchet | Bombard | Field Cannon | Howitzer | Rocket Artillery |
| Anti-Air (`anti_air`) | - | - | - | - | - | - | Flak Gun | SAM Launcher |
| Armor (`armor`) | - | - | - | - | - | - | Battle Tank | Main Battle Tank |
| Light Warship (`light_ship`) | - | War Galley | Ram Galley | War Cog | Frigate | Steam Gunboat | Destroyer | Missile Corvette |
| Heavy Warship (`heavy_ship`) | - | - | Great Galley | War Carrack | Ship of the Line | Ironclad | Battleship | Missile Cruiser |
| Submarine (`submarine`) | - | - | - | - | - | - | Submarine | Attack Submarine |
| Fighter (`fighter`) | - | - | - | - | - | - | Propeller Fighter | Jet Fighter |
| Bomber (`bomber`) | - | - | - | - | - | - | Heavy Bomber | Strategic Bomber |
| Helicopter (`helicopter`) | - | - | - | - | - | - | - | Attack Helicopter |

### 3.2 Unit statistics

dps = damage / cooldown before bonuses and armor. Damage dealt = damage x bonus vs target armor class x (1 - target armor), minimum 1.

**Worker** (`worker`, class Worker) - Builds, repairs and works farms, camps, mines and wells.

| Era | Unit | Cost | Pop | HP | Armor | Dmg | Cd | dps | Range | Speed | Bonus | Abilities | Model |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 0 | Worker (`worker`) | 50F | 1 | 45 | 0.0 | 2 | 1.5 | 1.3 | 0.6 | 2.2 |  | gathers 0.35/s | worker |

**Scholar** (`scholar`, class Scholar) - Works at an Academy to produce Knowledge.

| Era | Unit | Cost | Pop | HP | Armor | Dmg | Cd | dps | Range | Speed | Bonus | Abilities | Model |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 0 | Scholar (`scholar`) | 40F 20T | 1 | 32 | 0.0 | - | - | - | - | 2.0 |  | gathers 0.25/s | scholar |
| 5 | Scientist (`scientist`) | 60F 40G | 1 | 45 | 0.0 | - | - | - | - | 2.1 |  | gathers 0.35/s | scholar |

**Caravan** (`caravan`, class Caravan) - Trades between your cities and markets for Gold, or works rare resources.

| Era | Unit | Cost | Pop | HP | Armor | Dmg | Cd | dps | Range | Speed | Bonus | Abilities | Model |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | Caravan (`caravan`) | 50F 40T | 1 | 90 | 0.1 | - | - | - | - | 2.4 |  |  | caravan |
| 6 | Freight Truck (`freight_truck`) | 60F 40O 20U | 1 | 180 | 0.2 | - | - | - | - | 3.4 |  |  | caravan |

**Fishing Boat** (`fishing_boat`, class FishingBoat) - Works fish shoals from a Dock for Food.

| Era | Unit | Cost | Pop | HP | Armor | Dmg | Cd | dps | Range | Speed | Bonus | Abilities | Model |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 0 | Fishing Boat (`fishing_boat`) | 50T | 1 | 70 | 0.0 | - | - | - | - | 2.8 |  | gathers 0.4/s | fishing_boat |
| 5 | Steam Trawler (`steam_trawler`) | 60T 20O | 1 | 140 | 0.1 | - | - | - | - | 3.2 |  | gathers 0.55/s | fishing_boat |

**Scout** (`scout`, class Scout) - Fast explorer; detects hidden units.

| Era | Unit | Cost | Pop | HP | Armor | Dmg | Cd | dps | Range | Speed | Bonus | Abilities | Model |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 0 | Scout (`scout`) | 50F | 1 | 75 | 0.05 | - | - | - | - | 3.8 |  | Detector | scout |
| 4 | Explorer (`explorer`) | 60F 20G | 1 | 125 | 0.1 | - | - | - | - | 3.8 |  | Detector | scout |
| 6 | Recon Vehicle (`recon_vehicle`) | 40O 30U | 1 | 230 | 0.25 | - | - | - | - | 4.0 |  | Detector | armored_car |

**Spy** (`spy`, class Spy) - Hidden agent: detects enemy spies and sabotages buildings.

| Era | Unit | Cost | Pop | HP | Armor | Dmg | Cd | dps | Range | Speed | Bonus | Abilities | Model |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 3 | Spy (`spy`) | 40F 60G | 1 | 60 | 0.0 | - | - | - | - | 2.4 |  | Stealth, Detector, Sabotage | spy |
| 6 | Operative (`operative`) | 50F 90G | 1 | 100 | 0.05 | - | - | - | - | 2.6 |  | Stealth, Detector, Sabotage | spy |

**Supply** (`supply`, class Supply) - Keeps nearby troops supplied: no attrition, slow healing.

| Era | Unit | Cost | Pop | HP | Armor | Dmg | Cd | dps | Range | Speed | Bonus | Abilities | Model |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | Supply Wagon (`supply_wagon`) | 70T 30G | 1 | 160 | 0.1 | - | - | - | - | 2.2 |  | Supply | supply |
| 4 | Quartermaster Train (`quartermaster_train`) | 80T 30O 50G | 1 | 260 | 0.15 | - | - | - | - | 2.4 |  | Supply | supply |
| 6 | Supply Truck (`supply_truck`) | 60O 50G 30U | 1 | 400 | 0.2 | - | - | - | - | 3.2 |  | Supply | supply |

**Light Infantry** (`light_inf`, class LightInfantry) - Fast raiders and skirmishers; x1.5 vs ranged and siege, capture cities.

| Era | Unit | Cost | Pop | HP | Armor | Dmg | Cd | dps | Range | Speed | Bonus | Abilities | Model |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 0 | Raider (`raider`) | 30F 25T | 1 | 61 | 0.02 | 6.2 | 1.2 | 5.2 | 0.6 | 2.2 | x1.5 Ranged, x1.5 Siege | Capture | club |
| 1 | Skirmisher (`skirmisher`) | 40F 30T | 1 | 76 | 0.032 | 7.4 | 1.2 | 6.2 | 0.6 | 2.2 | x1.5 Ranged, x1.5 Siege | Capture | sword |
| 2 | Swordsman (`swordsman`) | 45F 15T 25O | 1 | 84 | 0.044 | 8.9 | 1.2 | 7.4 | 0.6 | 2.2 | x1.5 Ranged, x1.5 Siege | Capture | sword |
| 3 | Free Blade (`free_blade`) | 55F 20T 30O | 1 | 104 | 0.056 | 10.7 | 1.2 | 8.9 | 0.6 | 2.2 | x1.5 Ranged, x1.5 Siege | Capture | sword |
| 4 | Grenadier (`grenadier`) | 65F 45O 25G | 1 | 130 | 0.068 | 17.1 | 1.6 | 10.7 | 2.5 | 2.2 | x1.5 Ranged, x1.5 Siege | Capture | musket |
| 5 | Ranger (`ranger`) | 75F 60O 35G | 1 | 152 | 0.08 | 15.4 | 1.2 | 12.8 | 2.5 | 2.2 | x1.5 Ranged, x1.5 Siege | Capture | rifle |
| 6 | Shock Trooper (`shock_trooper`) | 85F 75O 50G | 1 | 179 | 0.092 | 12.3 | 0.8 | 15.4 | 2.5 | 2.2 | x1.5 Ranged, x1.5 Siege | Capture | rifle |
| 7 | Commando (`commando`) | 105F 90O 65G | 1 | 215 | 0.104 | 14.8 | 0.8 | 18.5 | 2.8 | 2.2 | x1.5 Ranged, x1.5 Siege | Capture | rifle |

**Heavy Infantry** (`heavy_inf`, class HeavyInfantry) - Spears to pikes to anti-tank teams; x2 vs cavalry, anti-tank tiers x3 vs armor.

| Era | Unit | Cost | Pop | HP | Armor | Dmg | Cd | dps | Range | Speed | Bonus | Abilities | Model |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 0 | Spearman (`spearman`) | 35F 30T | 1 | 94 | 0.12 | 6.2 | 1.5 | 4.1 | 0.6 | 2.0 | x2 Cavalry | Capture | spear |
| 1 | Shieldbearer (`shieldbearer`) | 40F 40T | 1 | 109 | 0.132 | 7.4 | 1.5 | 4.9 | 0.6 | 2.0 | x2 Cavalry | Capture | spear |
| 2 | Pikeman (`pikeman`) | 45F 20T 35O | 1 | 127 | 0.144 | 8.9 | 1.5 | 5.9 | 0.6 | 2.0 | x2 Cavalry | Capture | spear |
| 3 | Halberdier (`halberdier`) | 55F 25T 45O | 1 | 161 | 0.156 | 10.6 | 1.5 | 7.1 | 0.6 | 2.0 | x2 Cavalry | Capture | spear |
| 4 | Bayonet Guard (`bayonet_guard`) | 70F 55O 30G | 1 | 188 | 0.168 | 12.8 | 1.5 | 8.5 | 1 | 2.0 | x2 Cavalry, x1.5 Armored | Capture | musket |
| 5 | Line Guard (`line_guard`) | 85F 70O 40G | 1 | 218 | 0.18 | 15.3 | 1.5 | 10.2 | 1 | 2.0 | x2 Cavalry, x1.5 Armored | Capture | rifle |
| 6 | Anti-Tank Gunner (`at_gunner`) | 85F 85O 50G 25U | 1 | 266 | 0.192 | 29.4 | 3 | 9.8 | 5 | 2.0 | x2 Cavalry, x3 Armored | Capture | rocket_inf |
| 7 | Missile Trooper (`missile_trooper`) | 110F 105O 60G 30U | 1 | 322 | 0.204 | 35.3 | 3 | 11.8 | 6 | 2.0 | x2 Cavalry, x3 Armored | Capture | rocket_inf |

**Ranged Infantry** (`ranged_inf`, class RangedInfantry) - Archers to musketeers to machine gunners; x1.5 vs infantry.

| Era | Unit | Cost | Pop | HP | Armor | Dmg | Cd | dps | Range | Speed | Bonus | Abilities | Model |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 0 | Slinger (`slinger`) | 20F 40T | 1 | 50 | 0 | 7 | 1.6 | 4.4 | 5.5 | 2.0 | x1.5 Infantry | Capture | bow |
| 1 | Archer (`archer`) | 25F 50T | 1 | 60 | 0.012 | 8.4 | 1.6 | 5.2 | 6 | 2.0 | x1.5 Infantry | Capture | bow |
| 2 | Composite Archer (`composite_archer`) | 35F 40T 20G | 1 | 72 | 0.024 | 10.1 | 1.6 | 6.3 | 6.5 | 2.0 | x1.5 Infantry | Capture | bow |
| 3 | Crossbowman (`crossbowman`) | 40F 50T 25G | 1 | 86 | 0.036 | 16.6 | 2.2 | 7.5 | 6.5 | 2.0 | x1.5 Infantry | Capture | crossbow |
| 4 | Musketeer (`musketeer`) | 55F 30T 30O 30G | 1 | 104 | 0.048 | 18.1 | 2 | 9.1 | 5.5 | 2.0 | x1.5 Infantry | Capture | musket |
| 5 | Rifleman (`rifleman`) | 80F 35T 35O 35G | 1 | 124 | 0.06 | 19.6 | 1.8 | 10.9 | 7 | 2.0 | x1.5 Infantry | Capture | rifle |
| 6 | Machine Gunner (`machine_gunner`) | 80F 95O 55G | 1 | 149 | 0.072 | 6.5 | 0.5 | 13.0 | 6.5 | 2.0 | x1.5 Infantry | Capture | mg |
| 7 | Support Gunner (`support_gunner`) | 100F 115O 70G | 1 | 179 | 0.084 | 7.8 | 0.5 | 15.6 | 7 | 2.0 | x1.5 Infantry | Capture | mg |

**Light Cavalry** (`light_cav`, class LightCavalry) - Fast raiders; x2 vs ranged units and siege.

| Era | Unit | Cost | Pop | HP | Armor | Dmg | Cd | dps | Range | Speed | Bonus | Abilities | Model |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | Horse Raider (`horse_raider`) | 55F 35O | 1 | 99 | 0.062 | 8.2 | 1.3 | 6.3 | 0.7 | 3.6 | x2 Ranged, x2 Siege |  | cav_light |
| 2 | Outrider (`outrider`) | 55F 35O 25G | 1 | 122 | 0.074 | 9.8 | 1.3 | 7.5 | 0.7 | 3.6 | x2 Ranged, x2 Siege |  | cav_light |
| 3 | Light Lancer (`light_lancer`) | 70F 45O 30G | 1 | 157 | 0.086 | 11.8 | 1.3 | 9.1 | 0.7 | 3.6 | x2 Ranged, x2 Siege |  | cav_light |
| 4 | Sabreur (`sabreur`) | 80F 55O 45G | 1 | 184 | 0.098 | 14.1 | 1.3 | 10.8 | 0.7 | 3.6 | x2 Ranged, x2 Siege |  | cav_light |
| 5 | Mounted Rifles (`mounted_rifles`) | 100F 70O 55G | 1 | 211 | 0.11 | 16.9 | 1.3 | 13.0 | 2.5 | 3.6 | x2 Ranged, x2 Siege |  | cav_light |
| 6 | Armored Car (`armored_car`) | 125O 55G 100U | 1 | 207 | 0.28 | 9.4 | 0.6 | 15.7 | 4.5 | 3.9 | x2 Ranged, x2 Siege |  | armored_car |
| 7 | Strike Rover (`strike_rover`) | 160O 70G 125U | 1 | 256 | 0.3 | 11.2 | 0.6 | 18.7 | 5 | 4.0 | x2 Ranged, x2 Siege |  | armored_car |

**Heavy Cavalry** (`heavy_cav`, class HeavyCavalry) - Shock cavalry; x1.5 vs infantry, beaten by heavy infantry.

| Era | Unit | Cost | Pop | HP | Armor | Dmg | Cd | dps | Range | Speed | Bonus | Abilities | Model |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | War Chariot (`war_chariot`) | 70F 70O | 1 | 171 | 0.192 | 13.2 | 1.6 | 8.2 | 0.7 | 3.3 | x1.5 Infantry |  | chariot |
| 2 | Mailed Rider (`mailed_rider`) | 65F 60O 45G | 1 | 188 | 0.204 | 15.8 | 1.6 | 9.9 | 0.7 | 3.3 | x1.5 Infantry |  | cav_heavy |
| 3 | Knight (`knight`) | 85F 75O 55G | 1 | 244 | 0.216 | 19 | 1.6 | 11.9 | 0.7 | 3.3 | x1.5 Infantry |  | cav_heavy |
| 4 | Cuirassier (`cuirassier`) | 95F 95O 80G | 1 | 291 | 0.228 | 22.8 | 1.6 | 14.2 | 0.7 | 3.3 | x1.5 Infantry |  | cav_heavy |
| 5 | Heavy Dragoon (`heavy_dragoon`) | 120F 115O 100G | 1 | 329 | 0.24 | 27.4 | 1.6 | 17.1 | 0.7 | 3.3 | x1.5 Infantry |  | cav_heavy |

**Ranged Cavalry** (`ranged_cav`, class RangedCavalry) - Mounted missile troops that kite infantry; x1.25 vs infantry.

| Era | Unit | Cost | Pop | HP | Armor | Dmg | Cd | dps | Range | Speed | Bonus | Abilities | Model |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | Chariot Archer (`chariot_archer`) | 50F 30T 25O | 1 | 113 | 0.092 | 9.8 | 1.7 | 5.8 | 5 | 3.5 | x1.25 Infantry |  | chariot |
| 2 | Horse Archer (`horse_archer`) | 60F 25T 25O 25G | 1 | 140 | 0.104 | 11.8 | 1.7 | 6.9 | 5 | 3.5 | x1.25 Infantry |  | cav_ranged |
| 3 | Mounted Crossbow (`mounted_crossbow`) | 60F 35T 35O 35G | 1 | 169 | 0.116 | 18.3 | 2.2 | 8.3 | 5.5 | 3.5 | x1.25 Infantry |  | cav_ranged |
| 4 | Carbineer (`carbineer`) | 80F 30T 50O 50G | 1 | 208 | 0.128 | 17 | 1.7 | 10.0 | 5 | 3.5 | x1.25 Infantry |  | cav_ranged |
| 5 | Dragoon Gunner (`dragoon_gunner`) | 90F 40T 65O 65G | 1 | 234 | 0.14 | 16.8 | 1.4 | 12.0 | 6 | 3.5 | x1.25 Infantry |  | cav_ranged |

**Siege** (`siege`, class Siege) - Rams to rocket artillery; x4 vs buildings, splash, weak up close.

| Era | Unit | Cost | Pop | HP | Armor | Dmg | Cd | dps | Range | Speed | Bonus | Abilities | Model |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | Battering Ram (`battering_ram`) | 100T 40O | 2 | 260 | 0.45 | 22 | 3 | 7.3 | 0.8 | 1.7 | x4 Building |  | ram |
| 2 | Catapult (`catapult`) | 115T 60O | 2 | 200 | 0.1 | 34 | 4.5 | 7.6 | 9 | 1.5 | x4 Building |  | catapult |
| 3 | Trebuchet (`trebuchet`) | 140T 80O | 2 | 230 | 0.1 | 44 | 5 | 8.8 | 11 | 1.3 | x4 Building |  | trebuchet |
| 4 | Bombard (`bombard`) | 95T 125O 55G | 2 | 270 | 0.15 | 52 | 4.8 | 10.8 | 10 | 1.4 | x4 Building |  | cannon |
| 5 | Field Cannon (`field_cannon`) | 120T 155O 70G | 2 | 310 | 0.15 | 56 | 4.2 | 13.3 | 11 | 1.8 | x4 Building |  | cannon |
| 6 | Howitzer (`howitzer`) | 215O 85G 130U | 2 | 360 | 0.2 | 70 | 4.3 | 16.3 | 13 | 2.8 | x4 Building |  | artillery |
| 7 | Rocket Artillery (`rocket_artillery`) | 270O 105G 160U | 2 | 430 | 0.25 | 64 | 3.6 | 17.8 | 14 | 3.0 | x4 Building |  | rocket_artillery |

**Anti-Air** (`anti_air`, class AntiAir) - Ground air defence; x3 vs aircraft.

| Era | Unit | Cost | Pop | HP | Armor | Dmg | Cd | dps | Range | Speed | Bonus | Abilities | Model |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 6 | Flak Gun (`flak_gun`) | 25F 135O 40G 50U | 1 | 260 | 0.2 | 10 | 1 | 10.0 | 8 | 2.8 | x3 Aircraft |  | aa_gun |
| 7 | SAM Launcher (`sam_launcher`) | 30F 170O 50G 60U | 1 | 320 | 0.25 | 15 | 1 | 15.0 | 9.5 | 3.2 | x3 Aircraft |  | aa_gun |

**Armor** (`armor`, class Armor) - Tanks: strong all-rounders, weak to anti-tank infantry and aircraft.

| Era | Unit | Cost | Pop | HP | Armor | Dmg | Cd | dps | Range | Speed | Bonus | Abilities | Model |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 6 | Battle Tank (`battle_tank`) | 210O 60G 150U | 2 | 650 | 0.4 | 45 | 2.4 | 18.8 | 6 | 3.0 | x1.5 Building |  | tank |
| 7 | Main Battle Tank (`main_battle_tank`) | 260O 75G 190U | 2 | 780 | 0.45 | 54 | 2.4 | 22.5 | 6.5 | 3.4 | x1.5 Building |  | tank |

**Light Warship** (`light_ship`, class LightShip) - Fast warships that hunt boats and submarines (x1.25 vs ships).

| Era | Unit | Cost | Pop | HP | Armor | Dmg | Cd | dps | Range | Speed | Bonus | Abilities | Model |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | War Galley (`war_galley`) | 95T 30G | 1 | 228 | 0.092 | 11.4 | 2 | 5.7 | 6.5 | 3.6 | x1.25 Ship |  | galley |
| 2 | Ram Galley (`ram_galley`) | 115T 40G | 1 | 274 | 0.104 | 13.7 | 2 | 6.8 | 6.5 | 3.6 | x1.25 Ship |  | galley |
| 3 | War Cog (`war_cog`) | 145T 50G | 1 | 328 | 0.116 | 16.4 | 2 | 8.2 | 6.5 | 3.6 | x1.25 Ship |  | frigate |
| 4 | Frigate (`frigate`) | 135T 50O 60G | 1 | 394 | 0.128 | 19.7 | 2 | 9.8 | 6.5 | 3.6 | x1.25 Ship |  | frigate |
| 5 | Steam Gunboat (`steam_gunboat`) | 170T 60O 75G | 1 | 473 | 0.14 | 23.6 | 2 | 11.8 | 6.5 | 3.9 | x1.25 Ship |  | ironclad |
| 6 | Destroyer (`destroyer`) | 190O 75G 115U | 1 | 567 | 0.152 | 28.4 | 2 | 14.2 | 6.5 | 4.2 | x1.25 Ship | Detector | destroyer |
| 7 | Missile Corvette (`missile_corvette`) | 235O 95G 145U | 1 | 681 | 0.164 | 34 | 2 | 17.0 | 7.5 | 4.5 | x1.25 Ship | Detector | destroyer |

**Heavy Warship** (`heavy_ship`, class HeavyShip) - Slow, long-ranged capital ships that bombard coasts (x2 vs buildings).

| Era | Unit | Cost | Pop | HP | Armor | Dmg | Cd | dps | Range | Speed | Bonus | Abilities | Model |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 2 | Great Galley (`great_galley`) | 160T 50O 50G | 2 | 547 | 0.274 | 30.2 | 3 | 10.1 | 8 | 2.7 | x2 Building |  | galley |
| 3 | War Carrack (`war_carrack`) | 190T 65O 65G | 2 | 657 | 0.286 | 36.3 | 3 | 12.1 | 8 | 2.7 | x2 Building |  | frigate |
| 4 | Ship of the Line (`ship_of_the_line`) | 205T 100O 100G | 2 | 788 | 0.298 | 43.5 | 3 | 14.5 | 8 | 2.7 | x2 Building |  | frigate |
| 5 | Ironclad (`ironclad`) | 100T 255O 150G | 2 | 946 | 0.31 | 52.3 | 3 | 17.4 | 8 | 2.9 | x2 Building |  | ironclad |
| 6 | Battleship (`battleship`) | 315O 125G 190U | 2 | 1135 | 0.322 | 62.7 | 3 | 20.9 | 10 | 3.0 | x2 Building |  | battleship |
| 7 | Missile Cruiser (`missile_cruiser`) | 395O 155G 235U | 2 | 1362 | 0.334 | 75.2 | 3 | 25.1 | 11 | 3.2 | x2 Building |  | battleship |

**Submarine** (`submarine`, class Submarine) - Stealthy ship-killers (x2 vs ships); hunted by detector escorts.

| Era | Unit | Cost | Pop | HP | Armor | Dmg | Cd | dps | Range | Speed | Bonus | Abilities | Model |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 6 | Submarine (`submarine`) | 160O 60G 100U | 1 | 260 | 0.15 | 42 | 3.5 | 12.0 | 6 | 3.0 | x2 Ship | Stealth | submarine |
| 7 | Attack Submarine (`attack_submarine`) | 200O 75G 125U | 1 | 310 | 0.18 | 50 | 3.5 | 14.3 | 6.5 | 3.4 | x2 Ship | Stealth | submarine |

**Fighter** (`fighter`, class Fighter) - Air superiority; x2 vs aircraft.

| Era | Unit | Cost | Pop | HP | Armor | Dmg | Cd | dps | Range | Speed | Bonus | Abilities | Model |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 6 | Propeller Fighter (`fighter`) | 130O 80G 110U | 1 | 320 | 0.1 | 12 | 1 | 12.0 | 5 | 9.0 | x2 Aircraft |  | fighter |
| 7 | Jet Fighter (`jet_fighter`) | 160O 100G 140U | 1 | 385 | 0.12 | 14.5 | 1 | 14.5 | 6 | 10.0 | x2 Aircraft |  | jet |

**Bomber** (`bomber`, class Bomber) - Strategic bombers; x3 vs buildings and armor.

| Era | Unit | Cost | Pop | HP | Armor | Dmg | Cd | dps | Range | Speed | Bonus | Abilities | Model |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 6 | Heavy Bomber (`heavy_bomber`) | 170O 90G 160U | 2 | 450 | 0.15 | 85 | 5 | 17.0 | 1.5 | 7.0 | x3 Building, x3 Armored |  | bomber |
| 7 | Strategic Bomber (`strategic_bomber`) | 210O 110G 200U | 2 | 540 | 0.18 | 102 | 5 | 20.4 | 1.5 | 8.0 | x3 Building, x3 Armored |  | bomber |

**Helicopter** (`helicopter`, class Helicopter) - Hovering gunships; x2 vs armor.

| Era | Unit | Cost | Pop | HP | Armor | Dmg | Cd | dps | Range | Speed | Bonus | Abilities | Model |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 7 | Attack Helicopter (`attack_helicopter`) | 160O 100G 150U | 1 | 480 | 0.2 | 36 | 1.6 | 22.5 | 6 | 7.0 | x2 Armored |  | helicopter |

### 3.3 Leaders

Granted when a government is adopted (pop 0, free); respawn at the Capitol 60 s after death.

| Government | Leader | Era | HP | Dmg | Range | Speed | Abilities | Description |
|---|---|---|---|---|---|---|---|---|
| council | Elder Chief (`chief`) | 0 | 380 | 12 | 0.6 | 2.6 | Rally(radius: 8, damage_pct: 0.2, duration: 20, cooldown: 90); Heal(radius: 6, heal_per_sec: 1.5) | Revered elder who rallies warriors (+20 % damage) and tends the wounded around him. |
| warhost | Warlord (`warlord`) | 0 | 450 | 15 | 0.7 | 3.3 | ForcedMarch(radius: 9, speed_pct: 0.3, duration: 20, cooldown: 90); Supply(radius: 7, heal_per_sec: 1) | Mounted war leader who drives the host on forced marches (+30 % speed); the war band lives off the land around him. |
| trade_league | Grand Factor (`factor`) | 2 | 600 | 18 | 5 | 2.8 | Entrench(radius: 8, armor_add: 0.2, duration: 25, cooldown: 90); Supply(radius: 8, heal_per_sec: 1.5) | League magnate whose purse keeps an army fed and dug in (+0.2 armor). |
| high_throne | High Marshal (`high_marshal`) | 2 | 700 | 24 | 0.7 | 3.4 | Rally(radius: 10, damage_pct: 0.25, duration: 25, cooldown: 80); Supply(radius: 7, heal_per_sec: 1) | The throne's armoured champion; a battle cry lifts damage by 25 %. |
| assembly | First Chancellor (`chancellor`) | 4 | 850 | 26 | 5.5 | 3.0 | Entrench(radius: 10, armor_add: 0.25, duration: 25, cooldown: 80); Heal(radius: 8, heal_per_sec: 3) | Elected leader who inspires citizens to hold fast (+0.25 armor) and runs field hospitals. |
| directorate | Iron Director (`iron_director`) | 4 | 1000 | 30 | 5.5 | 3.2 | ForcedMarch(radius: 12, speed_pct: 0.35, duration: 25, cooldown: 80); Supply(radius: 10, heal_per_sec: 2.5) | Grim commander of the Directorate: forced marches (+35 % speed) and rail-fed supply for every unit near him. |

## 4. Counter chart

Bonus multipliers (`bonus_vs`):

| Attacker | Strong against |
|---|---|
| Heavy infantry | x2 Cavalry; x1.5 Armored (Renaissance-Steam); anti-tank tiers x3 Armored |
| Light infantry | x1.5 Ranged, x1.5 Siege; captures cities |
| Ranged infantry | x1.5 Infantry (melee foot) |
| Light cavalry | x2 Ranged, x2 Siege |
| Heavy cavalry | x1.5 Infantry |
| Ranged cavalry | x1.25 Infantry; kites |
| Siege | x4 Building, splash, minimum range |
| Armor | x1.5 Building; high armor, strong all-rounder |
| Anti-air | x3 Aircraft |
| Light ships | x1.25 Ship (incl. fishing boats, submarines); Machine+ tiers detect submarines |
| Heavy ships | x2 Building; long range, splash |
| Submarines | x2 Ship; stealth |
| Fighters | x2 Aircraft |
| Bombers | x3 Building, x3 Armored, splash |
| Helicopters | x2 Armored |

Equal-cost duel matrix (Lanchester square law; > 1 means the ROW wins; ranged units get x1.35 vs melee for free volleys,
kiting and stealth are not modelled). Generated by the content balance checker.

**Bronze Era** - LI = Skirmisher, HI = Shieldbearer, RI = Archer, LC = Horse Raider, HC = War Chariot, RC = Chariot Archer, SG = Battering Ram, LS = War Galley

| | LI | HI | RI | LC | HC | RC | SG | LS |
|---|---|---|---|---|---|---|---|---|
| **LI** | 1.00 | 1.02 | 1.29 | 1.20 | 0.74 | 0.90 | inf | 0.00 |
| **HI** | 0.98 | 1.00 | 0.84 | 2.36 | 1.45 | 1.76 | inf | 0.00 |
| **RI** | 0.77 | 1.19 | 1.00 | 0.47 | 0.86 | 0.96 | inf | 0.62 |
| **LC** | 0.83 | 0.42 | 2.15 | 1.00 | 0.92 | 0.94 | inf | 0.00 |
| **HC** | 1.35 | 0.69 | 1.16 | 1.08 | 1.00 | 1.01 | inf | 0.00 |
| **RC** | 1.11 | 0.57 | 1.04 | 1.07 | 0.99 | 1.00 | inf | 0.65 |
| **SG** | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | - | 0.00 |
| **LS** | inf | inf | 1.62 | inf | inf | 1.55 | inf | 1.00 |

**Feudal Era** - LI = Free Blade, HI = Halberdier, RI = Crossbowman, LC = Light Lancer, HC = Knight, RC = Mounted Crossbow, SG = Trebuchet, LS = War Cog, HS = War Carrack

| | LI | HI | RI | LC | HC | RC | SG | LS | HS |
|---|---|---|---|---|---|---|---|---|---|
| **LI** | 1.00 | 1.03 | 1.30 | 1.20 | 0.74 | 0.90 | 2.13 | 0.00 | 0.00 |
| **HI** | 0.97 | 1.00 | 0.84 | 2.33 | 1.44 | 1.75 | 1.38 | 0.00 | 0.00 |
| **RI** | 0.77 | 1.19 | 1.00 | 0.46 | 0.86 | 0.96 | 1.00 | 0.64 | 0.43 |
| **LC** | 0.83 | 0.43 | 2.16 | 1.00 | 0.93 | 0.94 | 2.36 | 0.00 | 0.00 |
| **HC** | 1.35 | 0.70 | 1.16 | 1.08 | 1.00 | 1.01 | 1.27 | 0.00 | 0.00 |
| **RC** | 1.11 | 0.57 | 1.04 | 1.06 | 0.99 | 1.00 | 1.14 | 0.66 | 0.49 |
| **SG** | 0.47 | 0.73 | 1.00 | 0.42 | 0.78 | 0.88 | 1.00 | 0.64 | 0.47 |
| **LS** | inf | inf | 1.57 | inf | inf | 1.51 | 1.57 | 1.00 | 0.84 |
| **HS** | inf | inf | 2.35 | inf | inf | 2.05 | 2.13 | 1.20 | 1.00 |

**Machine Era** - LI = Shock Trooper, HI = Anti-Tank Gunner, RI = Machine Gunner, LC = Armored Car, HC = Heavy Dragoon, RC = Dragoon Gunner, SG = Howitzer, AA = Flak Gun, AR = Battle Tank, LS = Destroyer, HS = Battleship, SU = Submarine, FI = Propeller Fighter, BO = Heavy Bomber

| | LI | HI | RI | LC | HC | RC | SG | AA | AR | LS | HS | SU | FI | BO |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| **LI** | 1.00 | 1.28 | 1.74 | 1.20 | 0.69 | 1.14 | 2.60 | 1.98 | 0.60 | 1.05 | 0.78 | inf | 0.00 | 0.00 |
| **HI** | 0.78 | 1.00 | 0.83 | 2.81 | 1.46 | 1.62 | 1.23 | 0.94 | 1.27 | 0.74 | 0.55 | inf | 0.00 | 0.00 |
| **RI** | 0.57 | 1.21 | 1.00 | 0.38 | 0.81 | 0.82 | 0.91 | 0.69 | 0.34 | 0.60 | 0.41 | inf | 0.00 | 0.00 |
| **LC** | 0.84 | 0.36 | 2.65 | 1.00 | 1.17 | 1.08 | 2.64 | 2.01 | 0.45 | 0.79 | 0.59 | inf | 0.00 | 0.00 |
| **HC** | 1.44 | 0.68 | 1.24 | 0.85 | 1.00 | 1.01 | 1.24 | 0.94 | 0.42 | 0.00 | 0.00 | - | 0.00 | 0.00 |
| **RC** | 0.88 | 0.62 | 1.22 | 0.92 | 0.99 | 1.00 | 1.11 | 0.84 | 0.42 | 0.73 | 0.50 | inf | 0.00 | 0.00 |
| **SG** | 0.38 | 0.81 | 1.10 | 0.38 | 0.81 | 0.90 | 1.00 | 0.84 | 0.38 | 0.66 | 0.49 | inf | 0.00 | 0.00 |
| **AA** | 0.50 | 1.06 | 1.45 | 0.50 | 1.06 | 1.18 | 1.19 | 1.00 | 0.50 | 0.00 | 0.00 | - | 4.12 | 4.13 |
| **AR** | 1.68 | 0.79 | 2.92 | 2.20 | 2.35 | 2.38 | 2.64 | 2.01 | 1.00 | 1.75 | 1.19 | inf | 0.00 | 0.00 |
| **LS** | 0.96 | 1.35 | 1.67 | 1.26 | inf | 1.36 | 1.51 | inf | 0.57 | 1.00 | 0.85 | 1.15 | - | 0.00 |
| **HS** | 1.28 | 1.80 | 2.46 | 1.69 | inf | 2.01 | 2.02 | inf | 0.84 | 1.18 | 1.00 | 1.35 | - | 0.00 |
| **SU** | 0.00 | 0.00 | 0.00 | 0.00 | - | 0.00 | 0.00 | - | 0.00 | 0.87 | 0.74 | 1.00 | - | 0.00 |
| **FI** | inf | inf | inf | inf | inf | inf | inf | 0.24 | inf | - | - | - | 1.00 | inf |
| **BO** | inf | inf | inf | inf | inf | inf | inf | 0.24 | inf | inf | inf | inf | 0.00 | - |

**Digital Era** - LI = Commando, HI = Missile Trooper, RI = Support Gunner, LC = Strike Rover, HC = Heavy Dragoon, RC = Dragoon Gunner, SG = Rocket Artillery, AA = SAM Launcher, AR = Main Battle Tank, LS = Missile Corvette, HS = Missile Cruiser, SU = Attack Submarine, FI = Jet Fighter, BO = Strategic Bomber, HE = Attack Helicopter

| | LI | HI | RI | LC | HC | RC | SG | AA | AR | LS | HS | SU | FI | BO | HE |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| **LI** | 1.00 | 1.28 | 1.75 | 1.21 | 0.66 | 1.09 | 2.77 | 0.99 | 0.57 | 1.07 | 0.79 | inf | 0.00 | 0.00 | 0.00 |
| **HI** | 0.78 | 1.00 | 0.83 | 3.12 | 1.39 | 1.69 | 1.31 | 2.10 | 1.33 | 0.76 | 0.56 | inf | 1.29 | 1.39 | 0.64 |
| **RI** | 0.57 | 1.21 | 1.00 | 0.38 | 0.77 | 0.85 | 0.96 | 0.51 | 0.32 | 0.61 | 0.41 | inf | 0.00 | 0.00 | 0.00 |
| **LC** | 0.82 | 0.32 | 2.62 | 1.00 | 1.11 | 1.02 | 2.77 | 0.74 | 0.43 | 0.80 | 0.59 | inf | 0.00 | 0.00 | 0.00 |
| **HC** | 1.51 | 0.72 | 1.30 | 0.90 | 1.00 | 1.01 | 1.37 | 0.73 | 0.42 | 0.00 | 0.00 | - | 0.00 | 0.00 | 0.00 |
| **RC** | 0.92 | 0.59 | 1.17 | 0.98 | 0.99 | 1.00 | 1.23 | 0.66 | 0.42 | 0.72 | 0.53 | inf | 0.00 | 0.00 | 0.00 |
| **SG** | 0.36 | 0.77 | 1.04 | 0.36 | 0.73 | 0.81 | 1.00 | 0.59 | 0.34 | 0.64 | 0.47 | inf | 0.00 | 0.00 | 0.00 |
| **AA** | 1.01 | 0.48 | 1.95 | 1.35 | 1.36 | 1.52 | 1.70 | 1.00 | 0.63 | 0.00 | 0.00 | - | 5.54 | 1.81 | 1.37 |
| **AR** | 1.76 | 0.75 | 3.08 | 2.35 | 2.37 | 2.40 | 2.96 | 1.58 | 1.00 | 1.71 | 1.27 | inf | 0.00 | 0.00 | 0.00 |
| **LS** | 0.93 | 1.32 | 1.64 | 1.25 | inf | 1.40 | 1.57 | inf | 0.58 | 1.00 | 0.84 | 1.25 | inf | 1.67 | 0.84 |
| **HS** | 1.27 | 1.79 | 2.44 | 1.69 | inf | 1.89 | 2.12 | inf | 0.79 | 1.19 | 1.00 | 1.36 | inf | 2.26 | 1.14 |
| **SU** | 0.00 | 0.00 | 0.00 | 0.00 | - | 0.00 | 0.00 | - | 0.00 | 0.80 | 0.74 | 1.00 | - | 0.00 | 0.00 |
| **FI** | inf | 0.77 | inf | inf | inf | inf | inf | 0.18 | inf | 0.00 | 0.00 | - | 1.00 | inf | inf |
| **BO** | inf | 0.72 | inf | inf | inf | inf | inf | 0.55 | inf | 0.60 | 0.44 | inf | 0.00 | - | - |
| **HE** | inf | 1.57 | inf | inf | inf | inf | inf | 0.73 | inf | 1.19 | 0.88 | inf | 0.00 | - | - |

## 5. Buildings

| Building | Era | Cost | Build | HP | Armor | Size | Border | Garrison | Trains | Placement | Notes |
|---|---|---|---|---|---|---|---|---|---|---|---|
| City Center (`city`) | 0 | 80F 220T 100O | 60 | 3000 | 0.3 | 4x4 | 14 | 10 | worker, scout | min_city_distance 20 | attack 8/2s r8; +20 Gold/min; +12 Food/min; advances eras |
| Farm (`farm`) | 0 | 50T | 15 | 400 | 0.1 | 3x3 |  |  |  | own_territory, near_city 9, max_per_city 5 | Food x4 workers |
| Lumber Camp (`lumber_camp`) | 0 | 50T | 15 | 500 | 0.1 | 2x2 |  |  |  | own_territory | Timber x6 workers (needs Forest) |
| Mine (`mine`) | 0 | 75T | 20 | 600 | 0.15 | 2x2 |  |  |  | own_territory, on_deposit Ore | Ore x6 workers (needs Ore) |
| Oil Well (`oil_well`) | 5 | 100T 100O | 25 | 700 | 0.15 | 2x2 |  |  |  | own_territory, on_deposit Oil | Fuel x4 workers (needs Oil); requires `science_6` |
| Academy (`academy`) | 0 | 120T | 30 | 1000 | 0.15 | 3x3 |  |  | scholar | own_territory | Knowledge x8 workers |
| Market (`market`) | 1 | 120T | 25 | 900 | 0.15 | 3x3 |  |  | caravan | own_territory |  |
| Temple (`temple`) | 1 | 100T 50O | 30 | 900 | 0.2 | 3x3 | 4 | 5 |  | own_territory, max_per_city 1 | healing +10 % |
| Granary (`granary`) | 0 | 80T | 20 | 800 | 0.15 | 3x3 |  |  |  | own_territory |  |
| Lumber Mill (`lumber_mill`) | 0 | 80T | 20 | 800 | 0.15 | 3x3 |  |  |  | own_territory |  |
| Foundry (`foundry`) | 0 | 90T | 20 | 900 | 0.2 | 3x3 |  |  |  | own_territory |  |
| Barracks (`barracks`) | 0 | 110T | 30 | 1200 | 0.15 | 3x3 |  |  | light_inf, heavy_inf | own_territory |  |
| Archery Range (`range`) | 0 | 110T | 30 | 1100 | 0.15 | 3x3 |  |  | ranged_inf | own_territory |  |
| Stable (`stable`) | 1 | 130T | 30 | 1200 | 0.15 | 3x3 |  |  | light_cav, heavy_cav, ranged_cav | own_territory |  |
| Siege Workshop (`workshop`) | 1 | 140T 50O | 35 | 1200 | 0.15 | 3x3 |  |  | siege, supply | own_territory |  |
| Dock (`dock`) | 0 | 100T | 25 | 1100 | 0.15 | 3x3 |  |  | fishing_boat, light_ship, heavy_ship, submarine | own_territory, coastal | Food x8 workers (needs Fish) |
| Watch Tower (`tower`) | 0 | 60T 60O | 25 | 900 | 0.3 | 2x2 | 5 | 3 |  | own_territory | attack 8/2s r8 |
| Fort (`fort`) | 2 | 200T 300O | 60 | 3500 | 0.4 | 4x4 | 10 | 15 | heavy_inf, supply, spy | own_territory | attack 14/2s r9 |
| Capitol (`capitol`) | 1 | 200T 100O 100G | 45 | 2000 | 0.3 | 3x3 | 6 | 5 | spy | own_territory, max_per_player 1 | government seat |
| Factory (`factory`) | 6 | 150T 300O 100G | 45 | 1800 | 0.2 | 3x3 |  |  | armor, anti_air | own_territory |  |
| Airfield (`airfield`) | 6 | 150T 250O 100G 100U | 45 | 1600 | 0.15 | 4x4 |  |  | fighter, bomber, helicopter | own_territory |  |

City Centers cost 25 % more for each city already owned. Every City Center trickles +20 Gold and +12 Food per minute.

## 6. Wonders

One of each per match; 5x5, border radius 12, built in own territory.

| Wonder | Era | Cost | Build | HP | Points | Effects | Description |
|---|---|---|---|---|---|---|---|
| The Ember Ziggurat (`wonder_ziggurat`) | 0 Founding | 180F 405T 315O | 120 | 5000 | 6 | pop cap +10; +30 Food/min | A stepped tower of baked brick crowned with a fire that has never gone out. |
| The Tide Colossus (`wonder_colossus`) | 1 Bronze | 505T 440O 315G | 135 | 5600 | 7 | naval units hp +20 %; caravan income +20 %; fishing boats gather rate +20 % | A bronze giant astride the harbour mouth. |
| The Verdant Terraces (`wonder_terraces`) | 2 Iron | 355F 525T 530O 355G | 150 | 6200 | 8 | Food gather rate +15 %; Food cap +15 % | Hanging gardens watered by a hundred aqueducts. |
| The Hall of Ten Thousand Scrolls (`wonder_scrolls`) | 2 Iron | 355F 525T 530O 355G | 150 | 6200 | 8 | research cost -10 %; Knowledge cap +60/min | The first great library. |
| The Thousand-Step Bastion (`wonder_bastion`) | 3 Feudal | 740T 865O 495G 370K | 165 | 6800 | 10 | all buildings hp +20 %; defensive buildings damage +20 %; attrition dealt +50 % | A mountain stair of walls and gates. |
| The Great Orrery (`wonder_orrery`) | 4 Renaissance | 690F 1040O 1035G 690K | 180 | 7400 | 12 | all units sight +20 %; era advance cost -15 %; Knowledge gather rate +15 % | A brass-domed tower that maps the heavens. |
| The Concord Hall (`wonder_concord`) | 4 Renaissance | 690F 1040O 1035G 690K | 180 | 7400 | 12 | city limit +1; territory radius +20 %; +60 Gold/min | Parliament of a hundred provinces. |
| The Brass Exchange (`wonder_exchange`) | 5 Steam | 970T 1695O 1450G 725K | 195 | 8000 | 14 | market prices +30 % in your favour; Gold cap +30 %; +90 Gold/min | A steam-driven trading floor of clattering tickers. |
| The Furnace Cathedral (`wonder_furnace`) | 6 Machine | 2370O 2035G 1015K 1355U | 210 | 8600 | 16 | military units time -20 %; aircraft cost -15 %; armored units hp +10 % | A cathedral of furnaces and gantries. |
| The Lattice Archive (`wonder_lattice`) | 7 Digital | 2845O 2845G 2370K 1425U | 225 | 9200 | 20 | research cost -10 %; research time -25 %; Knowledge gather rate +20 %; pop cap +10 | A glass mountain of humming data vaults. |

Total wonder points available: 113 (default wonder victory: 80).

## 7. Research

### 7.1 Academy tracks

| Level | Era | Martial | Civic | Commerce | Science |
|---|---|---|---|---|---|
| 1 | 0 Founding | **War Bands** (70F 50T, 30s): +15 pop cap, military +3 % hp, line upgrades -5 % cost and time. | **Tribal Law** (60F 60T, 30s): +1 city, unlocks tier-1 governments. Borders +10 %, attrition inflicted +25 %. | **Barter Markets** (50F 70T, 30s): All gather caps +35 %, caravan income +10 %. | **Oral Tradition** (70F 50K, 30s): Research -5 % cost, construction -5 % time, Knowledge cap +25 and rate +5 %. |
| 2 | 1 Bronze | **Standing Levies** (95F 55O 35K, 40s): +15 pop cap, military +3 % hp, line upgrades -5 % cost and time. | **Written Codes** (95F 35T 55K, 40s): Borders +10 %, attrition inflicted +25 %. City Centers +10 % hp. | **Weights and Measures** (35F 95T 55K, 40s): All gather caps +35 %, caravan income +10 %. | **Writing** (75F 35T 75K, 40s): Research -5 % cost, construction -5 % time, Knowledge cap +25 and rate +5 %. |
| 3 | 2 Iron | **Marching Legions** (115F 85O 30G 60K, 50s): +20 pop cap, military +3 % hp, line upgrades -5 % cost and time. | **Provincial Governors** (120F 85G 85K, 50s): +1 city, unlocks tier-2 governments. Borders +10 %, attrition inflicted +25 %. | **Trade Roads** (105T 100G 85K, 50s): All gather caps +35 %, caravan income +10 %. | **Mathematics** (100F 70G 120K, 50s): Research -5 % cost, construction -5 % time, Knowledge cap +25 and rate +5 %. |
| 4 | 3 Feudal | **Knightly Orders** (175F 135O 45G 90K, 60s): +20 pop cap, military +3 % hp, line upgrades -5 % cost and time. | **Royal Charters** (175F 135G 135K, 60s): Borders +10 %, attrition inflicted +25 %. City Centers +10 % hp. | **Merchant Guilds** (155T 155G 135K, 60s): All gather caps +35 %, caravan income +10 %. | **Natural Philosophy** (155F 110G 180K, 60s): Research -5 % cost, construction -5 % time, Knowledge cap +25 and rate +5 %. |
| 5 | 4 Renaissance | **Regimental System** (275F 210O 70G 140K, 70s): +25 pop cap, military +3 % hp, line upgrades -5 % cost and time. | **Constitution** (275F 210G 210K, 70s): +1 city, unlocks tier-3 governments. Borders +10 %, attrition inflicted +25 %. Attrition can now kill. | **Mercantilism** (245T 240G 210K, 70s): All gather caps +35 %, caravan income +10 %. | **Scientific Method** (240F 175G 280K, 70s): Research -5 % cost, construction -5 % time, Knowledge cap +25 and rate +5 %. |
| 6 | 5 Steam | **General Staff** (435F 320O 105G 215K, 80s): +25 pop cap, military +3 % hp, line upgrades -5 % cost and time. | **Civil Service** (435F 320G 320K, 80s): Borders +10 %, attrition inflicted +25 %. City Centers +10 % hp. | **Industrial Capital** (380T 375G 320K, 80s): All gather caps +35 %, caravan income +10 %. | **Petrochemistry** (375F 270G 430K, 80s): Unlocks Oil Wells; Fuel cap +40. Research -5 % cost, construction -5 % time, Knowledge cap +25 and rate +5 %. |
| 7 | 6 Machine | **Total Mobilization** (665F 500O 165G 335K, 90s): +30 pop cap, military +3 % hp, line upgrades -5 % cost and time. | **Federal Union** (665F 500G 500K, 90s): Borders +10 %, attrition inflicted +25 %. City Centers +10 % hp. | **Global Markets** (585T 580G 500K, 90s): All gather caps +35 %, caravan income +10 %. | **Computing** (580F 415G 670K, 90s): Research -5 % cost, construction -5 % time, Knowledge cap +25 and rate +5 %. |

### 7.2 Building techs

| Tech | Building | Era | Cost | Time | Requires | Effects |
|---|---|---|---|---|---|---|
| Town Watch (`town_watch`) | city | 1 | 100F 100T | 33 | - | City Centers damage +25 %; City Centers range +10 % |
| Irrigation (`irrigation`) | granary | 0 | 55F 85T | 25 | - | Food gather rate +10 %; Food cap +20/min |
| Crop Rotation (`crop_rotation`) | granary | 2 | 125F 130T 65K | 41 | irrigation | Food gather rate +10 %; Food cap +30/min |
| Seed Drill (`seed_drill`) | granary | 4 | 280F 210T 210K | 57 | crop_rotation | Food gather rate +15 %; Food cap +40/min |
| Fertilizer (`fertilizer`) | granary | 6 | 600F 450O 450K | 73 | seed_drill | Food gather rate +15 %; Food cap +60/min |
| Forged Axes (`axe_forging`) | lumber_mill | 0 | 85F 55T | 25 | - | Timber gather rate +10 %; Timber cap +20/min |
| Sawpits (`sawpits`) | lumber_mill | 2 | 125F 130O 65K | 41 | axe_forging | Timber gather rate +10 %; Timber cap +30/min |
| Water-Powered Saws (`water_saws`) | lumber_mill | 4 | 245F 245O 210K | 57 | sawpits | Timber gather rate +15 %; Timber cap +40/min |
| Power Saws (`power_saws`) | lumber_mill | 6 | 450F 600O 450K | 73 | water_saws | Timber gather rate +15 %; Timber cap +60/min |
| Ore Smelting (`ore_smelting`) | foundry | 0 | 70F 70T | 25 | - | Ore gather rate +10 %; Ore cap +20/min |
| Blast Furnace (`blast_furnace`) | foundry | 2 | 125F 130T 65K | 41 | ore_smelting | Ore gather rate +10 %; Ore cap +30/min |
| Deep Shafts (`deep_shafts`) | foundry | 4 | 245F 245T 210K | 57 | blast_furnace | Ore gather rate +15 %; Ore cap +40/min |
| Pneumatic Drills (`pneumatic_drills`) | foundry | 6 | 525F 525T 450K | 73 | deep_shafts | Ore gather rate +15 %; Ore cap +60/min |
| Oil Refining (`refining`) | foundry | 5 | 300T 400O 300K | 65 | - | Fuel gather rate +15 %; Fuel cap +40/min |
| Coinage (`coinage`) | market | 1 | 100F 150T | 33 | - | caravan income +10 %; market prices +10 % in your favour; Gold cap +20/min |
| Banking (`banking`) | market | 3 | 150F 150T 200K | 49 | coinage | caravan income +10 %; market prices +15 % in your favour; Gold cap +40/min |
| Joint-Stock Companies (`joint_stock`) | market | 5 | 300F 300O 400K | 65 | banking | caravan income +15 %; Gold cap +60/min; +30 Gold/min |
| Herbal Lore (`herbal_lore`) | temple | 1 | 90F 65T 65G | 33 | - | healing +25 % |
| Pilgrim Roads (`pilgrim_roads`) | temple | 3 | 200F 150G 150K | 49 | herbal_lore | territory radius +10 %; attrition taken -15 % |
| Field Hospitals (`field_hospitals`) | temple | 5 | 360F 270G 270K | 65 | pilgrim_roads | healing +50 %; attrition taken -10 % |
| Drill (`drill`) | barracks | 0 | 90F 60T | 25 | - | infantry-class units hp +10 % |
| Conscription (`conscription`) | barracks | 3 | 250F 150G 100K | 49 | drill | light infantry time -25 %; heavy infantry time -25 %; ranged infantry time -25 % |
| Combined Arms (`combined_arms`) | barracks | 6 | 560F 420O 420G | 73 | conscription | infantry-class units damage +10 %; ranged units damage +10 % |
| Fletching (`fletching`) | range | 1 | 90F 130T | 33 | - | ranged infantry damage +10 %; ranged cavalry damage +10 % |
| Rifling (`rifling`) | range | 5 | 270F 360O 270K | 65 | fletching | ranged infantry range +10 %; ranged infantry damage +5 % |
| Stirrups (`stirrups`) | stable | 2 | 160F 160O | 41 | - | cavalry hp +10 % |
| Remount Depots (`remounts`) | stable | 4 | 325F 195G 130K | 57 | stirrups | cavalry time -20 %; cavalry speed +5 % |
| Siege Engineering (`siege_engineering`) | workshop | 2 | 175T 105O 70K | 41 | - | siege line range +10 %; siege line hp +10 % |
| Ballistics (`ballistics`) | workshop | 5 | 380O 285G 285K | 65 | siege_engineering | siege line damage +15 % |
| Cartography (`cartography`) | dock | 1 | 90F 130T | 33 | - | naval units sight +20 %; naval units speed +5 % |
| Hull Plating (`hull_plating`) | dock | 4 | 260T 260O 130G | 57 | cartography | naval units hp +15 %; naval units armor +0.05 |
| Arrow Slits (`arrow_slits`) | tower | 1 | 100T 100O | 33 | - | defensive buildings damage +25 %; defensive buildings range +10 % |
| Bastion Walls (`bastion_walls`) | fort | 3 | 165T 275O 110G | 49 | - | defensive buildings hp +30 %; City Centers hp +20 % |
| Rifled Fortress Guns (`rifled_guns`) | fort | 5 | 500O 300G 200K | 65 | bastion_walls | defensive buildings damage +30 %; City Centers damage +30 %; defensive buildings range +10 % |
| Assembly Line (`assembly_line`) | factory | 6 | 560O 420G 420K | 73 | - | armor time -20 %; armor cost -10 %; anti-air time -20 % |
| Composite Armor (`composite_armor`) | factory | 7 | 800O 600G 600K | 81 | assembly_line | armor hp +15 %; armor armor +0.05 |
| Radar (`radar`) | airfield | 6 | 420O 420G 560K | 73 | - | aircraft sight +25 %; defensive buildings sight +25 %; anti-air range +10 % |
| Precision Munitions (`precision_munitions`) | airfield | 7 | 700O 600G 700K | 81 | radar | bombers damage +15 %; helicopters damage +15 % |
| Royal Census (`royal_census`) | capitol | 2 | 200F 200G | 41 | - | pop cap +10 |

## 8. Nations

| Nation | Powers | Unique units |
|---|---|---|
| **Valdren** (`valdren`, Valdrish) A patient river kingdom of locks, mills and terraced fields. The Valdrish build slowly and carefully, and what they build lasts a thousand years. | **Founders' Stores**: Start with +150 Food, +150 Timber and +50 Ore.<br>**Many Hands**: Start with 2 extra workers.<br>**Old Masons**: Wonders cost 20 % less and rise 20 % faster. | **Lockwarden** (`lockwarden`, heavy_inf era 4, replaces bayonet_guard): Valdrish canal militia in steel cuirasses; tougher than any bayonet line. |
| **Korrath Holds** (`korrath`, Korrathi) Mountain clans who carve their halls into the living rock. Every Korrathi is raised to storm a gate and carry home its treasure. | **Storm the Gates**: Capture cities in half the time; light infantry +10 % speed.<br>**Spoils of the Holds**: Every kill pays 25 % of the victim's cost in Gold.<br>**Mountain Blood**: Light and heavy infantry (and other foot units) +10 % hp. | **Crag Reaver** (`crag_reaver`, light_inf era 1, replaces skirmisher): Axe-swinging highland raider whose great axe bites deeper than any lowland blade.<br>**Ironpeak Halberdier** (`ironpeak_halberdier`, heavy_inf era 3, replaces halberdier): Hold-guard in mountain iron; shrugs off charges and blows alike. |
| **Ostmere** (`ostmere`, Ostmeric) Seafarers of the grey northern fjords who row wherever there is plunder. They live off any shore they land on and never go hungry. | **Raiders' Endurance**: Your units never suffer attrition.<br>**Longship Wrights**: Ships train 25 % faster and sail 10 % faster. | **Shorebreaker** (`shorebreaker`, light_inf era 2, replaces swordsman): Sea-raider who leaps from the longships; heals between raids.<br>**Wavewolf Longship** (`wavewolf_longship`, light_ship era 3, replaces war_cog): Shallow-draft dragon ship: the fastest hull of its age. |
| **Tal-Shirun** (`tal_shirun`, Shiruni) A confederacy of oasis cities bound together by caravan roads. The Shiruni navigate the dunes by the stars and trade with everyone. | **Star Roads**: Caravans +25 % income, +50 % sight and reveal their routes.<br>**Oasis Wells**: Gold cap +20 %; units take 25 % less attrition. | **Dune Caravan** (`dune_caravan`, caravan era 1, replaces caravan): Long-legged desert beasts: faster trade runs (more Gold per minute) and hardier packs.<br>**Dune Rider** (`dune_rider`, light_cav era 2, replaces outrider): Desert raider on a tireless mount; also unnerves other horses. |
| **Ombrasa** (`ombrasa`, Ombrasan) A rain-forest kingdom ruled from palaces of carved hardwood. Its war elephants are the terror of every neighbour. | **Canopy Lords**: Timber rate +15 %.<br>**Beasts of War**: Heavy cavalry +10 % hp and 10 % cheaper.<br>**Sacred Groves**: Healing +40 %. | **Thunder-Tusk** (`thunder_tusk`, heavy_cav era 2, replaces mailed_rider): Armoured war elephant: slow, enormous, and murderous to infantry and gates.<br>**Howdah Gunner** (`howdah_gunner`, ranged_cav era 4, replaces carbineer): Elephant carrying a swivel-gun platform; a walking fortress. |
| **Mhorvane** (`mhorvane`, Mhorvic) Horse clans of the endless grass sea who count wealth in herds. A Mhorvic child rides before it walks. | **Endless Herds**: Cavalry regenerate out of combat and cost 10 % less.<br>**Wind of the Steppe**: Cavalry +10 % speed. | **Gale Archer** (`gale_archer`, ranged_cav era 2, replaces horse_archer): Steppe archer who can loose arrows at full gallop; out-ranges all horse.<br>**Plains Sabre** (`plains_sabre`, light_cav era 4, replaces sabreur): Horde lancer with a remount string; fresh horses on every raid. |
| **Caldessa** (`caldessa`, Caldessan) A lagoon republic of bankers, glassblowers and hired captains. In Caldessa everything has a price, including victory. | **Counting Houses**: Market prices 25 % better; +15 Gold/min.<br>**Charter Fleets**: Caravan income +15 %, Gold cap +25 %.<br>**Hired Swords**: Military units train 10 % faster. | **Gilded Arquebusier** (`gilded_arquebusier`, ranged_inf era 4, replaces musketeer): Well-paid mercenary marksman with a long-barrelled gun.<br>**Treasure Galleon** (`treasure_galleon`, heavy_ship era 4, replaces ship_of_the_line): Armed merchant galleon; tough hull and a war chest for its crew. |
| **Ysmaren** (`ysmaren`, Ysmarene) White-marble city-states where philosophers argue in every square. Their libraries are older than most kingdoms. | **Lamp of Learning**: Scholars produce 50 % more Knowledge.<br>**Disputation Halls**: Research costs 10 % less.<br>**Inkwell Treasury**: Start with +100 Knowledge. | **Starfall Trebuchet** (`starfall_trebuchet`, siege era 3, replaces trebuchet): Engine calibrated by astronomers: unmatched range and accuracy. |
| **Zerath** (`zerathi`, Zerathi) A vast empire governed by examinations, ledgers and road-posts. Its emperors found cities the way others plant trees. | **Twin Capitals**: Start the game with a second City Center.<br>**Imperial Surveyors**: Borders +15 %. | **Lacquered Guard** (`lacquered_guard`, heavy_inf era 1, replaces shieldbearer): Imperial guardsman in layered lacquer armour; drilled to perfection.<br>**Fire-Lance Cart** (`fire_lance_cart`, siege era 4, replaces bombard): Cart of massed gunpowder rockets: weaker walls-breaker, terrifying vs troops. |
| **Brannoch** (`brannoch`, Brannish) Forest tribes who sing to the oaks before they fell them. When a Brannish clan founds a new hall, kin come from every glen. | **Clan Kinship**: Each new city arrives with 2 free workers.<br>**Heartwood**: Timber rate +20 %. | **Barkskin Raider** (`barkskin_raider`, light_inf era 0, replaces raider): Forest warrior in hardened bark armour who strikes from the treeline.<br>**Thornwood Bowman** (`thornwood_bowman`, ranged_inf era 2, replaces composite_archer): Yew-bow master whose arrows outrange every archer of the age. |
| **Akkora** (`akkoran`, Akkorani) Forge-cities clustered on the slopes of smoking volcanoes. Akkorani smiths reforge an army's weapons overnight. | **Forge Masters**: Line upgrades complete instantly and cost 15 % less.<br>**Deep Veins**: Ore rate +15 %. | **Forgefire Catapult** (`forgefire_catapult`, siege era 2, replaces catapult): Hurls jars of molten slag that burn through stone and shields.<br>**Furnace Tank** (`furnace_tank`, armor era 6, replaces battle_tank): Heavily plated breakthrough tank from the volcano foundries. |
| **Pelloria** (`pelloria`, Pellorian) Olive-growing islanders whose harbours shelter a thousand keels. The sea feeds them, defends them and makes them rich. | **Cedar Keels**: Ships cost 50 % less Timber.<br>**Bountiful Shoals**: Fishing boats gather 25 % faster.<br>**Harbor Walls**: Docks +50 % hp. | **Sea Citadel** (`sea_citadel`, heavy_ship era 3, replaces war_carrack): Floating fortress with towering castles fore and aft.<br>**Storm Cutter** (`storm_cutter`, light_ship era 5, replaces steam_gunboat): Sleek steam cutter with a ram bow; fastest warship afloat. |
| **Druvask** (`druvask`, Druvaski) Princedoms of the frozen taiga, guarded by palisades and endless winter. Invaders who march in rarely march out. | **The Long Winter**: Attrition inflicted +50 % and can kill.<br>**Frontier Stockades**: Towers and forts project 50 % more border and cost 20 % less. | **Snowmantle Cuirassier** (`snowmantle_cuirassier`, heavy_cav era 4, replaces cuirassier): Fur-cloaked heavy horse that fights on through blizzards.<br>**Winter Gunner** (`winter_gunner`, ranged_inf era 6, replaces machine_gunner): Machine-gun crew in white camouflage; dug in and hard to dislodge. |
| **Sennagar** (`sennagar`, Sennagari) Rice-growing kingdoms of a great river delta, rich with every flood. Their granaries are temples and their temples are granaries. | **Flood Gift**: The first farm of every city is free; Food rate +10 %.<br>**Granary Temples**: Food cap +15 %. | **Reed Chariot** (`reed_chariot`, ranged_cav era 1, replaces chariot_archer): Light wicker chariot of the delta; quick and cheap. |
| **Iridane** (`iridane`, Iridani) Terraced highland cities built close to the stars they study. Every Iridani building doubles as an observatory. | **Star Charts**: Every standing building yields +1 Knowledge/min.<br>**Watchers on the Peaks**: All units +15 % sight; towers and forts +15 % range. | **Star Crossbow** (`star_crossbow`, ranged_inf era 3, replaces crossbowman): Highland crossbow with a sighting quadrant; strikes from far away. |
| **Orrowyn** (`orrowyn`, Orrowynish) Silent wardens of the deep woods who never miss. An Orrowynish archer is trained from the age of five. | **Fletchers' Guild**: Ranged infantry cost 15 % less.<br>**Long Draw**: Ranged infantry +10 % range. | **Leafshadow Archer** (`leafshadow_archer`, ranged_inf era 0, replaces slinger): Woodland bow-warden; the first true archer, long before others. |
| **Vey Tamar** (`vey_tamar`, Tamari) Stilt-villages scattered across a fog-bound marsh of healing springs. Outsiders sicken in the mire; the Tamari thrive in it. | **Healing Waters**: Units heal inside your borders; healing +25 %.<br>**Marsh Wardens**: Attrition inflicted +25 %, attrition taken -25 %. | **Marsh Stalker** (`marsh_stalker`, light_inf era 3, replaces free_blade): Mud-daubed ambusher, invisible until it strikes. |
| **Calvenor** (`calvenor`, Calvenese) Smoke-wreathed valleys of canals, pumps and clockwork. Calvenese engineers will build anything, anywhere, quickly. | **Engineers' Corps**: Builders work 25 % faster.<br>**Production Lines**: Military units train 10 % faster; armored units cost 10 % less.<br>**Fuel Prospectors**: Fuel rate +20 %. | **Gearhawk** (`gearhawk`, fighter era 6, replaces fighter): Calvenese racing-engine fighter: faster climb, heavier guns. |

### 8.1 Unique unit statistics vs the tier they replace

| Unique | Nation | Replaces | HP | Dmg | Range | Speed | Cost | Twist |
|---|---|---|---|---|---|---|---|---|
| Lockwarden | valdren | Bayonet Guard | 188 -> 226 | 12.8 -> 12.8 | 1 -> 1 | 2.0 -> 2 | 70F 55O 30G -> 75F 60O 30G |  |
| Crag Reaver | korrath | Skirmisher | 76 -> 76 | 7.4 -> 8.5 | 0.6 -> 0.6 | 2.2 -> 2.2 | 40F 30T -> 40F 30T |  |
| Ironpeak Halberdier | korrath | Halberdier | 161 -> 185 | 10.6 -> 10.6 | 0.6 -> 0.6 | 2.0 -> 2 | 55F 25T 45O -> 55F 25T 45O |  |
| Shorebreaker | ostmere | Swordsman | 84 -> 92 | 8.9 -> 9.8 | 0.6 -> 0.6 | 2.2 -> 2.2 | 45F 15T 25O -> 45F 15T 25O | +Regenerate |
| Wavewolf Longship | ostmere | War Cog | 328 -> 328 | 16.4 -> 18.4 | 6.5 -> 6.5 | 3.6 -> 4.1 | 145T 50G -> 145T 50G |  |
| Dune Caravan | tal_shirun | Caravan | 90 -> 112 | - -> - | - -> - | 2.4 -> 2.85 | 50F 40T -> 50F 40T |  |
| Dune Rider | tal_shirun | Outrider | 122 -> 134 | 9.8 -> 9.8 | 0.7 -> 0.7 | 3.6 -> 3.8 | 55F 35O 25G -> 55F 35O 25G | x2 Ranged, x2 Siege, x1.25 Cavalry |
| Thunder-Tusk | ombrasa | Mailed Rider | 188 -> 273 | 15.8 -> 17.4 | 0.7 -> 0.7 | 3.3 -> 2.6 | 65F 60O 45G -> 75F 70O 50G | x1.5 Infantry, x1.5 Building |
| Howdah Gunner | ombrasa | Carbineer | 208 -> 312 | 17 -> 18.7 | 5 -> 5 | 3.5 -> 2.7 | 80F 30T 50O 50G -> 90F 35T 55O 55G |  |
| Gale Archer | mhorvane | Horse Archer | 140 -> 140 | 11.8 -> 13 | 5 -> 6 | 3.5 -> 3.8 | 60F 25T 25O 25G -> 60F 25T 25O 25G |  |
| Plains Sabre | mhorvane | Sabreur | 184 -> 202 | 14.1 -> 15.5 | 0.7 -> 0.7 | 3.6 -> 3.8 | 80F 55O 45G -> 80F 55O 45G |  |
| Gilded Arquebusier | caldessa | Musketeer | 104 -> 104 | 18.1 -> 20.8 | 5.5 -> 6.5 | 2.0 -> 2 | 55F 30T 30O 30G -> 60F 30T 30O 30G |  |
| Treasure Galleon | caldessa | Ship of the Line | 788 -> 985 | 43.5 -> 43.5 | 8 -> 8 | 2.7 -> 2.7 | 205T 100O 100G -> 205T 100O 100G |  |
| Starfall Trebuchet | ysmaren | Trebuchet | 230 -> 230 | 44 -> 50.6 | 11 -> 13 | 1.3 -> 1.3 | 140T 80O -> 140T 80O |  |
| Lacquered Guard | zerathi | Shieldbearer | 109 -> 125 | 7.4 -> 7.4 | 0.6 -> 0.6 | 2.0 -> 2 | 40F 40T -> 40F 40T |  |
| Fire-Lance Cart | zerathi | Bombard | 270 -> 270 | 52 -> 33.1 | 10 -> 10 | 1.4 -> 1.4 | 95T 125O 55G -> 95T 125O 55G | x3 Building; splash 1.8 |
| Barkskin Raider | brannoch | Raider | 61 -> 73 | 6.2 -> 6.2 | 0.6 -> 0.6 | 2.2 -> 2.2 | 30F 25T -> 30F 25T |  |
| Thornwood Bowman | brannoch | Composite Archer | 72 -> 72 | 10.1 -> 11.1 | 6.5 -> 8 | 2.0 -> 2 | 35F 40T 20G -> 35F 40T 20G |  |
| Forgefire Catapult | akkoran | Catapult | 200 -> 200 | 34 -> 40.8 | 9 -> 9 | 1.5 -> 1.5 | 115T 60O -> 115T 60O | splash 1.2 |
| Furnace Tank | akkoran | Battle Tank | 650 -> 780 | 45 -> 45 | 6 -> 6 | 3.0 -> 2.8 | 210O 60G 150U -> 220O 65G 160U |  |
| Sea Citadel | pelloria | War Carrack | 657 -> 821 | 36.3 -> 36.3 | 8 -> 9 | 2.7 -> 2.7 | 190T 65O 65G -> 190T 65O 65G |  |
| Storm Cutter | pelloria | Steam Gunboat | 473 -> 473 | 23.6 -> 27.1 | 6.5 -> 6.5 | 3.9 -> 4.5 | 170T 60O 75G -> 170T 60O 75G |  |
| Snowmantle Cuirassier | druvask | Cuirassier | 291 -> 349 | 22.8 -> 22.8 | 0.7 -> 0.7 | 3.3 -> 3.3 | 95F 95O 80G -> 95F 95O 80G | +Regenerate |
| Winter Gunner | druvask | Machine Gunner | 149 -> 179 | 6.5 -> 6.5 | 6.5 -> 6.5 | 2.0 -> 2 | 80F 95O 55G -> 80F 95O 55G |  |
| Reed Chariot | sennagar | Chariot Archer | 113 -> 113 | 9.8 -> 9.8 | 5 -> 5 | 3.5 -> 3.8 | 50F 30T 25O -> 45F 30T 25O |  |
| Star Crossbow | iridane | Crossbowman | 86 -> 86 | 16.6 -> 18.3 | 6.5 -> 8 | 2.0 -> 2 | 40F 50T 25G -> 40F 50T 25G |  |
| Leafshadow Archer | orrowyn | Slinger | 50 -> 50 | 7 -> 8.4 | 5.5 -> 6 | 2.0 -> 2 | 20F 40T -> 20F 40T |  |
| Marsh Stalker | vey_tamar | Free Blade | 104 -> 104 | 10.7 -> 11.2 | 0.6 -> 0.6 | 2.2 -> 2.2 | 55F 20T 30O -> 55F 20T 30O | +Stealth |
| Gearhawk | calvenor | Propeller Fighter | 320 -> 320 | 12 -> 14.4 | 5 -> 5 | 9.0 -> 10 | 130O 80G 110U -> 130O 80G 110U |  |

### 8.2 City and leader names

* **Valdren** - cities: Valdmoor, Ostwyke, Harrowmere, Linden Ford, Saltbridge, Greywater, Mellingham, Eddisford, Tannerholt, Brightlock, Rookhaven, Wendmoor, Allerby, Coldharrow. Leaders: Queen Aldreda the Patient, King Corwin Lockwright, Hesper Vald, Edmar the Builder, Isolde Greywater, Bertram Mellings.
* **Korrath Holds** - cities: Korr Dun, Gravelhold, Hammerdeep, Ironcrag, Stonevault, Brakkar, Deephollow, Thunmar, Skarnhold, Granite Gate, Emberhold, Durak Pass, Highcairn. Leaders: Thane Borga, Ulfrida Stonehand, Grimvald the Red, Hakka Ironjaw, Brunhal Deepdelver, Sigrun Cragborn.
* **Ostmere** - cities: Ostmere, Fjallvik, Skerholm, Grimshaven, Ravensund, Tidevall, Saltvik, Wavehold, Ulvsted, Frostharbor, Kelpness, Stormwick, Breakwater. Leaders: Jarl Eirik Saltbeard, Ragna Wavecaller, Torvald Ostmar, Helka the Grey, Sten Ravensson, Asta Keelbreaker.
* **Tal-Shirun** - cities: Tal-Shirun, Qasr Ilhar, Sandmouth, Zahrabad, Mirage Wells, Ashkari, Dunehaven, Ilmeret, Seven Palms, Qarameth, Saffra, Tamarisk Gate, Burnished Rock. Leaders: Caravan-Queen Ilhara, Qadim Sand-Eye, Zarif the Wanderer, Nazreen of the Wells, Haddar Starguide, Samira Dunewalker.
* **Ombrasa** - cities: Ombrasa, Kessuvi, Tamboro, Lumora Falls, Vashango, Iriketa, Mbelo Ridge, Sangadu, Okowa, Zimbari, Rainhollow, Tuskgate, Fernmouth. Leaders: Queen Nyamba Tusk-Crowned, King Obaru, Selenka of the Canopy, Mwenda Rainmaker, Ishola the Elephant-Lord, Taziri Vine-Wise.
* **Mhorvane** - cities: Mhorgal, Windmarch, Yurtstead, Altun Bar, Grassfire, Silvermane, Hoofreach, Sky Camp, Kharun, Ossut, Blue Horse Ford, Ulgat, Tall Grass. Leaders: Khan Batur Windborn, Oyuna Swiftbow, Jochar the Rider, Sarnai of the Herds, Kuldar Stormhoof, Altani Bowmaiden.
* **Caldessa** - cities: Caldessa, Porto Varre, Lucenza, Miravella, Sant'Orlo, Belcaro, Torremare, Ambreccia, Vallena, Corvaso, Fiorgento, Sestriva, Lantera. Leaders: Magnifica Livia Orsenna, Ser Cosimo Belcaro, Primo Teobaldo Marr, Donna Serafina Gilt, Ser Orlando Vallena, Lady Bianca Coinwright.
* **Ysmaren** - cities: Ysmaren, Thaloria, Pellenis, Ithrame, Corenthe, Myrrhaeum, Asterion, Kallidra, Nerissa, Orphalis, Selanthe, Vathira, Elyndra. Leaders: Archon Melantha, Philorin the Sage, Theodra Lampbearer, Kallias Inkhand, Sophrona of the Stoa, Demetrion Starward.
* **Zerath** - cities: Zerath, Pashmar, Ivanshar, Kuristan, Jade Gate, Saffron Seat, Darvesh, Hazarak, Tirazan, Esfaran, Shahrevan, Orumi, Pearl Terrace. Leaders: Empress Roshana, Emperor Darvan the Measured, Minister Tavir, Empress Navira, Emperor Kesrom, Regent Amitra.
* **Brannoch** - cities: Brannoch, Dun Arrach, Caer Ellis, Glenwyrd, Thornvale, Ashgrove, Mossbarrow, Rowan Hill, Larchmere, Fernwhistle, Oakhollow, Wyrmwood, Tir Calla. Leaders: High Chief Morwen, Branoc the Tall, Elowen Oakheart, Fergal Thornspear, Cadha Mistwalker, Rhun Bearcloak.
* **Akkora** - cities: Akkora, Ashkur, Emberreach, Cinder Gate, Basalt Throne, Kurgal, Smelterhold, Obsidian Rim, Narsu, Pyrrak, Forgewell, Lavaford, Sulfurmouth. Leaders: Forge-King Urzak, Ishtava Flamehand, Belzor the Smith, Kirra Ashborn, Tazmun Cinderlord, Ninsar Anvilwise.
* **Pelloria** - cities: Pelloria, Marenza, Calypte, Seabright, Olivane, Tessara, Coralis, Portelle, Brinefold, Gullhaven, Azurine, Shellcove, Wavecrest. Leaders: Admiral Cassia Brine, Lord Teodor Gull, Navarch Iliana, Captain-Regent Marcen, Lady Seraphine Wave, Admiral Doran Keel.
* **Druvask** - cities: Druvask, Yarvost, Belogor, Snezhan, Kolvara, Ledyana, Volkanna, Zimreth, Pelyna, Krasnet, Burannik, Ilmara, Vetrovka. Leaders: Voivode Rada Frostborn, Grand Prince Yaromir, Mirena the White, Dobran Ironfrost, Zorya Winterhold, Bogdar the Unbending.
* **Sennagar** - cities: Sennagar, Lotus Reach, Kanthavar, Reedhaven, Ushpala, Mirathi, Nilavet, Silt Gate, Paddyford, Harvaneh, Ombrel, Ketumar, Rainmouth. Leaders: Matriarch Ishvani, Lord Haran of the Floods, Devika Rice-Queen, Prabhan the Steward, Sunaya Lotusborn, Maheel Silt-Keeper.
* **Iridane** - cities: Iridane, Starfall Ridge, Quellmar, Cloudsteps, Tiralca, Ashpeak, Moonterrace, Halcarra, Vicunya, Skylark Pass, Orrumbe, Solmara, Condor Gate. Leaders: Star-Reader Ayela, High Seer Qorin, Illari Sunward, Tupar the Measurer, Nayra Moonwatch, Kuntur Highspire.
* **Orrowyn** - cities: Orrowyn, Fennwood, Silverbough, Greenhallow, Larkspur, Briarwatch, Quiverwood, Mistglade, Yewdale, Sunfern, Willowmere, Hartsleap, Bracken Hold. Leaders: Lady Elarra Swiftarrow, Lord Tamsin Greenwode, Ivo Longdraw, Maelis Fernsong, Corran Yewhand, Wren Silverbough.
* **Vey Tamar** - cities: Vey Tamar, Stilthome, Mirefen, Reedwater, Bogmoor, Heronshade, Lillowen, Cypress Deep, Murkhaven, Fogmere, Sedgefield, Mangrove Gate, Eelbridge. Leaders: Marsh-Mother Ysolt, Tamar the Elder, Corva Reedsinger, Ilan Heronfoot, Sabeth Mistweaver, Oren Bogwarden.
* **Calvenor** - cities: Calvenor, Gearford, Cogsmouth, Brassmoor, Ironwick, Steamhollow, Pistonbury, Coalbridge, Rivetton, Smokestack Ridge, Boilerdale, Copperton, Kilnham. Leaders: Chief Engineer Ada Brassington, Magnus Gearwright, Prudence Coalfield, Silas Ironwick, Theodora Steam, Augustin Rivet.

## 9. Governments

| Tier | Government | Leader | Effects | Description |
|---|---|---|---|---|
| 1 | **Council of Elders** (`council`) | Elder Chief | research cost -10 %; research time -10 %; pop cap +5 | Elders of every clan deliberate together; the young nation grows by learning. |
| 1 | **The Warhost** (`warhost`) | Warlord | military units damage +5 %; military units time -15 %; pop cap +5 | War bands sworn to a single war leader; the whole people is an army. |
| 2 | **The Trade League** (`trade_league`) | Grand Factor | caravan income +25 %; market prices +20 % in your favour; Gold cap +25 %; +30 Gold/min | A league of merchant houses rules through ledgers and contracts. |
| 2 | **The High Throne** (`high_throne`) | High Marshal | all buildings hp +15 %; attrition dealt +50 %; cavalry hp +10 %; territory radius +10 % | An anointed monarch, sworn nobles and stone castles on every border. |
| 3 | **The People's Assembly** (`assembly`) | First Chancellor | Food gather rate +8 %; Timber gather rate +8 %; Ore gather rate +8 %; research cost -10 %; pop cap +15 | Elected delegates from every city; free citizens work and invent. |
| 3 | **The Iron Directorate** (`directorate`) | Iron Director | military units hp +10 %; military units cost -10 %; attrition taken -30 %; pop cap +10 | A command state that turns every factory and farm toward the front. |

Tier 1 unlocks with Civic I, tier 2 with Civic III, tier 3 with Civic V. Adopting a government replaces the previous one.

## 10. Rare resources

Worked by caravans standing on the deposit. Effects apply while at least one caravan works it (they do not stack).

| # | Rare | Gold/min per caravan | Effects | Description |
|---|---|---|---|---|
| 0 | Amber (`amber`) | 20 | Timber gather rate +8 %; healing +10 % | Fossil resin prized by carvers and healers. |
| 1 | Silk (`silk`) | 25 | caravan income +15 % | Shimmering cloth from moth farms; the oldest luxury trade. |
| 2 | Incense (`incense`) | 20 | healing +20 %; territory radius +5 % | Fragrant resin burned in every temple. |
| 3 | Salt (`salt`) | 18 | Food gather rate +5 %; attrition taken -10 % | Preserves food for long winters and long campaigns. |
| 4 | Jade (`jade`) | 25 | wonders cost -10 %; wonders hp +10 % | Green stone of kings, carved into seals and monuments. |
| 5 | Obsidian (`obsidian`) | 20 | infantry-class units damage +5 % | Volcanic glass that takes a razor edge. |
| 6 | Wild Horses (`wild_horses`) | 15 | cavalry cost -10 % | Free-running herds ready to be broken to the saddle. |
| 7 | Spices (`spices`) | 30 | market prices +15 % in your favour | Peppers and barks worth their weight in gold. |

## 11. Special effect keys used

| Key | Meaning | Granted by |
|---|---|---|
| `free_first_farm` | first farm of each city is free | Sennagar |
| `instant_upgrade` | line upgrades complete instantly | Akkora |
| `fast_capture` | capture time halved | Korrath Holds |
| `city_heal` | units in own territory heal 1 %/s | Vey Tamar |
| `no_attrition_taken` | own units ignore attrition | Ostmere |
| `lethal_attrition` | attrition can kill | Druvask, tech civic_5 |
| `ship_cost_half_timber` | ships cost 50 % less Timber | Pelloria |
| `scholar_double` | scholars gather x1.5 Knowledge | Ysmaren |
| `caravan_vision` | caravans +50 % sight, reveal routes | Tal-Shirun |
| `start_extra_city` | start with a second City Center | Zerath |
| `free_workers_on_city` | each new city spawns 2 free workers | Brannoch |
| `loot_on_kill` | gain 25 % of killed units' cost as Gold | Korrath Holds |
| `knowledge_from_buildings` | +1 Knowledge/min per standing building | Iridane |
| `fast_build` | builders work +25 % faster | Calvenor |
| `border_forts` | forts/towers project +50 % influence | Druvask |
| `cavalry_regen` | cavalry regenerate 0.5 %/s out of combat | Mhorvane |

## 12. Balance notes

* **Era scaling.** Each standard military tier has ~1.2x the hp and ~1.2x the damage of the previous era's tier
  (about 1.45x hp x dps) for ~1.25x the cost; era advances cost ~1.5x the previous one.
* **Counter calibration.** Light/heavy infantry and the three cavalry lines get their hp from a fixed equal-cost
  strength ratio against ranged infantry of the same era (LI 1.75, HI 1.70, LC 1.45, HC 1.57, RC 1.15), so the
  rock-paper-scissors above holds in every era despite cost rounding. `crates/sim/tests/data_content.rs` re-checks
  the key duels, bonuses, spans and targets.
* **Economy.** Founding caps (140 Food/Timber, 100 Ore/Gold, 60 Knowledge) bind at ~7 workers per resource, so
  Commerce research (+35 % per level) and the economy techs are the main growth path; a fully researched Digital
  economy has caps of roughly 750-1200 per resource. Trickle income (City Centers, wonders, governments) is uncapped.
* **Gold.** Founding content costs no Gold; Gold arrives from City trickle, then Bronze-era caravans (~29/min each).
* **Fuel.** Oil Wells need Petrochemistry (Science VI, Steam Era). Machine-era vehicles, aircraft and the Airfield
  cost Fuel; the Digital Era advance costs 600 Fuel.
* **Population.** 30 base + 150 from the Martial track + 10 Royal Census + up to 15 from governments and 20 from
  wonders, limited to 200. Siege, heavy warships, tanks and bombers take 2 pop; leaders take none.
* **Modifier stacking.** Percentage modifiers add up before `Mods::compute` clamps cost/time multipliers at x0.1.
  The content keeps clear of that floor: the deepest research discount (Science I-VII -35 %, Council or Assembly
  -10 %, Hall of Ten Thousand Scrolls -10 %, Lattice Archive -10 %, Ysmaren -10 %) leaves research at 25 % of base,
  unit costs never drop below 70 % and attrition resistance tops out at 90 % (only `no_attrition_taken` gives
  immunity). `crates/sim/tests/data_review.rs` checks this for every nation and government.
* **Speeds.** Standard units stay inside the DESIGN.md §1 bands (infantry 1.9-2.2, cavalry 3.2-3.8, vehicles 2.8-4,
  ships 2.6-4.5, aircraft 7-10); uniques may be slower (war elephants) but never faster than their band.
* **Leaders.** Every leader has exactly one active ability (listed first, so `UseAbility` index 0 triggers it) and one
  passive aura (Supply or Heal).
* **Test worlds.** The first nation (Valdren) only has match-start bonuses and a wonder discount, so
  `World::new_flat` worlds see raw data numbers (checked by `first_nation_is_inert_in_test_worlds`). Its unique
  unit (Lockwarden) replaces only the Renaissance heavy-infantry tier, so test players' line tiers below the
  Renaissance equal `defs.line_tiers`.
