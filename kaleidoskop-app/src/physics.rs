//! Objektkammer: starre Körper in einer runden, gleichmäßig drehenden Kammer.
//!
//! Die Kammer hat etwas Tiefe: Die farbigen Teile liegen in einer Schicht, die großen
//! Klarteile, Kristalle und Linsen gleiten in einer zweiten Schicht darüber und brechen
//! das Bild der farbigen Teile.

use rapier2d::prelude::*;

use crate::pieces::{Kind, Library, Material, Rng, Spawn};
use crate::settings::Chamber;

pub const RW: f32 = 0.97;
pub const STEP: f32 = 1.0 / 240.0;

pub struct Piece {
    pub handle: RigidBodyHandle,
    pub kind: Kind,
    /// belegte Fläche in Kammerradien², für die Füllmenge
    pub area: f32,
    pub layer: u32,
    pub ext: f32,
    pub half_h: f32,
    coll: ColliderHandle,
    pub mat: Material,
    pub top: bool,
    pub density: f32,
    /// Lage vor und nach dem letzten Physikschritt: x, y, Winkel
    pub prev: [f32; 3],
    pub cur: [f32; 3],
}

pub struct Physics {
    world: PhysicsWorld,
    wall: RigidBodyHandle,
    pub pieces: Vec<Piece>,
    pub angle_prev: f32,
    pub angle: f32,
    pub omega: f32,
    chamber: Chamber,
    liveliness: f32,
}

const G_WALL: Group = Group::GROUP_4;

fn groups(depth: u32) -> InteractionGroups {
    let me = match depth {
        0 => Group::GROUP_1,
        1 => Group::GROUP_2,
        _ => Group::GROUP_3,
    };
    let filter = me | G_WALL;
    InteractionGroups::new(me, filter, InteractionTestMode::And)
}

impl Physics {
    pub fn new() -> Physics {
        let mut world = PhysicsWorld::new();
        world.integration_parameters.dt = STEP;
        world.integration_parameters.num_solver_iterations = 6;
        let wall = world.bodies.insert(RigidBodyBuilder::kinematic_velocity_based().build());
        // Dicke Wand aus 128 Ringstücken: Eine dünne Linie ließ unter Druck Teile hindurchrutschen
        let n = 128;
        let thick = 0.4;
        for i in 0..n {
            let a0 = i as f32 / n as f32 * std::f32::consts::TAU;
            let a1 = (i + 1) as f32 / n as f32 * std::f32::consts::TAU;
            let pts: Vec<Vector> = [(a0, RW), (a1, RW), (a1, RW + thick), (a0, RW + thick)]
                .iter()
                .map(|&(a, r)| Vector::new(a.cos() * r, a.sin() * r))
                .collect();
            let coll = ColliderBuilder::convex_hull(&pts)
                .unwrap()
                .friction(0.75)
                .restitution(0.05)
                .collision_groups(InteractionGroups::new(G_WALL, Group::ALL, InteractionTestMode::And))
                .build();
            world.colliders.insert_with_parent(coll, wall, &mut world.bodies);
        }
        Physics {
            world,
            wall,
            pieces: Vec::new(),
            angle_prev: 0.0,
            angle: 0.0,
            omega: 0.0,
            chamber: Chamber::Dry,
            liveliness: 1.0,
        }
    }

    fn add(&mut self, lib: &Library, s: &Spawn, pos: Vector, rng: &mut Rng) {
        let v = &lib.variants[s.variant];
        let top = v.kind.top_layer();
        let depth = if top { 2 } else { 0 };
        let ang = rng.range(0.0, std::f32::consts::TAU);
        let body = RigidBodyBuilder::dynamic()
            .translation(pos)
            .rotation(ang)
            .can_sleep(false)
            .ccd_enabled(s.ext < 0.06)
            .build();
        let handle = self.world.bodies.insert(body);
        let pts: Vec<Vector> = v.hull.iter().map(|p| Vector::new(p[0] * s.ext, p[1] * s.ext)).collect();
        let builder = ColliderBuilder::convex_hull(&pts).unwrap_or_else(|| ColliderBuilder::ball(s.ext * 0.8));
        let coll = builder
            .density(1.0)
            .friction(0.32)
            .restitution(0.04)
            .collision_groups(groups(depth))
            .build();
        let coll = self.world.colliders.insert_with_parent(coll, handle, &mut self.world.bodies);
        let cur = [pos.x, pos.y, ang];
        let density = rng.range(0.75, 1.45);
        self.apply_mode(handle, density);
        self.pieces.push(Piece {
            handle,
            kind: v.kind,
            area: v.area * s.ext * s.ext,
            layer: v.layer,
            ext: s.ext,
            half_h: v.half_h,
            coll,
            mat: s.mat,
            top,
            density,
            prev: cur,
            cur,
        });
    }

