use engine_ecs::{Transform, Velocity};
use hecs::{Entity, World};
use rapier3d::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum RigidBodyKind {
    Dynamic,
    Fixed,
    KinematicPositionBased,
    KinematicVelocityBased,
}

impl Default for RigidBodyKind {
    fn default() -> Self {
        RigidBodyKind::Dynamic
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct RigidBodyComponent {
    pub kind: RigidBodyKind,
    pub mass: f32,
    pub restitution: f32,
    pub friction: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
    pub can_sleep: bool,
    pub ccd_enabled: bool,
}

impl Default for RigidBodyComponent {
    fn default() -> Self {
        Self {
            kind: RigidBodyKind::Dynamic,
            mass: 1.0,
            restitution: 0.5,
            friction: 0.5,
            linear_damping: 0.5,
            angular_damping: 0.5,
            can_sleep: true,
            ccd_enabled: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum ColliderShape {
    Cuboid { half_x: f32, half_y: f32, half_z: f32 },
    Ball { radius: f32 },
    Capsule { half_height: f32, radius: f32 },
    Cylinder { half_height: f32, radius: f32 },
    Cone { half_height: f32, radius: f32 },
}

impl ColliderShape {
    pub fn cube(half_extent: f32) -> Self {
        ColliderShape::Cuboid {
            half_x: half_extent,
            half_y: half_extent,
            half_z: half_extent,
        }
    }

    pub fn box_from_scale(scale: [f32; 3]) -> Self {
        ColliderShape::Cuboid {
            half_x: scale[0] * 0.5,
            half_y: scale[1] * 0.5,
            half_z: scale[2] * 0.5,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct ColliderComponent {
    pub shape: ColliderShape,
    pub density: f32,
    pub is_sensor: bool,
    pub collision_groups: u32,
    pub solver_groups: u32,
}

impl Default for ColliderComponent {
    fn default() -> Self {
        Self {
            shape: ColliderShape::Ball { radius: 0.5 },
            density: 1.0,
            is_sensor: false,
            collision_groups: 0xFFFF_FFFF,
            solver_groups: 0xFFFF_FFFF,
        }
    }
}

pub struct PhysicsWorld {
    pub physics_pipeline: PhysicsPipeline,
    pub integration_parameters: IntegrationParameters,
    pub island_manager: IslandManager,
    pub broad_phase: BroadPhase,
    pub narrow_phase: NarrowPhase,
    pub bodies: RigidBodySet,
    pub colliders: ColliderSet,
    pub joints: ImpulseJointSet,
    pub multibody_joints: MultibodyJointSet,
    pub ccd_solver: CCDSolver,
    pub query_pipeline: QueryPipeline,
    pub entity_to_body: HashMap<Entity, RigidBodyHandle>,
    pub body_to_entity: HashMap<RigidBodyHandle, Entity>,
    pub entity_to_collider: HashMap<Entity, ColliderHandle>,
    pub gravity: [f32; 3],
    pub event_handler: (),
}

impl Default for PhysicsWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl PhysicsWorld {
    pub fn new() -> Self {
        let mut integration_parameters = IntegrationParameters::default();
        integration_parameters.dt = 1.0 / 60.0;
        Self {
            physics_pipeline: PhysicsPipeline::new(),
            integration_parameters,
            island_manager: IslandManager::new(),
            broad_phase: BroadPhase::new(),
            narrow_phase: NarrowPhase::new(),
            bodies: RigidBodySet::new(),
            colliders: ColliderSet::new(),
            joints: ImpulseJointSet::new(),
            multibody_joints: MultibodyJointSet::new(),
            ccd_solver: CCDSolver::new(),
            query_pipeline: QueryPipeline::new(),
            entity_to_body: HashMap::new(),
            body_to_entity: HashMap::new(),
            entity_to_collider: HashMap::new(),
            gravity: [0.0, -9.81, 0.0],
            event_handler: (),
        }
    }

    pub fn with_gravity(mut self, gravity: [f32; 3]) -> Self {
        self.gravity = gravity;
        self
    }

    pub fn set_gravity(&mut self, gravity: [f32; 3]) {
        self.gravity = gravity;
    }

    pub fn step(&mut self, dt: f32) {
        self.integration_parameters.dt = dt;
        let gravity = vector![self.gravity[0], self.gravity[1], self.gravity[2]];
        let hooks = &();
        let events = &self.event_handler;
        self.physics_pipeline.step(
            &gravity,
            &self.integration_parameters,
            &mut self.island_manager,
            &mut self.broad_phase,
            &mut self.narrow_phase,
            &mut self.bodies,
            &mut self.colliders,
            &mut self.joints,
            &mut self.multibody_joints,
            &mut self.ccd_solver,
            hooks,
            events,
        );
        self.query_pipeline.update(&self.bodies, &self.colliders);
    }

    pub fn register_entity_body(&mut self, entity: Entity, handle: RigidBodyHandle) {
        self.entity_to_body.insert(entity, handle);
        self.body_to_entity.insert(handle, entity);
    }

    pub fn register_entity_collider(&mut self, entity: Entity, handle: ColliderHandle) {
        self.entity_to_collider.insert(entity, handle);
    }

    pub fn get_body_for_entity(&self, entity: Entity) -> Option<RigidBodyHandle> {
        self.entity_to_body.get(&entity).copied()
    }

    pub fn get_entity_for_body(&self, handle: RigidBodyHandle) -> Option<Entity> {
        self.body_to_entity.get(&handle).copied()
    }
}

fn make_rapier_shape(shape: ColliderShape) -> SharedShape {
    match shape {
        ColliderShape::Cuboid { half_x, half_y, half_z } => {
            SharedShape::cuboid(half_x, half_y, half_z)
        }
        ColliderShape::Ball { radius } => SharedShape::ball(radius),
        ColliderShape::Capsule { half_height, radius } => {
            SharedShape::capsule_y(half_height, radius)
        }
        ColliderShape::Cylinder { half_height, radius } => {
            SharedShape::cylinder(half_height, radius)
        }
        ColliderShape::Cone { half_height, radius } => {
            SharedShape::cone(half_height, radius)
        }
    }
}

pub struct PhysicsSyncSystem;

impl PhysicsSyncSystem {
    pub fn spawn_bodies_from_components(world: &mut World, physics: &mut PhysicsWorld) {
        let mut to_register: Vec<(Entity, RigidBodyHandle, Option<ColliderHandle>)> = Vec::new();
        let mut query_iter = world
            .query::<(&RigidBodyComponent, &ColliderComponent, &Transform)>()
            .iter();
        let mut entities_data: Vec<(Entity, RigidBodyComponent, ColliderComponent, Transform)> = Vec::new();
        for (e, (rb, col, trans)) in query_iter {
            if !physics.entity_to_body.contains_key(&e) {
                entities_data.push((e, *rb, *col, *trans));
            }
        }
        for (e, rb, col, trans) in entities_data {
            let mut rb_builder = match rb.kind {
                RigidBodyKind::Dynamic => RigidBodyBuilder::dynamic(),
                RigidBodyKind::Fixed => RigidBodyBuilder::fixed(),
                RigidBodyKind::KinematicPositionBased => RigidBodyBuilder::kinematic_position_based(),
                RigidBodyKind::KinematicVelocityBased => RigidBodyBuilder::kinematic_velocity_based(),
            };
            rb_builder = rb_builder
                .translation(vector![trans.position[0], trans.position[1], trans.position[2]])
                .rotation(vector![trans.rotation[0], trans.rotation[1], trans.rotation[2]])
                .linear_damping(rb.linear_damping)
                .angular_damping(rb.angular_damping)
                .can_sleep(rb.can_sleep);
            if rb.ccd_enabled {
                rb_builder = rb_builder.ccd_enabled(true);
            }
            let rb_handle = physics.bodies.insert(rb_builder);

            let col_builder = ColliderBuilder::new(make_rapier_shape(col.shape))
                .density(col.density)
                .friction(rb.friction)
                .restitution(rb.restitution)
                .sensor(col.is_sensor);
            let col_handle = physics
                .colliders
                .insert_with_parent(col_builder, rb_handle, &mut physics.bodies);

            to_register.push((e, rb_handle, Some(col_handle)));
        }
        for (e, rb_handle, col_handle) in to_register {
            physics.register_entity_body(e, rb_handle);
            if let Some(ch) = col_handle {
                physics.register_entity_collider(e, ch);
            }
        }
    }

    pub fn write_back_transforms(world: &mut World, physics: &PhysicsWorld) {
        let mut updates: Vec<(Entity, [f32; 3], [f32; 3])> = Vec::new();
        let mut vel_updates: Vec<(Entity, [f32; 3], [f32; 3])> = Vec::new();
        let mut query_iter = world.query::<&RigidBodyComponent>().iter();
        let mut entity_list: Vec<Entity> = Vec::new();
        for (e, _) in query_iter {
            entity_list.push(e);
        }
        for e in entity_list {
            if let Some(rb_h) = physics.get_body_for_entity(e) {
                if let Some(rb) = physics.bodies.get(rb_h) {
                    let trans = rb.translation();
                    let rot = rb.rotation();
                    let (x, y, z) = rot.euler_angles();
                    let vel = rb.linvel();
                    let avel = rb.angvel();
                    updates.push((
                        e,
                        [trans.x, trans.y, trans.z],
                        [x, y, z],
                    ));
                    vel_updates.push((
                        e,
                        [vel.x, vel.y, vel.z],
                        [avel.x, avel.y, avel.z],
                    ));
                }
            }
        }
        for (e, pos, rot) in updates {
            if let Ok(mut t) = world.get::<&mut Transform>(e) {
                t.position = pos;
                t.rotation = rot;
            }
        }
        for (e, lin, ang) in vel_updates {
            if let Ok(mut v) = world.get::<&mut Velocity>(e) {
                v.linear = lin;
                v.angular = ang;
            }
        }
    }

    pub fn apply_user_velocities(world: &World, physics: &mut PhysicsWorld) {
        let mut entries: Vec<(Entity, [f32; 3], [f32; 3])> = Vec::new();
        for (e, (_, vel)) in world.query::<(&RigidBodyComponent, &Velocity)>().iter() {
            entries.push((e, vel.linear, vel.angular));
        }
        for (e, lin, ang) in entries {
            if let Some(rb_h) = physics.get_body_for_entity(e) {
                if let Some(rb) = physics.bodies.get_mut(rb_h) {
                    rb.set_linvel(
                        vector![lin[0], lin[1], lin[2]],
                        true,
                    );
                    rb.set_angvel(
                        vector![ang[0], ang[1], ang[2]],
                        true,
                    );
                }
            }
        }
    }

    pub fn step_full(world: &mut World, physics: &mut PhysicsWorld, dt: f32) {
        Self::spawn_bodies_from_components(world, physics);
        Self::apply_user_velocities(world, physics);
        physics.step(dt);
        Self::write_back_transforms(world, physics);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gravity_pulls_object_down() {
        let mut world = World::new();
        let mut physics = PhysicsWorld::new();
        let rb = RigidBodyComponent {
            kind: RigidBodyKind::Dynamic,
            mass: 1.0,
            ..Default::default()
        };
        let col = ColliderComponent {
            shape: ColliderShape::Ball { radius: 0.5 },
            ..Default::default()
        };
        let entity = world.spawn((
            rb,
            col,
            Transform::new([0.0, 10.0, 0.0]),
            Velocity::default(),
        ));
        PhysicsSyncSystem::spawn_bodies_from_components(&mut world, &mut physics);
        physics.step(0.1);
        PhysicsSyncSystem::write_back_transforms(&mut world, &physics);
        let (t,) = world.query_one::<&Transform>(entity).unwrap().get();
        assert!(t.position[1] < 10.0, "Object should fall under gravity, got y={}", t.position[1]);
    }

    #[test]
    fn static_body_does_not_move() {
        let mut world = World::new();
        let mut physics = PhysicsWorld::new();
        let rb = RigidBodyComponent {
            kind: RigidBodyKind::Fixed,
            ..Default::default()
        };
        let col = ColliderComponent {
            shape: ColliderShape::cube(1.0),
            ..Default::default()
        };
        let entity = world.spawn((
            rb,
            col,
            Transform::new([0.0, 0.0, 0.0]),
        ));
        PhysicsSyncSystem::spawn_bodies_from_components(&mut world, &mut physics);
        for _ in 0..10 {
            physics.step(0.016);
        }
        PhysicsSyncSystem::write_back_transforms(&mut world, &physics);
        let (t,) = world.query_one::<&Transform>(entity).unwrap().get();
        assert!((t.position[0]).abs() < 1e-5);
        assert!((t.position[1]).abs() < 1e-5);
    }
}
