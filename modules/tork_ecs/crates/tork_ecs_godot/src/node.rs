//! TorkEcsNode: bridge between the ECS world and the scene tree.

use crate::world::TorkWorld;
use godot::prelude::*;

#[derive(GodotClass)]
#[class(base=Node)]
pub struct TorkEcsNode {
    world: Gd<TorkWorld>,
    running: bool,
    #[allow(dead_code)]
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
                .bind()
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
    fn spawn(&self, components: VarDictionary) -> i64 {
        self.world.bind().spawn(components)
    }

    #[func]
    fn despawn(&self, handle: i64) -> bool {
        self.world.bind().despawn(handle)
    }
}
