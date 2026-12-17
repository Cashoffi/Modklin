use crate::recipes::valid_id;
use image::{Rgba, RgbaImage};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Cursor;

pub const SIZE: u32 = 64;
const MAX_PARENTS: usize = 32;
const MAX_ELEMENTS: usize = 128;
const MAX_TEXTURES: usize = 32;
const JSON_LIMIT: u64 = 128 * 1024;
const PNG_LIMIT: u64 = 1024 * 1024;
type Vec3 = [f32; 3];
type ReadAsset<'a> = dyn FnMut(&str, &str, u64) -> Option<Vec<u8>> + 'a;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct Resource {
    namespace: String,
    path: String,
}

impl Resource {
    fn parse(value: &str, default: &str) -> Option<Self> {
        let (namespace, path) = value.split_once(':').unwrap_or((default, value));
        if path.len() > 300 || !valid_id(&format!("{namespace}:{path}")) {
            return None;
        }
        Some(Self {
            namespace: namespace.into(),
            path: path.into(),
        })
    }

    fn read_json(&self, read: &mut ReadAsset<'_>, folder: &str) -> Option<Vec<u8>> {
        let path = format!("assets/{}/{folder}/{}.json", self.namespace, self.path);
        read(&self.namespace, &path, JSON_LIMIT)
    }
}

#[derive(Deserialize)]
struct ModelFile {
    parent: Option<String>,
    #[serde(default)]
    textures: BTreeMap<String, String>,
    elements: Option<Vec<Element>>,
    #[serde(default)]
    display: Display,
}

#[derive(Default, Deserialize)]
struct Display {
    gui: Option<Transform>,
}

#[derive(Deserialize)]
struct Transform {
    #[serde(default)]
    rotation: Vec3,
    #[serde(default)]
    translation: Vec3,
    #[serde(default = "unit_scale")]
    scale: Vec3,
}

fn unit_scale() -> Vec3 {
    [1.; 3]
}

impl Transform {
    fn block_gui() -> Self {
        Self {
            rotation: [30., 225., 0.],
            translation: [0.; 3],
            scale: [0.625; 3],
        }
    }
}

#[derive(Deserialize)]
struct Element {
    from: Vec3,
    to: Vec3,
    rotation: Option<ElementRotation>,
    #[serde(default = "shade_by_default")]
    shade: bool,
    faces: BTreeMap<Direction, Face>,
}

fn shade_by_default() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Axis {
    X,
    Y,
    Z,
}

#[derive(Deserialize)]
struct ElementRotation {
    origin: Vec3,
    axis: Axis,
    angle: f32,
    #[serde(default)]
    rescale: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Direction {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

#[derive(Deserialize)]
struct Face {
    texture: String,
    uv: Option<[f32; 4]>,
    #[serde(default)]
    rotation: u16,
    tintindex: Option<i32>,
}

struct Model {
    textures: BTreeMap<String, (String, String)>,
    elements: Vec<Element>,
    gui: Option<Transform>,
    namespace: String,
    generated: bool,
}

fn from_json<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    serde_json::from_slice(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes)).ok()
}

fn modern_model(value: &Value) -> Option<&str> {
    if let Some(model) = value.as_str() {
        return Some(model);
    }
    value
        .get("model")
        .and_then(modern_model)
        .or_else(|| value.get("fallback").and_then(modern_model))
        .or_else(|| value.get("on_false").and_then(modern_model))
        .or_else(|| value.get("base").and_then(Value::as_str))
}

fn blockstate_model(state: &Value) -> Option<&str> {
    fn model(value: &Value) -> Option<&str> {
        value
            .get("model")
            .and_then(Value::as_str)
            .or_else(|| value.as_array()?.iter().find_map(model))
    }
    state
        .get("variants")
        .and_then(Value::as_object)
        .and_then(|variants| {
            variants
                .get("")
                .and_then(model)
                .or_else(|| variants.values().find_map(model))
        })
        .or_else(|| {
            state
                .get("multipart")?
                .as_array()?
                .iter()
                .find_map(|part| model(part.get("apply")?))
        })
}