    pub fn remove(&mut self, idx: usize) {
        let p = self.pieces.remove(idx);
        self.world.bodies.remove(
            p.handle,
            &mut self.world.islands,
            &mut self.world.colliders,
            &mut self.world.impulse_joints,
            &mut self.world.multibody_joints,
            &mut self.world.soft_bodies,
            true,
        );
    }

    /// Ein neues Teil von oben in die laufende Kammer fallen lassen, an eine freie Stelle
    pub fn drop_in(&mut self, lib: &Library, s: &Spawn, rng: &mut Rng) {
        let top = lib.variants[s.variant].kind.top_layer();
        let mut best = (Vector::new(0.0, 0.6), f32::MIN);
        for _ in 0..24 {
            let x = rng.range(-0.6, 0.6);
            let ymax = ((RW - s.ext) * (RW - s.ext) - x * x).max(0.0).sqrt();
            let pos = Vector::new(x, rng.range(0.2, ymax.max(0.25)));
            // Abstand zum nächsten Teil derselben Schicht: je größer, desto besser
            let gap = self
                .pieces
                .iter()
                .filter(|p| p.top == top)
                .map(|p| ((p.cur[0] - pos.x).powi(2) + (p.cur[1] - pos.y).powi(2)).sqrt() - p.ext - s.ext)
                .fold(f32::MAX, f32::min);
            if gap > best.1 {
                best = (pos, gap);
            }
            if gap > 0.0 {
                break;
            }
        }
        self.add(lib, s, best.0, rng);
    }

    pub fn fill(&mut self, lib: &Library, spawns: Vec<Spawn>, rng: &mut Rng) {
        while !self.pieces.is_empty() {
            self.remove(self.pieces.len() - 1);
        }
        for s in spawns {
            let a = rng.range(0.0, std::f32::consts::TAU);
            let r = rng.f().sqrt() * (RW - s.ext * 0.9).max(0.05);
            let pos = Vector::new(a.cos() * r, a.sin() * r * 0.6 + 0.2);
            self.add(lib, &s, pos, rng);
        }
        // Die Teile fallen lassen, bevor das erste Bild erscheint
        let omega = self.omega;
        self.omega = 0.0;
        for _ in 0..(2.5 / STEP) as usize {
            self.step();
        }
        self.omega = omega;
        for p in &mut self.pieces {
            p.prev = p.cur;
        }
        self.angle_prev = self.angle;
    }

    pub fn set_mode(&mut self, chamber: Chamber, liveliness: f32) {
        if chamber == self.chamber && (liveliness - self.liveliness).abs() < 1e-4 {
            return;
        }
        self.chamber = chamber;
        self.liveliness = liveliness;
        // Lebhaftigkeit skaliert die Schwerkraft, damit Bewegungen schneller oder ruhiger werden
        self.world.gravity = Vector::new(0.0, -9.0 * liveliness);
        let all: Vec<(RigidBodyHandle, f32)> = self.pieces.iter().map(|p| (p.handle, p.density)).collect();
        for (h, d) in all {
            self.apply_mode(h, d);
        }
    }

    fn apply_mode(&mut self, handle: RigidBodyHandle, density: f32) {
        let b = &mut self.world.bodies[handle];
        match self.chamber {
            Chamber::Dry => {
                b.set_gravity_scale(1.0, true);
                b.set_linear_damping(0.35);
                b.set_angular_damping(0.8);
            }
            Chamber::Oil => {
                // Auftrieb: leichte Teile steigen, schwere sinken langsam
                b.set_gravity_scale((density - 1.0) * 0.5, true);
                b.set_linear_damping(4.5);
                b.set_angular_damping(5.0);
            }
        }
    }

