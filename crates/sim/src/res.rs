//! Resources and resource bundles.

use serde::{Deserialize, Serialize};
use std::ops::{Add, AddAssign, Index, IndexMut, Mul, Sub, SubAssign};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Resource {
    Food,
    Timber,
    Ore,
    Gold,
    Knowledge,
    Fuel,
}

pub const RESOURCE_COUNT: usize = 6;

impl Resource {
    pub const ALL: [Resource; RESOURCE_COUNT] = [
        Resource::Food,
        Resource::Timber,
        Resource::Ore,
        Resource::Gold,
        Resource::Knowledge,
        Resource::Fuel,
    ];

    #[inline]
    pub fn idx(self) -> usize {
        self as usize
    }

    pub fn name(self) -> &'static str {
        match self {
            Resource::Food => "Food",
            Resource::Timber => "Timber",
            Resource::Ore => "Ore",
            Resource::Gold => "Gold",
            Resource::Knowledge => "Knowledge",
            Resource::Fuel => "Fuel",
        }
    }
}

/// A bundle of all six resources. In data files it is written as a map, e.g.
/// `(food: 50, timber: 20)`; omitted resources default to zero.
#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Res {
    pub food: f32,
    pub timber: f32,
    pub ore: f32,
    pub gold: f32,
    pub knowledge: f32,
    pub fuel: f32,
}

impl Res {
    pub const ZERO: Res = Res { food: 0.0, timber: 0.0, ore: 0.0, gold: 0.0, knowledge: 0.0, fuel: 0.0 };

    pub fn splat(v: f32) -> Res {
        Res { food: v, timber: v, ore: v, gold: v, knowledge: v, fuel: v }
    }

    pub fn from_array(a: [f32; RESOURCE_COUNT]) -> Res {
        Res { food: a[0], timber: a[1], ore: a[2], gold: a[3], knowledge: a[4], fuel: a[5] }
    }

    pub fn to_array(self) -> [f32; RESOURCE_COUNT] {
        [self.food, self.timber, self.ore, self.gold, self.knowledge, self.fuel]
    }

    pub fn single(r: Resource, v: f32) -> Res {
        let mut out = Res::ZERO;
        out[r] = v;
        out
    }

    /// True if every component of `self` is >= the matching component of `cost`.
    pub fn covers(&self, cost: &Res) -> bool {
        Resource::ALL.iter().all(|&r| self[r] + 1e-4 >= cost[r])
    }

    pub fn total(&self) -> f32 {
        self.to_array().iter().sum()
    }

    pub fn is_zero(&self) -> bool {
        self.to_array().iter().all(|v| v.abs() < 1e-6)
    }

    pub fn max0(self) -> Res {
        Res::from_array(self.to_array().map(|v| v.max(0.0)))
    }

    pub fn component_mul(self, o: Res) -> Res {
        let a = self.to_array();
        let b = o.to_array();
        Res::from_array([a[0] * b[0], a[1] * b[1], a[2] * b[2], a[3] * b[3], a[4] * b[4], a[5] * b[5]])
    }

    pub fn round(self) -> Res {
        Res::from_array(self.to_array().map(|v| v.round()))
    }

    /// Iterate non-zero components.
    pub fn iter_nonzero(&self) -> impl Iterator<Item = (Resource, f32)> + '_ {
        Resource::ALL.iter().copied().map(move |r| (r, self[r])).filter(|(_, v)| v.abs() > 1e-6)
    }
}

impl Index<Resource> for Res {
    type Output = f32;
    fn index(&self, r: Resource) -> &f32 {
        match r {
            Resource::Food => &self.food,
            Resource::Timber => &self.timber,
            Resource::Ore => &self.ore,
            Resource::Gold => &self.gold,
            Resource::Knowledge => &self.knowledge,
            Resource::Fuel => &self.fuel,
        }
    }
}

impl IndexMut<Resource> for Res {
    fn index_mut(&mut self, r: Resource) -> &mut f32 {
        match r {
            Resource::Food => &mut self.food,
            Resource::Timber => &mut self.timber,
            Resource::Ore => &mut self.ore,
            Resource::Gold => &mut self.gold,
            Resource::Knowledge => &mut self.knowledge,
            Resource::Fuel => &mut self.fuel,
        }
    }
}

impl Add for Res {
    type Output = Res;
    fn add(self, o: Res) -> Res {
        let a = self.to_array();
        let b = o.to_array();
        Res::from_array([a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3], a[4] + b[4], a[5] + b[5]])
    }
}
impl Sub for Res {
    type Output = Res;
    fn sub(self, o: Res) -> Res {
        let a = self.to_array();
        let b = o.to_array();
        Res::from_array([a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3], a[4] - b[4], a[5] - b[5]])
    }
}
impl AddAssign for Res {
    fn add_assign(&mut self, o: Res) {
        *self = *self + o;
    }
}
impl SubAssign for Res {
    fn sub_assign(&mut self, o: Res) {
        *self = *self - o;
    }
}
impl Mul<f32> for Res {
    type Output = Res;
    fn mul(self, k: f32) -> Res {
        Res::from_array(self.to_array().map(|v| v * k))
    }
}