fn resolve(root: Resource, first: Option<Vec<u8>>, read: &mut ReadAsset<'_>) -> Option<Model> {
    let mut model = Model {
        namespace: root.namespace.clone(),
        textures: BTreeMap::new(),
        elements: Vec::new(),
        gui: None,
        generated: false,
    };
    let mut cursor = root;
    let mut seen = HashSet::new();
    let mut inherited_elements = None;
    let mut bytes = first;
    for _ in 0..MAX_PARENTS {
        if cursor.namespace == "minecraft" {
            match cursor.path.as_str() {
                "builtin/generated" => {
                    model.generated = true;
                    break;
                }
                "builtin/entity" => return None,
                _ => {}
            }
        }
        if !seen.insert(cursor.clone()) {
            return None;
        }
        let raw = bytes.take().or_else(|| cursor.read_json(read, "models"));
        let Some(raw) = raw else {
            if cursor.namespace == "minecraft"
                && matches!(cursor.path.as_str(), "item/generated" | "item/handheld")
            {
                model.generated = true;
                break;
            }
            return None;
        };
        let file: ModelFile = from_json(&raw)?;
        for (key, value) in file.textures {
            model
                .textures
                .entry(key)
                .or_insert_with(|| (cursor.namespace.clone(), value));
        }
        model.gui = model.gui.or(file.display.gui);
        if inherited_elements.is_none() {
            inherited_elements = file.elements;
            if inherited_elements.is_some() {
                model.namespace.clone_from(&cursor.namespace);
            }
        }
        let Some(parent) = file.parent else {
            break;
        };
        let parent_namespace = cursor.namespace;
        cursor = Resource::parse(&parent, "minecraft")?;
        if !parent.contains(':')
            && parent_namespace != "minecraft"
            && !cursor.path.starts_with("builtin/")
        {
            bytes = cursor.read_json(read, "models");
            if bytes.is_none()
                && !matches!(cursor.path.as_str(), "item/generated" | "item/handheld")
            {
                cursor.namespace = parent_namespace;
            }
        }
        if seen.len() == MAX_PARENTS {
            return None;
        }
    }
    model.elements = inherited_elements.unwrap_or_default();
    (model.elements.len() <= MAX_ELEMENTS).then_some(model)
}

impl Model {
    fn texture<'a>(&'a self, mut reference: &'a str) -> Option<Resource> {
        let mut namespace = self.namespace.as_str();
        for _ in 0..MAX_PARENTS {
            let Some(alias) = reference.strip_prefix('#') else {
                return Resource::parse(reference, namespace);
            };
            let (ns, value) = self.textures.get(alias)?;
            namespace = ns;
            reference = value;
        }
        None
    }
}

/// Render one inventory icon. Archive lookup, I/O scheduling, and fallback are owned by the caller.
pub fn render(id: &str, read: &mut ReadAsset<'_>) -> Option<RgbaImage> {
    let item = Resource::parse(id, "minecraft")?;
    let mut legacy = item.clone();
    legacy.path = format!("item/{}", item.path);
    let modern = item
        .read_json(read, "items")
        .and_then(|raw| from_json::<Value>(&raw))
        .and_then(|value| Resource::parse(modern_model(value.get("model")?)?, &item.namespace));
    let model = modern
        .and_then(|model| resolve(model, None, read))
        .or_else(|| {
            legacy
                .read_json(read, "models")
                .and_then(|raw| resolve(legacy, Some(raw), read))
        })
        .or_else(|| {
            let state = item
                .read_json(read, "blockstates")
                .and_then(|raw| from_json::<Value>(&raw));
            let block = state
                .as_ref()
                .and_then(blockstate_model)
                .and_then(|value| Resource::parse(value, &item.namespace))
                .unwrap_or_else(|| Resource {
                    namespace: item.namespace.clone(),
                    path: format!("block/{}", item.path),
                });
            resolve(block, None, read)
        })?;
    let mut textures = TextureBank {
        read,
        images: HashMap::new(),
    };
    if model.elements.is_empty() {
        return if model.generated || model.textures.contains_key("layer0") {
            render_layers(&model, &mut textures)
        } else {
            None
        };
    }
    render_elements(&model, &mut textures)
}

