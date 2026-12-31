//! Skeletal and node animation from glTF files.
//!
//! A [`GltfRig`] keeps the parts of a model in the order
//! [`GltfScene::textured_parts`] returns them, so its posed vertices pair up
//! with the materials and textures loaded there.

use std::collections::HashSet;

use glam::{Mat4, Quat, Vec2, Vec3, Vec4};
use gltf::animation::{util::ReadOutputs, Interpolation};

use crate::gltf::{flat_normals, GltfBuffers, GltfError};
use crate::mesh3d::MeshVertex;

#[derive(Debug, Clone, Copy)]
struct Local {
    translation: Vec3,
    rotation: Quat,
    scale: Vec3,
}

impl Local {
    fn matrix(self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
    }
    fn blend(self, other: Self, t: f32) -> Self {
        Self {
            translation: self.translation.lerp(other.translation, t),
            rotation: self.rotation.slerp(other.rotation, t),
            scale: self.scale.lerp(other.scale, t),
        }
    }
}

struct Node {
    parent: Option<usize>,
    rest: Local,
}

struct Skin {
    joints: Vec<(usize, Mat4)>,
}

struct Part {
    node: usize,
    skin: Option<usize>,
    positions: Vec<Vec3>,
    normals: Vec<Vec3>,
    uvs: Vec<Vec2>,
    joints: Vec<[u16; 4]>,
    weights: Vec<Vec4>,
}

#[derive(Clone, Copy)]
enum Path {
    Translation,
    Rotation,
    Scale,
}

struct Channel {
    node: usize,
    path: Path,
    times: Vec<f32>,
    values: Vec<Vec4>,
    interpolation: Interpolation,
}

/// One named animation of a model.
pub struct GltfClip {
    pub name: String,
    pub seconds: f32,
    channels: Vec<Channel>,
}

/// A moment in a clip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipTime {
    pub clip: usize,
    pub seconds: f32,
}

pub struct GltfRig {
    nodes: Vec<Node>,
    /// Nodes with parents before children.
    order: Vec<usize>,
    skins: Vec<Skin>,
    parts: Vec<Part>,
    pub clips: Vec<GltfClip>,
}

impl Channel {
    fn sample(&self, seconds: f32) -> Vec4 {
        let cubic = self.interpolation == Interpolation::CubicSpline;
        // Cubic keys store an in-tangent, the value, and an out-tangent.
        let value = |key: usize| self.values[if cubic { key * 3 + 1 } else { key }];
        let after = self.times.partition_point(|&time| time <= seconds);
        if after == 0 {
            return value(0);
        }
        if after == self.times.len() {
            return value(after - 1);
        }
        let (from, to) = (after - 1, after);
        let span = (self.times[to] - self.times[from]).max(1e-6);
        let t = (seconds - self.times[from]) / span;
        let (a, b) = (value(from), value(to));
        match self.interpolation {
            Interpolation::Step => a,
            Interpolation::Linear if matches!(self.path, Path::Rotation) => {
                Quat::from_vec4(a).slerp(Quat::from_vec4(b), t).into()
            }
            Interpolation::Linear => a.lerp(b, t),
            Interpolation::CubicSpline => {
                let (out, into) = (self.values[from * 3 + 2], self.values[to * 3]);
                let (t2, t3) = (t * t, t * t * t);
                a * (2.0 * t3 - 3.0 * t2 + 1.0)
                    + out * span * (t3 - 2.0 * t2 + t)
                    + b * (3.0 * t2 - 2.0 * t3)
                    + into * span * (t3 - t2)
            }
        }
    }
}

