use engine_core::{AssetRef, AssetKind};
use hecs::{Entity, World};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Transform {
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub scale: [f32; 3],
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            position: [0.0, 0.0, 0.0],
            rotation: [0.0, 0.0, 0.0],
            scale: [1.0, 1.0, 1.0],
        }
    }
}

impl Transform {
    pub fn new(position: [f32; 3]) -> Self {
        Self {
            position,
            ..Default::default()
        }
    }

    pub fn with_rotation(mut self, rotation: [f32; 3]) -> Self {
        self.rotation = rotation;
        self
    }

    pub fn with_scale(mut self, scale: [f32; 3]) -> Self {
        self.scale = scale;
        self
    }
}

#[derive(Clone, Debug)]
pub struct Parent(pub Entity);

#[derive(Clone, Debug)]
pub struct Children(pub Vec<Entity>);

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Name(pub String);

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Tag(pub String);

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MeshComponent {
    pub mesh_ref: Option<AssetRef>,
}

impl Default for MeshComponent {
    fn default() -> Self {
        Self { mesh_ref: None }
    }
}

impl MeshComponent {
    pub fn from_ref(name: impl Into<String>) -> Self {
        Self {
            mesh_ref: Some(AssetRef::new(name, AssetKind::Mesh)),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Camera {
    pub fov_y: f32,
    pub aspect: f32,
    pub near: f32,
    pub far: f32,
    pub is_active: bool,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            fov_y: std::f32::consts::FRAC_PI_4,
            aspect: 16.0 / 9.0,
            near: 0.1,
            far: 1000.0,
            is_active: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Light {
    pub kind: LightKind,
    pub color: [f32; 3],
    pub intensity: f32,
    pub range: f32,
    pub spot_angle: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LightKind {
    Directional,
    Point,
    Spot,
}

impl Default for Light {
    fn default() -> Self {
        Self {
            kind: LightKind::Directional,
            color: [1.0, 1.0, 1.0],
            intensity: 1.0,
            range: 20.0,
            spot_angle: std::f32::consts::FRAC_PI_6,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Velocity {
    pub linear: [f32; 3],
    pub angular: [f32; 3],
}

impl Default for Velocity {
    fn default() -> Self {
        Self {
            linear: [0.0, 0.0, 0.0],
            angular: [0.0, 0.0, 0.0],
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Visible(pub bool);

impl Default for Visible {
    fn default() -> Self {
        Self(true)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MaterialComponent {
    pub albedo: [f32; 4],
    pub roughness: f32,
    pub metallic: f32,
    pub emissive: [f32; 3],
    pub texture_ref: Option<AssetRef>,
}

impl Default for MaterialComponent {
    fn default() -> Self {
        Self {
            albedo: [0.8, 0.8, 0.8, 1.0],
            roughness: 0.7,
            metallic: 0.0,
            emissive: [0.0, 0.0, 0.0],
            texture_ref: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct ComputedWorldMatrix(pub [[f32; 4]; 4]);

pub struct Time {
    pub delta: f32,
    pub elapsed: f32,
    pub frame: u64,
}

impl Default for Time {
    fn default() -> Self {
        Self {
            delta: 0.0,
            elapsed: 0.0,
            frame: 0,
        }
    }
}

impl Time {
    pub fn update(&mut self, dt: Duration) {
        self.delta = dt.as_secs_f32();
        self.elapsed += self.delta;
        self.frame = self.frame.wrapping_add(1);
    }
}

pub struct SceneGraph {
    pub world: World,
    pub name_index: HashMap<String, Entity>,
    pub root_entities: Vec<Entity>,
}

impl Default for SceneGraph {
    fn default() -> Self {
        Self::new()
    }
}

impl SceneGraph {
    pub fn new() -> Self {
        Self {
            world: World::new(),
            name_index: HashMap::new(),
            root_entities: Vec::new(),
        }
    }

    pub fn spawn<B: hecs::DynamicBundle>(&mut self, bundle: B) -> Entity {
        let e = self.world.spawn(bundle);
        self.root_entities.push(e);
        e
    }

    pub fn spawn_named<B: hecs::DynamicBundle>(&mut self, name: impl Into<String>, bundle: B) -> Entity {
        let name_str = name.into();
        let e = self.world.spawn(bundle);
        self.world.insert_one(e, Name(name_str.clone())).ok();
        self.name_index.insert(name_str, e);
        self.root_entities.push(e);
        e
    }

    pub fn attach_child(&mut self, parent: Entity, child: Entity) {
        let children_added = if let Ok(mut p_children) = self.world.get::<&mut Children>(parent) {
            p_children.0.push(child);
            true
        } else {
            false
        };
        if !children_added {
            self.world.insert_one(parent, Children(vec![child])).ok();
        }
        self.world.insert_one(child, Parent(parent)).ok();
        if let Some(pos) = self.root_entities.iter().position(|&e| e == child) {
            self.root_entities.remove(pos);
        }
    }

    pub fn find_by_name(&self, name: &str) -> Option<Entity> {
        self.name_index.get(name).copied()
    }

    pub fn update_name_index(&mut self) {
        self.name_index.clear();
        let mut entries: Vec<(Entity, String)> = Vec::new();
        for (e, name) in self.world.query::<&Name>().iter() {
            entries.push((e, name.0.clone()));
        }
        for (e, n) in entries {
            self.name_index.insert(n, e);
        }
    }

    pub fn propagate_transforms(&mut self) {
        let mut root_trans: Vec<(Entity, [f32; 3], [f32; 3], [f32; 3])> = Vec::new();
        let mut all_roots: Vec<Entity> = Vec::new();
        for (e, transform) in self.world.query::<&Transform>().iter() {
            let is_root = self.world.get::<&Parent>(e).is_err();
            if is_root {
                root_trans.push((e, transform.position, transform.rotation, transform.scale));
                all_roots.push(e);
            }
        }
        for (e, pos, rot, scale) in root_trans {
            let m = engine_core::Mat4::trs(pos, rot, scale).m;
            self.world
                .insert_one(e, ComputedWorldMatrix(m))
                .ok();
            let maybe_children = self.world.get::<&Children>(e).ok().map(|c| c.0.clone());
            if let Some(children_copy) = maybe_children {
                for child in children_copy {
                    self.propagate_child_transform(child, m);
                }
            }
        }
    }

    fn propagate_child_transform(&mut self, entity: Entity, parent_matrix: [[f32; 4]; 4]) {
        let maybe_local = self.world.get::<&Transform>(entity).ok().map(|t| (t.position, t.rotation, t.scale));
        if let Some((pos, rot, scale)) = maybe_local {
            let local = engine_core::Mat4::trs(pos, rot, scale);
            let pm = engine_core::Mat4 { m: parent_matrix };
            let combined = (pm * local).m;
            self.world
                .insert_one(entity, ComputedWorldMatrix(combined))
                .ok();
            let maybe_children = self.world.get::<&Children>(entity).ok().map(|c| c.0.clone());
            if let Some(children_copy) = maybe_children {
                for child in children_copy {
                    self.propagate_child_transform(child, combined);
                }
            }
        }
    }
}

pub struct MovementSystem;

impl MovementSystem {
    pub fn run(world: &mut World, dt: f32) {
        let mut updates: Vec<(Entity, [f32; 3], [f32; 3])> = Vec::new();
        for (e, (vel, trans)) in world.query::<(&Velocity, &Transform)>().iter() {
            let new_pos = [
                trans.position[0] + vel.linear[0] * dt,
                trans.position[1] + vel.linear[1] * dt,
                trans.position[2] + vel.linear[2] * dt,
            ];
            let new_rot = [
                trans.rotation[0] + vel.angular[0] * dt,
                trans.rotation[1] + vel.angular[1] * dt,
                trans.rotation[2] + vel.angular[2] * dt,
            ];
            updates.push((e, new_pos, new_rot));
        }
        for (e, pos, rot) in updates {
            if let Ok(mut t) = world.get::<&mut Transform>(e) {
                t.position = pos;
                t.rotation = rot;
            }
        }
    }
}

pub struct VisibilityCullingSystem;

impl VisibilityCullingSystem {
    pub fn run(world: &World, camera_pos: [f32; 3], view_distance: f32) -> Vec<Entity> {
        let mut visible = Vec::new();
        let view_dist_sq = view_distance * view_distance;
        for (e, (trans, _, _)) in world.query::<(&Transform, &MeshComponent, &Visible)>().iter() {
            let dx = trans.position[0] - camera_pos[0];
            let dy = trans.position[1] - camera_pos[1];
            let dz = trans.position[2] - camera_pos[2];
            let dist_sq = dx * dx + dy * dy + dz * dz;
            if dist_sq <= view_dist_sq {
                visible.push(e);
            }
        }
        visible
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spawn_and_query_works() {
        let mut sg = SceneGraph::new();
        let e = sg.spawn((Transform::new([1.0, 2.0, 3.0]), Visible::default()));
        let (pos,) = sg.world.query_one::<&Transform>(e).unwrap().get();
        assert_eq!(pos.position[0], 1.0);
        assert_eq!(pos.position[1], 2.0);
        assert_eq!(pos.position[2], 3.0);
    }

    #[test]
    fn parent_child_transform_propagates() {
        let mut sg = SceneGraph::new();
        let parent = sg.spawn((Transform::new([5.0, 0.0, 0.0]),));
        let child = sg.spawn((Transform::new([1.0, 0.0, 0.0]),));
        sg.attach_child(parent, child);
        sg.propagate_transforms();
        let (cm,) = sg
            .world
            .query_one::<&ComputedWorldMatrix>(child)
            .unwrap()
            .get();
        assert!((cm.0[0][3] - 6.0).abs() < 1e-5);
        assert!((cm.0[1][3] - 0.0).abs() < 1e-5);
        assert!((cm.0[2][3] - 0.0).abs() < 1e-5);
    }

    #[test]
    fn name_index_works() {
        let mut sg = SceneGraph::new();
        let e = sg.spawn_named("player", (Transform::default(),));
        assert_eq!(sg.find_by_name("player"), Some(e));
        assert_eq!(sg.find_by_name("missing"), None);
    }

    #[test]
    fn movement_system_updates_transform() {
        let mut world = World::new();
        let e = world.spawn((
            Transform::new([0.0, 0.0, 0.0]),
            Velocity {
                linear: [2.0, 3.0, 4.0],
                angular: [0.1, 0.2, 0.3],
            },
        ));
        MovementSystem::run(&mut world, 0.5);
        let (t, v) = world.query_one::<(&Transform, &Velocity)>(e).unwrap().get();
        assert!((t.position[0] - 1.0).abs() < 1e-5);
        assert!((t.position[1] - 1.5).abs() < 1e-5);
        assert!((t.position[2] - 2.0).abs() < 1e-5);
    }

    #[test]
    fn visibility_culling_works() {
        let mut world = World::new();
        let e1 = world.spawn((Transform::new([0.0, 0.0, 0.0]), MeshComponent::default(), Visible(true)));
        let _e2 = world.spawn((Transform::new([100.0, 0.0, 0.0]), MeshComponent::default(), Visible(true)));
        let result = VisibilityCullingSystem::run(&world, [0.0, 0.0, 0.0], 50.0);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0], e1);
    }
}