struct TextureBank<'a, 'b> {
    read: &'a mut ReadAsset<'b>,
    images: HashMap<Resource, Option<RgbaImage>>,
}

impl TextureBank<'_, '_> {
    fn image(&mut self, resource: Resource) -> Option<&RgbaImage> {
        if self.images.len() >= MAX_TEXTURES && !self.images.contains_key(&resource) {
            return None;
        }
        self.images
            .entry(resource)
            .or_insert_with_key(|resource| {
                let path = format!(
                    "assets/{}/textures/{}.png",
                    resource.namespace, resource.path
                );
                let bytes = (self.read)(&resource.namespace, &path, PNG_LIMIT)?;
                let mut reader =
                    image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Png);
                let mut limits = image::Limits::default();
                limits.max_image_width = Some(512);
                limits.max_image_height = Some(1024);
                limits.max_alloc = Some(8 * 1024 * 1024);
                reader.limits(limits);
                let mut image = reader.decode().ok()?.into_rgba8();
                let (width, height) = image.dimensions();
                if height > width
                    && height % width == 0
                    && (self.read)(&resource.namespace, &format!("{path}.mcmeta"), JSON_LIMIT)
                        .is_some()
                {
                    image = image::imageops::crop_imm(&image, 0, 0, width, width).to_image();
                }
                Some(image)
            })
            .as_ref()
    }
}

fn render_layers(model: &Model, bank: &mut TextureBank<'_, '_>) -> Option<RgbaImage> {
    let mut result = RgbaImage::new(SIZE, SIZE);
    for alias in ["#layer0", "#layer1"] {
        let layer = model
            .texture(alias)
            .and_then(|resource| bank.image(resource));
        let Some(layer) = layer else {
            if alias == "#layer0" {
                return None;
            }
            continue;
        };
        let resized =
            image::imageops::resize(layer, SIZE, SIZE, image::imageops::FilterType::Nearest);
        for (pixel, &layer) in result.pixels_mut().zip(resized.pixels()) {
            blend_over(pixel, layer);
        }
    }
    Some(result)
}

fn blend_over(dst: &mut Rgba<u8>, src: Rgba<u8>) {
    let alpha = u32::from(src[3]);
    if alpha == 0 {
        return;
    }
    if alpha == 255 || dst[3] == 0 {
        *dst = src;
        return;
    }
    let src_weight = alpha * 255;
    let dst_weight = u32::from(dst[3]) * (255 - alpha);
    let weight = src_weight + dst_weight;
    for channel in 0..3 {
        let value = u32::from(src[channel]) * src_weight + u32::from(dst[channel]) * dst_weight;
        dst[channel] = ((value + weight / 2) / weight) as u8;
    }
    dst[3] = ((weight + 127) / 255) as u8;
}

impl Direction {
    fn geometry(self, [x, y, z]: Vec3, [a, b, c]: Vec3) -> ([Vec3; 4], [f32; 4]) {
        match self {
            Self::Up => ([[x, b, z], [a, b, z], [a, b, c], [x, b, c]], [x, z, a, c]),
            Self::Down => (
                [[x, y, c], [a, y, c], [a, y, z], [x, y, z]],
                [x, 16. - c, a, 16. - z],
            ),
            Self::North => (
                [[a, b, z], [x, b, z], [x, y, z], [a, y, z]],
                [16. - a, 16. - b, 16. - x, 16. - y],
            ),
            Self::South => (
                [[x, b, c], [a, b, c], [a, y, c], [x, y, c]],
                [x, 16. - b, a, 16. - y],
            ),
            Self::West => (
                [[x, b, z], [x, b, c], [x, y, c], [x, y, z]],
                [z, 16. - b, c, 16. - y],
            ),
            Self::East => (
                [[a, b, c], [a, b, z], [a, y, z], [a, y, c]],
                [16. - c, 16. - b, 16. - z, 16. - y],
            ),
        }
    }

