//! A wheel (Wheel Designer, brief 57 part 4): a component made from a tire
//! and a flat tread, kept live. Its definition holds a [`Wheel`]; what is
//! inside it (the tire, the hub, and the tread's pitches round the axle)
//! is made from that, as locked groups, and made again whenever the wheel
//! changes or the tread it links to is edited.

use std::sync::Arc;

use prism_math::{DAffine3, DVec3};
use prism_ops::tire::{Fit, Tire};
use prism_topo::Model;
use serde::{Deserialize, Serialize};

use super::{Assembly, DefId, Definition, Instance, InstanceId};

/// How high above the tread a new wheel's lowest point sits (metres).
pub const ABOVE_TREAD: f64 = 1.0;

pub const NOT_A_WHEEL: &str = "That is not a wheel";
pub const TREAD_GONE: &str = "The tread was deleted: pick another with Use Selection";

/// What a wheel is made from. The axle is the definition's red axis, the
/// middle of the tire at its origin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Wheel {
    pub tire: Tire,
    pub fit: Fit,
    /// The game version's detail (its mesh and normal map only).
    #[serde(default)]
    pub detail: prism_ops::tire::Detail,
    /// The tread's definition (a component), if it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tread: Option<DefId>,
    /// What the last making gave.
    #[serde(default)]
    pub built: Built,
    /// The normal map baked for the game version (Bake Normal Map), until
    /// the wheel changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub map: Option<crate::image::ImageId>,
}

/// What making a wheel gave: the pitches round it, how much each was
/// stretched along, and anything to tell the owner.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Built {
    #[serde(default)]
    pub count: u32,
    #[serde(default)]
    pub along: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl Wheel {
    pub fn new(tread: Option<DefId>) -> Wheel {
        Wheel {
            tire: Tire::default(),
            fit: Fit::default(),
            detail: Default::default(),
            tread,
            built: Built::default(),
            map: None,
        }
    }
}

impl Assembly {
    /// The wheel a definition is, if it is one.
    pub fn wheel(&self, def: DefId) -> Option<&Wheel> {
        self.def(def)?.wheel.as_ref()
    }

