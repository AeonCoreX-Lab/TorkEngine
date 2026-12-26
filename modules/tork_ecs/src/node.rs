//! TorkEcsNode: bridge between the ECS world and the scene tree.
//! Owns a TorkWorld and runs its "update" schedule every frame.
//! Rendering nodes read component data from here; simulation systems
//! never touch the scene tree directly.

use crate::world::TorkWorld;
use godot::prelude::*;

#[derive(GodotClass)]
#[class(base=Node)]
pub struct TorkEcsNode {
    world: Gd<TorkWorld>,
    running: bool,
    base: Base<Node>,
}

#[godot_api]
impl INode for TorkEcsNode {
    fn init(base: Base<Node>) -> Self {
        Self {
            world: TorkWorld::new_gd(),
            running: true,
            base,
        }
    }

    fn process(&mut self, delta: f64) {
        if self.running {
            self.world
                .bind_mut()
                .run_schedule(StringName::from("update"), delta);
        }
    }
}

#[godot_api]
impl TorkEcsNode {
    #[func]
    fn world(&self) -> Gd<TorkWorld> {
        self.world.clone()
    }

    #[func]
    fn set_running(&mut self, running: bool) {
        self.running = running;
    }

    #[func]
    fn spawn(&mut self, components: VarDictionary) -> i64 {
        self.world.bind().spawn(components)
    }

    #[func]
    fn despawn(&mut self, handle: i64) -> bool {
        self.world.bind().despawn(handle)
    }
}