    fn brightness(self) -> f32 {
        match self {
            Self::Up => 1.,
            Self::North | Self::South => 0.8,
            Self::West | Self::East => 0.6,
            Self::Down => 0.5,
        }
    }
}

fn rotate(point: Vec3, axis: usize, (sin, cos): (f32, f32)) -> Vec3 {
    let [x, y, z] = point;
    match axis {
        0 => [x, y * cos - z * sin, y * sin + z * cos],
        1 => [x * cos + z * sin, y, z * cos - x * sin],
        _ => [x * cos - y * sin, x * sin + y * cos, z],
    }
}

fn render_elements(model: &Model, bank: &mut TextureBank<'_, '_>) -> Option<RgbaImage> {
    let default = Transform::block_gui();
    let gui = model.gui.as_ref().unwrap_or(&default);
    let angles = gui.rotation.map(|angle| angle.to_radians().sin_cos());
    let mut surface = Surface::new();
    for element in &model.elements {
        if element.from.into_iter().zip(element.to).any(|(min, max)| {
            !min.is_finite() || !max.is_finite() || min > max || min < -64. || max > 80.
        }) {
            return None;
        }
        let local = element.rotation.as_ref().map(|rotation| {
            let axis = match rotation.axis {
                Axis::X => 0,
                Axis::Y => 1,
                Axis::Z => 2,
            };
            let trig = rotation.angle.to_radians().sin_cos();
            let rescale = if rotation.rescale {
                1. / trig.1.abs().max(0.25)
            } else {
                1.
            };
            (rotation.origin, axis, trig, rescale)
        });
        for (&direction, face) in &element.faces {
            let (points, default_uv) = direction.geometry(element.from, element.to);
            let points = points.map(|mut point| {
                if let Some((origin, axis, trig, rescale)) = local {
                    point = rotate(std::array::from_fn(|i| point[i] - origin[i]), axis, trig);
                    point = std::array::from_fn(|i| {
                        origin[i] + point[i] * if i == axis { 1. } else { rescale }
                    });
                }
                point = std::array::from_fn(|i| (point[i] - 8.) * gui.scale[i]);
                for axis in (0..3).rev() {
                    point = rotate(point, axis, angles[axis]);
                }
                let [x, y, z] = std::array::from_fn(|i| point[i] + gui.translation[i]);
                [32. + x * 4., 32. - y * 4., z]
            });
            let Some(quad) = Quad::new(points) else {
                continue;
            };
            let texture = bank.image(model.texture(&face.texture)?)?;
            let [u0, v0, u1, v1] = face.uv.unwrap_or(default_uv);
            let mut uv = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]];
            uv.rotate_right(((face.rotation / 90) % 4) as usize);
            let shade = if element.shade {
                direction.brightness()
            } else {
                1.
            };
            let tint: [u8; 3] = if face.tintindex.is_some_and(|index| index >= 0) {
                [127, 178, 56]
            } else {
                [255; 3]
            };
            surface.quad(
                quad,
                uv,
                texture,
                tint.map(|channel| f32::from(channel) * shade / 255.),
            );
        }
    }
    surface.finish()
}

struct Quad {
    origin: Vec3,
    right: Vec3,
    down: Vec3,
    inverse_area: f32,
    bounds: [u32; 4],
}

impl Quad {
    fn new(vertices: [Vec3; 4]) -> Option<Self> {
        if vertices
            .iter()
            .flatten()
            .any(|coordinate| !coordinate.is_finite())
        {
            return None;
        }
        let [origin, top_right, _, bottom_left] = vertices;
        let right: Vec3 = std::array::from_fn(|i| top_right[i] - origin[i]);
        let down: Vec3 = std::array::from_fn(|i| bottom_left[i] - origin[i]);
        let area = right[0] * down[1] - right[1] * down[0];
        if area <= 0.0001 {
            return None;
        }
        let bounds = |axis| {
            let values = vertices.iter().map(|v: &Vec3| v[axis]);
            [
                values
                    .clone()
                    .fold(f32::INFINITY, f32::min)
                    .floor()
                    .clamp(0., SIZE as f32) as u32,
                values
                    .fold(f32::NEG_INFINITY, f32::max)
                    .ceil()
                    .clamp(0., SIZE as f32) as u32,
            ]
        };
        let [x0, x1] = bounds(0);
        let [y0, y1] = bounds(1);
        Some(Self {
            origin,
            right,
            down,
            inverse_area: area.recip(),
            bounds: [x0, y0, x1, y1],
        })
    }
}