    /// Make a wheel from the group or component `tread` in `ctx` (a group
    /// becomes a component, so the wheel can link to it), placed above the
    /// tread with its axle along red. Returns the new wheel's instance.
    pub fn make_wheel(&mut self, ctx: DefId, tread: InstanceId) -> Option<InstanceId> {
        let inst = *self.def(ctx)?.instances.get(&tread)?;
        let tdef = inst.def;
        let name = self.free_name("Wheel");
        // The tread is packed with the wheel: a component named after it
        // (not starting with "Wheel", which game scripts may look for),
        // kept when its instance is deleted.
        if !self.def(tdef)?.is_component() {
            let tname = self.free_name(&format!("Tread of {name}"));
            self.def_mut_live(tdef)?.name = Some(tname);
        }
        let flat = self.def_flattened(tdef)?;
        let (lo, hi) = flat.bbox()?;
        let corners = (0..8).map(|i| {
            inst.transform.transform_point3(DVec3::new(
                if i & 1 == 0 { lo.x } else { hi.x },
                if i & 2 == 0 { lo.y } else { hi.y },
                if i & 4 == 0 { lo.z } else { hi.z },
            ))
        });
        let (wlo, whi) = corners.fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(a, b), p| {
            (a.min(p), b.max(p))
        });
        let spec = Wheel::new(Some(tdef));
        let up = whi.z + ABOVE_TREAD + spec.tire.radius;
        let def = self.new_def(Definition {
            model: Model::new(),
            name: Some(name),
            wheel: Some(spec),
            glue: None,
            ..Definition::default()
        });
        let id = self.new_instance();
        let at = DAffine3::from_translation(DVec3::new(
            (wlo.x + whi.x) / 2.0,
            (wlo.y + whi.y) / 2.0,
            up,
        ));
        self.def_mut_live(ctx)?
            .instances
            .insert(id, Instance { def, transform: at });
        // Made once it is placed (making prunes what nothing reaches).
        self.rebuild_wheel(def);
        Some(id)
    }

    /// Change a wheel and make it again. False when `def` is no wheel.
    pub fn set_wheel(&mut self, def: DefId, wheel: Wheel) -> bool {
        let Some(d) = self.def_mut_live(def).filter(|d| d.wheel.is_some()) else {
            return false;
        };
        d.wheel = Some(wheel);
        self.rebuild_wheel(def);
        true
    }

    /// Keep `image` as the wheel's baked normal map. False when `def` is
    /// no wheel.
    pub fn set_wheel_map(&mut self, def: DefId, image: crate::image::Image) -> bool {
        if self.wheel(def).is_none() {
            return false;
        }
        let id = image.id();
        self.add_image(image);
        if let Some(Some(w)) = self.def_mut_live(def).map(|d| d.wheel.as_mut()) {
            w.map = Some(id);
        }
        true
    }

    /// Why `wheel` cannot be made as asked, if it cannot.
    pub fn wheel_refusal(&self, wheel: &Wheel) -> Option<&'static str> {
        if let Err(why) = wheel.tire.profile() {
            return Some(why);
        }
        let tread = wheel.tread?;
        let Some(flat) = self.def_flattened(tread) else {
            return Some(TREAD_GONE);
        };
        wheel.tire.wrap(&flat, &wheel.fit).err()
    }

    /// Make what is inside the wheel `def` again from its [`Wheel`]: the
    /// tire, the hub and the pitches, each a locked group. When the tread
    /// cannot be wrapped, the tire and hub are still made and the reason
    /// kept in the wheel's note.
    pub(crate) fn rebuild_wheel(&mut self, def: DefId) {
        let Some(spec) = self.wheel(def).cloned() else {
            return;
        };
        let Ok(body) = spec.tire.body() else {
            return;
        };
        let hub = spec.tire.hub();
        let mut built = Built::default();
        let wrapped = match spec.tread {
            Some(t) => match self.def_flattened(t) {
                Some(flat) => match spec.tire.wrap(&flat, &spec.fit) {
                    Ok(w) => Some(w),
                    Err(why) => {
                        built.note = Some(why.to_owned());
                        None
                    }
                },
                None => {
                    built.note = Some(TREAD_GONE.to_owned());
                    None
                }
            },
            None => None,
        };
        if let Some(d) = self.def_mut_live(def) {
            d.instances.clear();
        }
        let mut made = Vec::new();
        made.extend(self.add_group_model(def, body, "Tire", DAffine3::IDENTITY));
        made.extend(self.add_group_model(def, hub, "Hub", DAffine3::IDENTITY));
        if let Some(w) = wrapped {
            if w.open_seam {
                built.note = Some(
                    "The tread's two ends do not match, so a seam shows between pitches".into(),
                );
            }
            built.count = w.count;
            built.along = w.along;
            if let Some(first) = self.add_group_model(def, w.pitch, "Tread", DAffine3::IDENTITY) {
                made.push(first);
                let pdef = self
                    .def(def)
                    .and_then(|d| d.instances.get(&first))
                    .map(|i| i.def);
                if let Some(pdef) = pdef {
                    let step = std::f64::consts::TAU / f64::from(w.count.max(1));
                    for k in 1..w.count {
                        let id = self.new_instance();
                        let at = DAffine3::from_rotation_x(-step * f64::from(k));
                        if let Some(d) = self.def_mut_live(def) {
                            d.instances.insert(
                                id,
                                Instance {
                                    def: pdef,
                                    transform: at,
                                },
                            );
                        }
                        self.set_name(id, "Tread");
                        made.push(id);
                    }
                }
            }
        }
        for id in made {
            self.locked.insert(id);
        }
        if let Some(Some(wheel)) = self.def_mut_live(def).map(|d| d.wheel.as_mut()) {
            wheel.built = built;
            // A map baked before this change no longer fits it.
            wheel.map = None;
        }
        self.prune();
    }

    /// After a command: make again every wheel whose tread changed since
    /// `before` (one undo step with the edit).
    pub(crate) fn refresh_wheels(&mut self, before: &Assembly) {
        let wheels: Vec<(DefId, DefId)> = self
            .defs
            .iter()
            .filter_map(|(id, d)| d.wheel.as_ref().and_then(|w| w.tread).map(|t| (*id, t)))
            .collect();
        for (wheel, tread) in wheels {
            if self.same_tree(before, tread) {
                continue;
            }
            if self.def_flattened(tread) != before.def_flattened(tread) {
                self.rebuild_wheel(wheel);
            }
        }
    }

    /// Whether `def` and everything inside it are the very same as in
    /// `other` (not even touched since).
    fn same_tree(&self, other: &Assembly, def: DefId) -> bool {
        let mut stack = vec![def];
        while let Some(d) = stack.pop() {
            match (self.defs.get(&d), other.defs.get(&d)) {
                (Some(a), Some(b)) if Arc::ptr_eq(a, b) => {
                    stack.extend(a.instances.values().map(|i| i.def));
                }
                (None, None) => {}
                _ => return false,
            }
        }
        true
    }
}