impl GltfRig {
    /// Reads the skeleton and clips, or `None` for a model that never moves.
    pub fn from_bytes(bytes: &[u8]) -> Result<Option<Self>, GltfError> {
        let buffers = GltfBuffers::parse(bytes)?;
        let document = &buffers.document;
        if document.animations().next().is_none() && document.skins().next().is_none() {
            return Ok(None);
        }
        let get = |buffer: gltf::Buffer<'_>| buffers.get(&buffer);
        let mut nodes: Vec<Node> = document
            .nodes()
            .map(|node| {
                let (translation, rotation, scale) = node.transform().decomposed();
                Node {
                    parent: None,
                    rest: Local {
                        translation: translation.into(),
                        rotation: Quat::from_array(rotation).normalize(),
                        scale: scale.into(),
                    },
                }
            })
            .collect();
        for node in document.nodes() {
            for child in node.children() {
                nodes[child.index()].parent = Some(node.index());
            }
        }
        // The same walk as the static loader, so parts line up.
        let scene = document
            .default_scene()
            .or_else(|| document.scenes().next())
            .ok_or(GltfError::MissingData("scene"))?;
        let mut stack: Vec<_> = scene.nodes().collect();
        let mut visited = HashSet::new();
        let mut order = Vec::new();
        let mut parts = Vec::new();
        while let Some(node) = stack.pop() {
            if !visited.insert(node.index()) {
                continue;
            }
            order.push(node.index());
            for primitive in node.mesh().iter().flat_map(|mesh| mesh.primitives()) {
                let reader = primitive.reader(get);
                let positions: Vec<Vec3> = reader
                    .read_positions()
                    .ok_or(GltfError::MissingData("POSITION accessor"))?
                    .map(Vec3::from)
                    .collect();
                let count = positions.len();
                let normals: Vec<Vec3> = match reader.read_normals() {
                    Some(normals) => normals.map(Vec3::from).collect(),
                    None => {
                        let indices: Vec<u32> = match reader.read_indices() {
                            Some(indices) => indices.into_u32().collect(),
                            None => (0..count as u32).collect(),
                        };
                        if indices.iter().any(|&index| index as usize >= count) {
                            return Err(GltfError::MissingData("valid indices"));
                        }
                        flat_normals(&positions, &indices)
                    }
                };
                let uvs = match reader.read_tex_coords(0) {
                    Some(uvs) => uvs.into_f32().map(Vec2::from).collect(),
                    None => vec![Vec2::ZERO; count],
                };
                let joints: Vec<_> = reader
                    .read_joints(0)
                    .map(|joints| joints.into_u16().collect())
                    .unwrap_or_default();
                let weights: Vec<_> = reader
                    .read_weights(0)
                    .map(|weights| {
                        weights
                            .into_f32()
                            .map(|weight| {
                                let weight = Vec4::from(weight).max(Vec4::ZERO);
                                weight / weight.element_sum().max(1e-6)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let skin = node.skin().map(|skin| skin.index());
                let skinned = skin.is_some();
                if normals.len() != count
                    || uvs.len() != count
                    || (skinned && (joints.len() != count || weights.len() != count))
                {
                    return Err(GltfError::MissingData("consistent vertex attributes"));
                }
                parts.push(Part {
                    node: node.index(),
                    skin,
                    positions,
                    normals,
                    uvs,
                    joints,
                    weights,
                });
            }
            stack.extend(node.children());
        }
        let mut skins = Vec::new();
        for skin in document.skins() {
            let inverse: Vec<Mat4> = skin
                .reader(get)
                .read_inverse_bind_matrices()
                .map(|matrices| matrices.map(|m| Mat4::from_cols_array_2d(&m)).collect())
                .unwrap_or_default();
            let joints: Vec<_> = skin
                .joints()
                .enumerate()
                .map(|(at, joint)| {
                    let bind = inverse.get(at).copied().unwrap_or(Mat4::IDENTITY);
                    (joint.index(), bind)
                })
                .collect();
            skins.push(Skin { joints });
        }
        for part in &parts {
            let count = part
                .skin
                .map_or(usize::MAX, |skin| skins[skin].joints.len());
            if part
                .joints
                .iter()
                .flatten()
                .any(|&j| usize::from(j) >= count)
            {
                return Err(GltfError::MissingData("skin joint"));
            }
        }
        let mut clips = Vec::new();
        for (at, animation) in document.animations().enumerate() {
            let mut channels = Vec::new();
            for channel in animation.channels() {
                let reader = channel.reader(get);
                let (Some(times), Some(outputs)) = (reader.read_inputs(), reader.read_outputs())
                else {
                    return Err(GltfError::MissingData("animation keys"));
                };
                let times: Vec<f32> = times.collect();
                let (path, values): (_, Vec<Vec4>) = match outputs {
                    ReadOutputs::Translations(values) => (
                        Path::Translation,
                        values.map(|v| Vec3::from(v).extend(0.0)).collect(),
                    ),
                    ReadOutputs::Rotations(values) => {
                        (Path::Rotation, values.into_f32().map(Vec4::from).collect())
                    }
                    ReadOutputs::Scales(values) => (
                        Path::Scale,
                        values.map(|v| Vec3::from(v).extend(0.0)).collect(),
                    ),
                    ReadOutputs::MorphTargetWeights(_) => continue,
                };
                let interpolation = channel.sampler().interpolation();
                let keys = if interpolation == Interpolation::CubicSpline {
                    3
                } else {
                    1
                };
                if times.is_empty()
                    || values.len() != times.len() * keys
                    || values.iter().any(|value| !value.is_finite())
                    || times.windows(2).any(|pair| pair[0] >= pair[1])
                {
                    return Err(GltfError::MissingData("valid animation keys"));
                }
                channels.push(Channel {
                    node: channel.target().node().index(),
                    path,
                    times,
                    values,
                    interpolation,
                });
            }
            let seconds = channels
                .iter()
                .filter_map(|channel| channel.times.last().copied())
                .fold(0.0, f32::max);
            clips.push(GltfClip {
                name: animation
                    .name()
                    .map_or_else(|| format!("Clip {}", at + 1), str::to_owned),
                seconds,
                channels,
            });
        }
        Ok(Some(Self {
            nodes,
            order,
            skins,
            parts,
            clips,
        }))
    }

    /// First clip whose name contains one of `words`, ignoring case. Earlier
    /// words win.
    pub fn find(&self, words: &[&str]) -> Option<usize> {
        words.iter().find_map(|word| {
            self.clips
                .iter()
                .position(|clip| clip.name.to_lowercase().contains(&word.to_lowercase()))
        })
    }

    fn locals(&self, at: ClipTime) -> Vec<Local> {
        let mut locals: Vec<Local> = self.nodes.iter().map(|node| node.rest).collect();
        for channel in self
            .clips
            .get(at.clip)
            .iter()
            .flat_map(|clip| &clip.channels)
        {
            let value = channel.sample(at.seconds);
            let local = &mut locals[channel.node];
            match channel.path {
                Path::Translation => local.translation = value.truncate(),
                Path::Rotation => local.rotation = Quat::from_vec4(value).normalize(),
                Path::Scale => local.scale = value.truncate(),
            }
        }
        locals
    }

    /// World matrix of every node. `from` fades into `to` as `blend` goes to
    /// one. Without a clip the model rests in its original pose.
    pub fn pose(&self, from: Option<ClipTime>, to: Option<ClipTime>, blend: f32) -> Vec<Mat4> {
        let rest = || self.nodes.iter().map(|node| node.rest).collect();
        let mut locals: Vec<Local> = to.map_or_else(rest, |to| self.locals(to));
        if let Some(from) = from.filter(|_| blend < 1.0) {
            for (local, before) in locals.iter_mut().zip(self.locals(from)) {
                *local = before.blend(*local, blend.max(0.0));
            }
        }
        let mut world = vec![Mat4::IDENTITY; self.nodes.len()];
        for &node in &self.order {
            let parent = self.nodes[node]
                .parent
                .map_or(Mat4::IDENTITY, |at| world[at]);
            world[node] = parent * locals[node].matrix();
        }
        world
    }

    pub fn part_count(&self) -> usize {
        self.parts.len()
    }

    /// Vertices of one part in the given pose.
    pub fn vertices(&self, part: usize, pose: &[Mat4], out: &mut Vec<MeshVertex>) {
        let part = &self.parts[part];
        out.clear();
        out.reserve(part.positions.len());
        let place = |matrix: &Mat4, at: usize| MeshVertex {
            position: matrix.transform_point3(part.positions[at]),
            normal: matrix
                .transform_vector3(part.normals[at])
                .normalize_or_zero(),
            uv: part.uvs[at],
        };
        let Some(skin) = part.skin.map(|skin| &self.skins[skin]) else {
            let matrix = &pose[part.node];
            out.extend((0..part.positions.len()).map(|at| place(matrix, at)));
            return;
        };
        let joints: Vec<Mat4> = skin
            .joints
            .iter()
            .map(|(node, inverse)| pose[*node] * *inverse)
            .collect();
        out.extend((0..part.positions.len()).map(|at| {
            let weights = part.weights[at].to_array();
            let mut matrix = Mat4::ZERO;
            for (joint, weight) in part.joints[at].iter().zip(weights) {
                if weight > 0.0 {
                    matrix += joints[usize::from(*joint)] * weight;
                }
            }
            place(&matrix, at)
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A strip of two joints: vertices at x = 0 follow the root, those at
    /// x = 2 follow the tip, which turns a quarter around Z in one second.
    fn bending() -> Vec<u8> {
        let mut bin: Vec<u8> = Vec::new();
        let mut floats = |values: &[f32]| values.iter().for_each(|v| bin.extend(v.to_le_bytes()));
        floats(&[0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
        floats(&[1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);
        let identity = Mat4::IDENTITY.to_cols_array();
        floats(&identity);
        floats(&Mat4::from_translation(Vec3::NEG_X).to_cols_array());
        floats(&[0.0, 1.0]);
        let turned = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2).to_array();
        floats(&[0.0, 0.0, 0.0, 1.0]);
        floats(&turned);
        for joint in [0_u8, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0] {
            bin.push(joint);
        }
        let uri = format!("data:application/octet-stream;base64,{}", encode(&bin));
        format!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0,1]}}],
            "nodes":[{{"mesh":0,"skin":0}},{{"name":"Root","children":[2]}},{{"name":"Tip","translation":[1,0,0]}}],
            "skins":[{{"joints":[1,2],"inverseBindMatrices":2}}],
            "meshes":[{{"primitives":[{{"attributes":{{"POSITION":0,"WEIGHTS_0":1,"JOINTS_0":5}}}}]}}],
            "animations":[{{"name":"Bend","channels":[{{"sampler":0,"target":{{"node":2,"path":"rotation"}}}}],
              "samplers":[{{"input":3,"output":4}}]}}],
            "buffers":[{{"byteLength":{},"uri":"{uri}"}}],
            "bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":36}},{{"buffer":0,"byteOffset":36,"byteLength":48}},
              {{"buffer":0,"byteOffset":84,"byteLength":128}},{{"buffer":0,"byteOffset":212,"byteLength":8}},
              {{"buffer":0,"byteOffset":220,"byteLength":32}},{{"buffer":0,"byteOffset":252,"byteLength":12}}],
            "accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[2,1,0]}},
              {{"bufferView":1,"componentType":5126,"count":3,"type":"VEC4"}},
              {{"bufferView":2,"componentType":5126,"count":2,"type":"MAT4"}},
              {{"bufferView":3,"componentType":5126,"count":2,"type":"SCALAR","min":[0],"max":[1]}},
              {{"bufferView":4,"componentType":5126,"count":2,"type":"VEC4"}},
              {{"bufferView":5,"componentType":5121,"count":3,"type":"VEC4"}}]}}"#,
            bin.len()
        )
        .into_bytes()
    }

    fn encode(bytes: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        bytes
            .chunks(3)
            .flat_map(|chunk| {
                let word = (0..3).fold(0_u32, |word, at| {
                    word << 8 | u32::from(chunk.get(at).copied().unwrap_or(0))
                });
                (0..4).map(move |at| {
                    if at > chunk.len() {
                        '='
                    } else {
                        char::from(TABLE[(word >> (18 - at * 6) & 63) as usize])
                    }
                })
            })
            .collect()
    }

    #[test]
    fn skinned_vertices_follow_their_joints_and_clips_blend() {
        let rig = GltfRig::from_bytes(&bending()).unwrap().unwrap();
        assert_eq!((rig.clips.len(), rig.clips[0].seconds), (1, 1.0));
        assert_eq!(rig.find(&["walk", "BEND"]), Some(0));
        let mut vertices = Vec::new();
        let mut tip = |from, to, blend| {
            rig.vertices(0, &rig.pose(from, to, blend), &mut vertices);
            assert!(vertices[0].position.length() < 1e-5, "the root stays put");
            vertices[1].position
        };
        let at = |seconds| Some(ClipTime { clip: 0, seconds });
        assert!(tip(None, None, 1.0).distance(Vec3::X * 2.0) < 1e-5);
        assert!(tip(None, at(1.0), 1.0).distance(Vec3::new(1.0, 1.0, 0.0)) < 1e-4);
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let halfway = Vec3::new(1.0 + half, half, 0.0);
        assert!(tip(None, at(0.5), 1.0).distance(halfway) < 1e-4);
        assert!(tip(at(0.0), at(1.0), 0.5).distance(halfway) < 1e-4);
        assert!(tip(None, at(9.0), 1.0).distance(Vec3::new(1.0, 1.0, 0.0)) < 1e-4);
    }
}