type Fragment = (f32, Rgba<u8>);

struct Surface {
    image: RgbaImage,
    depth: Vec<f32>,
    translucent: Option<Vec<Vec<Fragment>>>,
    drawn: bool,
}

impl Surface {
    fn new() -> Self {
        Self {
            image: RgbaImage::new(SIZE, SIZE),
            depth: vec![f32::NEG_INFINITY; (SIZE * SIZE) as usize],
            translucent: None,
            drawn: false,
        }
    }

    fn quad(&mut self, quad: Quad, uv: [[f32; 2]; 4], texture: &RgbaImage, light: Vec3) {
        let [x0, y0, x1, y1] = quad.bounds;
        for y in y0..y1 {
            for x in x0..x1 {
                let dx = x as f32 + 0.5 - quad.origin[0];
                let dy = y as f32 + 0.5 - quad.origin[1];
                let s = (dx * quad.down[1] - dy * quad.down[0]) * quad.inverse_area;
                let t = (quad.right[0] * dy - quad.right[1] * dx) * quad.inverse_area;
                if !(0. ..1.).contains(&s) || !(0. ..1.).contains(&t) {
                    continue;
                }
                let z = quad.origin[2] + quad.right[2] * s + quad.down[2] * t;
                let index = (y * SIZE + x) as usize;
                if z <= self.depth[index] {
                    continue;
                }
                let sample = |axis: usize, size: u32| {
                    let value = uv[0][axis]
                        + (uv[1][axis] - uv[0][axis]) * s
                        + (uv[3][axis] - uv[0][axis]) * t;
                    (value * size as f32 / 16.)
                        .floor()
                        .clamp(0., (size - 1) as f32) as u32
                };
                let mut color =
                    *texture.get_pixel(sample(0, texture.width()), sample(1, texture.height()));
                if color[3] == 0 {
                    continue;
                }
                for i in 0..3 {
                    color[i] = (f32::from(color[i]) * light[i]).round() as u8;
                }
                self.drawn = true;
                if color[3] == 255 {
                    self.depth[index] = z;
                    self.image.put_pixel(x, y, color);
                } else {
                    let fragments = self
                        .translucent
                        .get_or_insert_with(|| vec![Vec::new(); self.depth.len()]);
                    let pixel = &mut fragments[index];
                    let at = pixel.partition_point(|(depth, _)| *depth < z);
                    if pixel.len() < 8 || at > 0 {
                        pixel.insert(at, (z, color));
                        if pixel.len() > 8 {
                            pixel.remove(0);
                        }
                    }
                }
            }
        }
    }