    /// Schwerkraft frei setzen (Android: Neigen des Geräts)
    pub fn set_gravity(&mut self, g: [f32; 2]) {
        self.world.gravity = Vector::new(g[0], g[1]);
    }

    pub fn step(&mut self) {
        let omega = self.omega;
        self.world.bodies[self.wall].set_angvel(omega, true);
        if self.chamber == Chamber::Oil {
            // Das Öl wird von der drehenden Kammer mitgenommen
            for p in &self.pieces {
                let b = &mut self.world.bodies[p.handle];
                let t = b.translation();
                let fluid = Vector::new(-omega * t.y, omega * t.x);
                let v = b.linvel();
                b.set_linvel(v + (fluid - v) * (1.5 * STEP), true);
            }
        }
        self.world.step();
        self.angle_prev = self.angle;
        self.angle = self.world.bodies[self.wall].rotation().angle();
        let colls = &self.world.colliders;
        for p in &mut self.pieces {
            let b = &mut self.world.bodies[p.handle];
            let mut t = b.translation();
            // In der Kammer halten: Flache Splitter rutschten sonst an der Wand entlang in sie hinein,
            // drehten dann fest mit ihr mit und waren aus dem Bild verschwunden.
            // Ragt der äußerste Punkt eines Teils in die Wand, wird es um so viel nach innen geschoben.
            let r = t.length();
            let mut far = (0.0f32, Vector::new(0.0, 0.0));
            if let Some(poly) = colls.get(p.coll).and_then(|c| c.shape().as_convex_polygon().map(|s| (c.position(), s))) {
                for q in poly.1.points() {
                    let w = *poly.0 * *q;
                    let d = w.length();
                    if d > far.0 {
                        far = (d, w);
                    }
                }
            }
            if !r.is_finite() {
                t = Vector::new(0.0, 0.0);
                b.set_translation(t, true);
                b.set_linvel(Vector::new(0.0, 0.0), true);
                p.cur[0] = t.x;
                p.cur[1] = t.y;
            } else if far.0 > RW + 0.004 {
                let n = far.1 / far.0;
                t -= n * (far.0 - RW - 0.003);
                b.set_translation(t, true);
                let v = b.linvel();
                let out = v.dot(n);
                if out > 0.0 {
                    b.set_linvel(v - n * out, true);
                }
                p.cur[0] = t.x;
                p.cur[1] = t.y;
            }
            p.prev = p.cur;
            let mut a = b.rotation().angle();
            // Winkel stetig halten, damit die Zwischenbilder nicht springen
            while a - p.prev[2] > std::f32::consts::PI {
                a -= std::f32::consts::TAU;
            }
            while a - p.prev[2] < -std::f32::consts::PI {
                a += std::f32::consts::TAU;
            }
            p.cur = [t.x, t.y, a];
        }
    }

    /// Für Tests: Teile, die um mehr als `tol` in der Wand stecken
    #[cfg(test)]
    pub fn stuck(&self, tol: f32) -> usize {
        self.pieces
            .iter()
            .filter(|p| {
                let b = &self.world.bodies[p.handle];
                b.colliders().iter().any(|&h| {
                    let c = &self.world.colliders[h];
                    let pos = c.position();
                    c.shape().as_convex_polygon().is_some_and(|poly| poly.points().iter().any(|q| (*pos * *q).length() > RW + tol))
                })
            })
            .count()
    }

    /// Ruck am Gerät: alle Teile bekommen die Geschwindigkeit `v` dazu (Trägheit), etwas gestreut
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn jolt(&mut self, v: [f32; 2], rng: &mut Rng) {
        for p in &self.pieces {
            let b = &mut self.world.bodies[p.handle];
            let k = rng.range(0.7, 1.2);
            let lv = b.linvel();
            b.set_linvel(lv + Vector::new(v[0] * k, v[1] * k), true);
            b.set_angvel(b.angvel() + rng.range(-3.0, 3.0), true);
        }
    }

    pub fn shake(&mut self, rng: &mut Rng) {
        for p in &self.pieces {
            let b = &mut self.world.bodies[p.handle];
            let m = b.mass();
            b.apply_impulse(Vector::new(rng.range(-0.8, 0.8), rng.range(0.6, 2.0)) * m, true);
            b.apply_torque_impulse(rng.range(-0.02, 0.02) * m, true);
        }
    }
}
