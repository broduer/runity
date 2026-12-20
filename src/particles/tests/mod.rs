//! Shared helpers and submodule wiring for particle system tests.

use crate::core::{Entity, Scene};
use crate::particles::ParticleSystem;

mod emission;
mod lifecycle;
mod rendering;
mod validation;

pub(super) fn add_system(scene: &mut Scene, ps: ParticleSystem) -> Entity {
    let e = scene.create_game_object("Particles");
    scene.get_mut(e).unwrap().add(ps);
    e
}

pub(super) fn sys<'a>(scene: &'a Scene, e: Entity) -> &'a ParticleSystem {
    scene.get(e).unwrap().get::<ParticleSystem>().unwrap()
}