    fn finish(mut self) -> Option<RgbaImage> {
        if let Some(fragments) = self.translucent {
            for (index, (pixel, layers)) in self.image.pixels_mut().zip(fragments).enumerate() {
                for (depth, color) in layers {
                    if depth > self.depth[index] {
                        blend_over(pixel, color);
                    }
                }
            }
        }
        self.drawn.then_some(self.image)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageEncoder;
    use serde_json::json;

    fn png(image: &RgbaImage) -> Vec<u8> {
        let mut bytes = Vec::new();
        image::codecs::png::PngEncoder::new(&mut bytes)
            .write_image(
                image.as_raw(),
                image.width(),
                image.height(),
                image::ExtendedColorType::Rgba8,
            )
            .unwrap();
        bytes
    }

    fn render_from(id: &str, assets: &[(&str, Vec<u8>)]) -> Option<RgbaImage> {
        render(id, &mut |_, path, _| {
            assets
                .iter()
                .find(|(key, _)| *key == path)
                .map(|(_, data)| data.clone())
        })
    }

    #[test]
    fn resolves_geometry_and_texture_aliases_across_namespaces() {
        let faces = ["up", "down", "north", "south", "east", "west"]
            .map(|face| (face, json!({"texture":"#all","tintindex":0})))
            .into_iter()
            .collect::<BTreeMap<_, _>>();
        let assets = [
            ("assets/example/items/block.json", json!({"model":{"type":"minecraft:model","model":"example:item/block"}}).to_string().into_bytes()),
            ("assets/example/models/item/block.json", json!({"parent":"minecraft:block/test_cube","textures":{"planks":"example:block/white"}}).to_string().into_bytes()),
            ("assets/minecraft/models/block/test_cube.json", json!({
                "textures":{"all":"#side","side":"#planks","planks":"minecraft:block/missing"},
                "elements":[{"from":[0,0,0],"to":[16,16,16],"faces":faces}]
            }).to_string().into_bytes()),
            ("assets/example/textures/block/white.png", png(&RgbaImage::from_pixel(16, 16, Rgba([255; 4])))),
        ];
        let image = render_from("example:block", &assets).expect("inherited 3D geometry");
        assert_eq!(image.dimensions(), (64, 64));
        assert_eq!(image.get_pixel(0, 0).0, [0; 4]);
        let colors: HashSet<_> = image
            .pixels()
            .filter(|pixel| pixel[3] != 0)
            .map(|pixel| pixel.0)
            .collect();
        assert_eq!(
            colors,
            HashSet::from([[127, 178, 56, 255], [102, 142, 45, 255], [76, 107, 34, 255]])
        );
    }

    #[test]
    fn composites_generated_item_layers_without_shading() {
        let assets = [
            ("assets/example/models/item/mixed.json", json!({
                "parent":"item/generated","textures":{"layer0":"example:item/red","layer1":"example:item/blue"}
            }).to_string().into_bytes()),
            ("assets/example/textures/item/red.png", png(&RgbaImage::from_pixel(16,16,Rgba([255,0,0,255])))),
            ("assets/example/textures/item/blue.png", png(&RgbaImage::from_pixel(16,16,Rgba([0,0,255,128])))),
        ];
        let image = render_from("example:mixed", &assets).expect("generated item layers");
        let pixel = image.get_pixel(12, 12);
        assert!((126..=127).contains(&pixel[0]) && (127..=128).contains(&pixel[2]));
        assert_eq!((pixel[1], pixel[3]), (0, 255));
    }

    #[test]
    fn uses_gui_transform_face_uv_and_depth_independently_of_element_order() {
        let assets = [
            (
                "assets/example/models/item/depth.json",
                json!({
                    "display":{"gui":{"scale":[0.5,0.5,0.5],"translation":[2,0,0]}},
                    "elements":[
                        {"from":[0,0,14],"to":[16,16,15],"shade":false,
                         "faces":{"south":{"texture":"example:item/stripe","uv":[8,0,16,16]}}},
                        {"from":[0,0,0],"to":[16,16,1],"shade":false,
                         "faces":{"south":{"texture":"example:item/stripe","uv":[0,0,8,16]}}}
                    ]
                })
                .to_string()
                .into_bytes(),
            ),
            (
                "assets/example/textures/item/stripe.png",
                png(&RgbaImage::from_fn(16, 16, |x, _| {
                    if x < 8 {
                        Rgba([0, 0, 255, 255])
                    } else {
                        Rgba([255, 0, 0, 255])
                    }
                })),
            ),
        ];
        let image = render_from("example:depth", &assets).expect("overlapping geometry");
        assert_eq!(image.get_pixel(40, 32).0, [255, 0, 0, 255]);
        assert_eq!(image.get_pixel(20, 32).0, [0; 4]);
    }

    #[test]
    fn reports_cyclic_or_malformed_models_to_the_fallback() {
        let assets = [
            (
                "assets/example/models/item/loop.json",
                br#"{"parent":"example:item/loop"}"#.to_vec(),
            ),
            (
                "assets/example/models/item/bad.json",
                br#"{"elements":[{"from":false}]}"#.to_vec(),
            ),
        ];
        assert!(render_from("example:loop", &assets).is_none());
        assert!(render_from("example:bad", &assets).is_none());
    }
}
