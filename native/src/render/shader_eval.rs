//! Runs functions or full entry points of uber.frag.glsl and uber.vert.glsl on the CPU, in single precision, for the
//! tests that hold shader functions and the CPU rasterizer to their GLSL source: the source is parsed by the same front
//! end that the renderer gives it to, and the parsed statements are carried out one by one. Hardware texture sampling
//! (`textureLod` in `hardwareTexel`) stops the test by default, and when explicitly enabled for non-tie parity checks
//! asserts every sampled coordinate stays well away from texel boundaries.
#[cfg(feature = "native")]
use super::packet::TextureFormat;
#[cfg(feature = "native")]
use rustc_hash::FxHashMap;
use std::ops::{Deref, DerefMut};
#[cfg(feature = "native")]
use wgpu::naga::{Binding, BuiltIn, ImageQuery, SampleLevel};
use wgpu::naga::{
    self, AddressSpace, BinaryOperator as Op, Expression, Function, GlobalVariable, Handle, Literal,
    LocalVariable, MathFunction, ScalarKind, Statement, SwitchValue, TypeInner, UnaryOperator, VectorSize,
};

/// A scalar's or a vector's one to four components, held in place: a test runs millions of expressions
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Few<T> {
    of: [T; 4],
    count: usize,
}

impl<T: Copy + Default> Few<T> {
    fn all(v: T, count: usize) -> Self {
        std::iter::repeat_n(v, count).collect()
    }
    fn one(v: T) -> Self {
        Self::all(v, 1)
    }
}

impl<T: Copy + Default> FromIterator<T> for Few<T> {
    fn from_iter<I: IntoIterator<Item = T>>(values: I) -> Self {
        let mut few = Self { of: [T::default(); 4], count: 0 };
        for v in values {
            few.of[few.count] = v;
            few.count += 1;
        }
        few
    }
}

impl<T> Deref for Few<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        &self.of[..self.count]
    }
}

impl<T> DerefMut for Few<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        &mut self.of[..self.count]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TexSlot {
    Data,
    Glyphs,
    Layer,
    Lut,
    Image(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Path {
    len: usize,
    indices: [usize; 2],
}

impl Path {
    const EMPTY: Self = Self { len: 0, indices: [0; 2] };

    fn push(mut self, i: usize) -> Self {
        assert!(self.len < self.indices.len(), "pointer path too deep");
        self.indices[self.len] = i;
        self.len += 1;
        self
    }

    fn slice(&self) -> &[usize] {
        &self.indices[..self.len]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Float(Few<f32>),
    Int(Few<i32>),
    Uint(Few<u32>),
    Bool(Few<bool>),
    /// Column-major 3 columns x 2 rows matrix: [c0.x, c0.y, c1.x, c1.y, c2.x, c2.y]
    Mat3x2([f32; 6]),
    Struct(Box<[Value]>),
    /// A local variable, or a field/component inside it
    Place(Handle<LocalVariable>, Path),
    /// A module-scope global variable, or a field/component inside it
    Global(Handle<GlobalVariable>, Path),
    /// Storage buffer `RecordData { vec4 uData[]; }` (`R_INTERFACE_DATA_BUFFER`): (texel index, component)
    StorageData(Option<usize>, Option<usize>),
    Texture(TexSlot),
    Sampler,
}

impl From<f32> for Value {
    fn from(v: f32) -> Self {
        Value::Float(Few::one(v))
    }
}

impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Value::Bool(Few::one(v))
    }
}

impl<const N: usize> From<[f32; N]> for Value {
    fn from(v: [f32; N]) -> Self {
        Value::Float(v.into_iter().collect())
    }
}

impl Value {
    fn floats(&self) -> &[f32] {
        match self {
            Value::Float(v) => v,
            other => panic!("not a float: {other:?}"),
        }
    }
    fn ints(&self) -> &[i32] {
        match self {
            Value::Int(v) => v,
            other => panic!("not an int: {other:?}"),
        }
    }
    fn uints(&self) -> &[u32] {
        match self {
            Value::Uint(v) => v,
            other => panic!("not a uint: {other:?}"),
        }
    }
    fn truth(&self) -> bool {
        match self {
            Value::Bool(v) if v.len() == 1 => v[0],
            other => panic!("not a condition: {other:?}"),
        }
    }
    fn component(&self, i: usize) -> Value {
        match self {
            Value::Float(v) => Value::Float(Few::one(v[i])),
            Value::Int(v) => Value::Int(Few::one(v[i])),
            Value::Uint(v) => Value::Uint(Few::one(v[i])),
            Value::Bool(v) => Value::Bool(Few::one(v[i])),
            Value::Struct(fields) => fields[i].clone(),
            Value::Place(h, path) => Value::Place(*h, path.push(i)),
            Value::Global(h, path) => Value::Global(*h, path.push(i)),
            // Struct field 0 on RecordData is the `uData[]` array; subsequent index is element/component
            Value::StorageData(None, None) => Value::StorageData(None, None),
            Value::StorageData(Some(k), None) => Value::StorageData(Some(*k), Some(i)),
            other => panic!("no components: {other:?}"),
        }
    }
    fn index_dynamic(&self, i: usize) -> Value {
        match self {
            Value::StorageData(None, None) => Value::StorageData(Some(i), None),
            other => other.component(i),
        }
    }
    fn read_path(&self, path: &[usize]) -> Value {
        let mut current = self.clone();
        for &i in path {
            current = current.component(i);
        }
        current
    }
    fn write_path(&mut self, path: &[usize], val: Value) {
        if path.is_empty() {
            *self = val;
            return;
        }
        let i = path[0];
        let rest = &path[1..];
        match self {
            Value::Struct(fields) => fields[i].write_path(rest, val),
            Value::Float(to) if rest.is_empty() => match val {
                Value::Float(from) => to[i] = from[0],
                other => panic!("{other:?} into float component"),
            },
            Value::Int(to) if rest.is_empty() => match val {
                Value::Int(from) => to[i] = from[0],
                other => panic!("{other:?} into int component"),
            },
            Value::Uint(to) if rest.is_empty() => match val {
                Value::Uint(from) => to[i] = from[0],
                other => panic!("{other:?} into uint component"),
            },
            Value::Bool(to) if rest.is_empty() => match val {
                Value::Bool(from) => to[i] = from[0],
                other => panic!("{other:?} into bool component"),
            },
            other => panic!("write_path {path:?} into {other:?}"),
        }
    }
    fn joined(parts: impl IntoIterator<Item = Value>) -> Value {
        fn after<T: Copy + Default>(a: &Few<T>, b: &Few<T>) -> Few<T> {
            a.iter().chain(b.iter()).copied().collect()
        }
        let joined = parts.into_iter().reduce(|a, b| match (&a, &b) {
            (Value::Float(a), Value::Float(b)) => Value::Float(after(a, b)),
            (Value::Int(a), Value::Int(b)) => Value::Int(after(a, b)),
            (Value::Uint(a), Value::Uint(b)) => Value::Uint(after(a, b)),
            (Value::Bool(a), Value::Bool(b)) => Value::Bool(after(a, b)),
            (a, b) => panic!("{a:?} with {b:?}"),
        });
        joined.expect("a value of at least one part")
    }
}

#[cfg(feature = "native")]
pub struct ShaderTex<'a> {
    pub format: TextureFormat,
    pub levels: Vec<(u32, u32, &'a [u8])>,
}

#[cfg(feature = "native")]
impl ShaderTex<'_> {
    fn size_at(&self, lod: i32) -> [u32; 2] {
        if lod < 0 {
            return [0, 0];
        }
        self.levels.get(lod as usize).map_or([0, 0], |&(w, h, _)| [w, h])
    }

    fn fetch_f32(&self, x: i32, y: i32, lod: i32) -> [f32; 4] {
        if lod < 0 {
            return [0.0; 4];
        }
        let Some(&(w, h, s)) = self.levels.get(lod as usize) else {
            return [0.0; 4];
        };
        if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
            return [0.0; 4];
        }
        match self.format {
            TextureFormat::Rgba8 => {
                let idx = (y as usize * w as usize + x as usize) * 4;
                [
                    f32::from(s[idx]) / 255.0,
                    f32::from(s[idx + 1]) / 255.0,
                    f32::from(s[idx + 2]) / 255.0,
                    f32::from(s[idx + 3]) / 255.0,
                ]
            }
            TextureFormat::R32Float => {
                let idx = (y as usize * w as usize + x as usize) * 4;
                let v = f32::from_le_bytes([s[idx], s[idx + 1], s[idx + 2], s[idx + 3]]);
                [v, 0.0, 0.0, 1.0]
            }
            TextureFormat::Rgba32Float => {
                let b = (y as usize * w as usize + x as usize) * 16;
                [
                    f32::from_le_bytes([s[b], s[b + 1], s[b + 2], s[b + 3]]),
                    f32::from_le_bytes([s[b + 4], s[b + 5], s[b + 6], s[b + 7]]),
                    f32::from_le_bytes([s[b + 8], s[b + 9], s[b + 10], s[b + 11]]),
                    f32::from_le_bytes([s[b + 12], s[b + 13], s[b + 14], s[b + 15]]),
                ]
            }
        }
    }
}

#[cfg(feature = "native")]
pub struct ShaderEnv<'a> {
    pub texels: &'a [[f32; 4]],
    pub glyphs: Option<ShaderTex<'a>>,
    pub layer: Option<ShaderTex<'a>>,
    pub images: [Option<ShaderTex<'a>>; 8],
    pub lut: &'a [u8],
    /// When true, `ImageSample` (`hardwareTexel` / `textureLod`) evaluates nearest+repeat sampling
    /// only after asserting the coordinate is at least 1/64 texel away from any texel boundary.
    pub allow_non_tie_hardware_sample: bool,
}

#[cfg(feature = "native")]
impl ShaderEnv<'_> {
    fn fetch(&self, slot: TexSlot, x: i32, y: i32, lod: i32) -> [f32; 4] {
        match slot {
            TexSlot::Data => {
                if x < 0 || y < 0 || x >= 2048 {
                    return [0.0; 4];
                }
                let idx = ((y as usize) << 11) | (x as usize);
                self.texels.get(idx).copied().unwrap_or([0.0; 4])
            }
            TexSlot::Lut => {
                if !(0..256).contains(&x) || !(0..1024).contains(&y) {
                    return [0.0; 4];
                }
                let off = (y as usize * 256 + x as usize) * 4;
                if off + 4 > self.lut.len() {
                    return [0.0; 4];
                }
                [
                    f32::from(self.lut[off]) / 255.0,
                    f32::from(self.lut[off + 1]) / 255.0,
                    f32::from(self.lut[off + 2]) / 255.0,
                    f32::from(self.lut[off + 3]) / 255.0,
                ]
            }
            TexSlot::Glyphs => self.glyphs.as_ref().map_or([0.0; 4], |t| t.fetch_f32(x, y, lod)),
            TexSlot::Layer => self.layer.as_ref().map_or([0.0; 4], |t| t.fetch_f32(x, y, lod)),
            TexSlot::Image(i) => self.images[i].as_ref().map_or([0.0; 4], |t| t.fetch_f32(x, y, lod)),
        }
    }

    fn size(&self, slot: TexSlot, lod: i32) -> [u32; 2] {
        match slot {
            TexSlot::Data => [2048, self.texels.len().div_ceil(2048).max(1) as u32],
            TexSlot::Lut => [256, 1024],
            TexSlot::Glyphs => self.glyphs.as_ref().map_or([1, 1], |t| t.size_at(lod)),
            TexSlot::Layer => self.layer.as_ref().map_or([1, 1], |t| t.size_at(lod)),
            TexSlot::Image(i) => self.images[i].as_ref().map_or([1, 1], |t| t.size_at(lod)),
        }
    }
}

#[cfg(feature = "native")]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VertexOut {
    pub position: [f32; 4],
    pub record: i32,
    pub gradient: [f32; 2],
    pub uv: [f32; 2],
}

#[cfg(feature = "native")]
struct FuncCov {
    name: String,
    calls: usize,
}

#[cfg(feature = "native")]
struct IfCov {
    func: String,
    site: usize,
    accept_hits: usize,
    reject_hits: usize,
}

#[cfg(feature = "native")]
struct SwitchCov {
    func: String,
    site: usize,
    case_label: String,
    hits: usize,
}

/// Function and branch hit counts recorded while evaluating a shader module
#[cfg(feature = "native")]
pub struct Coverage {
    func_index: FxHashMap<usize, usize>,
    funcs: Vec<FuncCov>,
    if_index: FxHashMap<usize, usize>,
    ifs: Vec<IfCov>,
    switch_index: FxHashMap<(usize, usize), usize>,
    switches: Vec<SwitchCov>,
}

#[cfg(feature = "native")]
fn type_tag(module: &naga::Module, ty: Handle<naga::Type>) -> &'static str {
    match module.types[ty].inner {
        TypeInner::Scalar(s) => match s.kind {
            ScalarKind::Float => "f32",
            ScalarKind::Sint => "i32",
            ScalarKind::Uint => "u32",
            ScalarKind::Bool => "bool",
            _ => "scalar",
        },
        TypeInner::Vector { size, scalar } => match (size, scalar.kind) {
            (VectorSize::Bi, ScalarKind::Float) => "vec2",
            (VectorSize::Tri, ScalarKind::Float) => "vec3",
            (VectorSize::Quad, ScalarKind::Float) => "vec4",
            (VectorSize::Bi, ScalarKind::Sint) => "ivec2",
            (VectorSize::Tri, ScalarKind::Sint) => "ivec3",
            (VectorSize::Quad, ScalarKind::Sint) => "ivec4",
            (VectorSize::Bi, ScalarKind::Uint) => "uvec2",
            (VectorSize::Tri, ScalarKind::Uint) => "uvec3",
            (VectorSize::Quad, ScalarKind::Uint) => "uvec4",
            _ => "vec",
        },
        _ => "other",
    }
}

#[cfg(feature = "native")]
impl Coverage {
    fn for_module(module: &naga::Module) -> Self {
        let mut name_counts: FxHashMap<&str, usize> = FxHashMap::default();
        for (_, f) in module.functions.iter() {
            if let Some(name) = f.name.as_deref() {
                *name_counts.entry(name).or_insert(0) += 1;
            }
        }
        let mut cov = Self {
            func_index: FxHashMap::default(),
            funcs: Vec::new(),
            if_index: FxHashMap::default(),
            ifs: Vec::new(),
            switch_index: FxHashMap::default(),
            switches: Vec::new(),
        };
        for (_, function) in module.functions.iter() {
            let base = function.name.as_deref().unwrap_or("<anon>");
            let label = if name_counts.get(base).copied().unwrap_or(0) > 1 {
                let args: Vec<&str> = function.arguments.iter().map(|a| type_tag(module, a.ty)).collect();
                format!("{base}({})", args.join(", "))
            } else {
                base.to_string()
            };
            cov.index_function(function, label);
        }
        for ep in &module.entry_points {
            let name = format!("@entry:{}", ep.name);
            cov.index_function(&ep.function, name);
        }
        cov
    }

    fn index_function(&mut self, function: &Function, name: String) {
        let id = self.funcs.len();
        self.func_index.insert(std::ptr::from_ref(function) as usize, id);
        self.funcs.push(FuncCov { name: name.clone(), calls: 0 });
        let mut if_site = 0usize;
        let mut sw_site = 0usize;
        self.index_block(&function.body, &name, &mut if_site, &mut sw_site);
    }

    fn index_block(&mut self, block: &naga::Block, func: &str, if_site: &mut usize, sw_site: &mut usize) {
        for stmt in block.iter() {
            match stmt {
                Statement::Block(inner) => self.index_block(inner, func, if_site, sw_site),
                Statement::If { accept, reject, .. } => {
                    let idx = self.ifs.len();
                    let site = *if_site;
                    *if_site += 1;
                    self.if_index.insert(std::ptr::from_ref(stmt) as usize, idx);
                    self.ifs.push(IfCov {
                        func: func.to_string(),
                        site,
                        accept_hits: 0,
                        reject_hits: 0,
                    });
                    self.index_block(accept, func, if_site, sw_site);
                    self.index_block(reject, func, if_site, sw_site);
                }
                Statement::Switch { cases, .. } => {
                    let site = *sw_site;
                    *sw_site += 1;
                    let key_base = std::ptr::from_ref(stmt) as usize;
                    for (ci, case) in cases.iter().enumerate() {
                        let idx = self.switches.len();
                        let label = match case.value {
                            SwitchValue::I32(v) => format!("case {v}"),
                            SwitchValue::U32(v) => format!("case {v}u"),
                            SwitchValue::Default => "default".into(),
                        };
                        self.switch_index.insert((key_base, ci), idx);
                        self.switches.push(SwitchCov {
                            func: func.to_string(),
                            site,
                            case_label: label,
                            hits: 0,
                        });
                        self.index_block(&case.body, func, if_site, sw_site);
                    }
                }
                Statement::Loop { body, continuing, .. } => {
                    self.index_block(body, func, if_site, sw_site);
                    self.index_block(continuing, func, if_site, sw_site);
                }
                _ => {}
            }
        }
    }

    fn note_func(&mut self, function: &Function) {
        if let Some(&idx) = self.func_index.get(&(std::ptr::from_ref(function) as usize)) {
            self.funcs[idx].calls += 1;
        }
    }

    fn note_if(&mut self, stmt: &Statement, taken: bool) {
        if let Some(&idx) = self.if_index.get(&(std::ptr::from_ref(stmt) as usize)) {
            if taken {
                self.ifs[idx].accept_hits += 1;
            } else {
                self.ifs[idx].reject_hits += 1;
            }
        }
    }

    fn note_switch_case(&mut self, stmt: &Statement, case_idx: usize) {
        if let Some(&idx) = self.switch_index.get(&(std::ptr::from_ref(stmt) as usize, case_idx)) {
            self.switches[idx].hits += 1;
        }
    }

    pub fn uncovered_functions(&self, skip: &[&str]) -> Vec<String> {
        self.funcs
            .iter()
            .filter(|f| f.calls == 0 && !skip.contains(&f.name.as_str()))
            .map(|f| f.name.clone())
            .collect()
    }

    /// Every `if` (both true and false outcomes, even without `else`) and every `switch` case not
    /// reached during evaluation. `skip_funcs` skips whole functions; `skip_branches` skips named
    /// sites like `("divRN", "if#4:accept")`.
    pub fn uncovered_branches(&self, skip_funcs: &[&str], skip_branches: &[(&str, &str)]) -> Vec<String> {
        let mut missing = Vec::new();
        for ic in &self.ifs {
            if skip_funcs.contains(&ic.func.as_str()) {
                continue;
            }
            let accept_tag = format!("if#{}:accept", ic.site);
            if ic.accept_hits == 0 && !skip_branches.contains(&(ic.func.as_str(), accept_tag.as_str())) {
                missing.push(format!("{}:{accept_tag}", ic.func));
            }
            let reject_tag = format!("if#{}:reject", ic.site);
            if ic.reject_hits == 0 && !skip_branches.contains(&(ic.func.as_str(), reject_tag.as_str())) {
                missing.push(format!("{}:{reject_tag}", ic.func));
            }
        }
        for sc in &self.switches {
            if skip_funcs.contains(&sc.func.as_str()) {
                continue;
            }
            let tag = format!("switch#{}:{}", sc.site, sc.case_label);
            if sc.hits == 0 && !skip_branches.contains(&(sc.func.as_str(), tag.as_str())) {
                missing.push(format!("{}:{tag}", sc.func));
            }
        }
        missing
    }
}

pub struct Shader(naga::Module);

impl Shader {
    /// The fragment shader as it draws every kind
    pub fn fragment() -> Self {
        Self::parse_glsl(naga::ShaderStage::Fragment, include_str!("shaders/uber.frag.glsl"), &[])
    }

    /// The fragment shader parsed with preprocessor defines (e.g. `R_INTERFACE_DATA_BUFFER`, `R_INTERFACE_SOLID_PAINT`)
    #[cfg(feature = "native")]
    pub fn fragment_with_defines(defines: &[(&str, &str)]) -> Self {
        Self::parse_glsl(naga::ShaderStage::Fragment, include_str!("shaders/uber.frag.glsl"), defines)
    }

    /// The vertex shader as it positions every record quad
    #[cfg(feature = "native")]
    pub fn vertex() -> Self {
        Self::parse_glsl(naga::ShaderStage::Vertex, include_str!("shaders/uber.vert.glsl"), &[])
    }

    /// The vertex shader parsed with preprocessor defines (e.g. `R_INTERFACE_DATA_BUFFER`)
    #[cfg(feature = "native")]
    pub fn vertex_with_defines(defines: &[(&str, &str)]) -> Self {
        Self::parse_glsl(naga::ShaderStage::Vertex, include_str!("shaders/uber.vert.glsl"), defines)
    }

    fn parse_glsl(stage: naga::ShaderStage, source: &str, defines: &[(&str, &str)]) -> Self {
        let mut options = naga::front::glsl::Options { stage, defines: Default::default() };
        for &(k, v) in defines {
            options.defines.insert(k.to_string(), v.to_string());
        }
        let module = naga::front::glsl::Frontend::default().parse(&options, source);
        Self(module.unwrap_or_else(|error| panic!("{}", error.emit_to_string(source))))
    }

    #[cfg(feature = "native")]
    pub fn coverage(&self) -> Coverage {
        Coverage::for_module(&self.0)
    }

    /// All integer `case` values handled by `switch` statements in `main()` (Naga's GLSL frontend
    /// puts the user's `main` body in `self.0.functions` and wraps it from `entry_points[0]`).
    #[cfg(feature = "native")]
    pub fn main_switch_kinds(&self) -> Vec<i32> {
        fn collect(block: &naga::Block, out: &mut Vec<i32>) {
            for stmt in block.iter() {
                match stmt {
                    Statement::Block(inner) => collect(inner, out),
                    Statement::If { accept, reject, .. } => {
                        collect(accept, out);
                        collect(reject, out);
                    }
                    Statement::Switch { cases, .. } => {
                        for case in cases {
                            if let SwitchValue::I32(k) = case.value {
                                out.push(k);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut kinds = Vec::new();
        for (_, f) in self.0.functions.iter() {
            if f.name.as_deref() == Some("main") {
                collect(&f.body, &mut kinds);
            }
        }
        collect(&self.0.entry_points[0].function.body, &mut kinds);
        kinds.sort_unstable();
        kinds
    }

    /// What the function `name` gives for `args`
    pub fn call(&self, name: &str, args: &[Value]) -> Value {
        let found = self.0.functions.iter().find(|(_, f)| f.name.as_deref() == Some(name));
        let (_, function) = found.unwrap_or_else(|| panic!("the shader has no function {name}"));
        assert_eq!(function.arguments.len(), args.len(), "{name}'s arguments");
        let mut globals = self.init_globals(None);
        match self.run(function, args.to_vec(), &mut globals, None, None) {
            Flow::Return(Some(v)) => v,
            other => panic!("{name} did not return a value: {other:?}"),
        }
    }

    /// A function's single float
    pub fn float(&self, name: &str, args: &[Value]) -> f32 {
        let floats = self.floats(name, args);
        assert_eq!(floats.len(), 1, "{name} gives one float");
        floats[0]
    }

    /// A function's floats
    pub fn floats(&self, name: &str, args: &[Value]) -> Vec<f32> {
        self.call(name, args).floats().to_vec()
    }

    /// Run `uber.vert.glsl`'s `main()` entry point for one record and quad corner
    #[cfg(feature = "native")]
    pub fn run_vertex(
        &self,
        env: &ShaderEnv<'_>,
        record: u32,
        corner: [f32; 2],
        adjust: [f32; 4],
        cov: Option<&mut Coverage>,
    ) -> VertexOut {
        let ep = &self.0.entry_points[0];
        let function = &ep.function;
        let args = function
            .arguments
            .iter()
            .map(|arg| match &arg.binding {
                Some(Binding::Location { location: 0, .. }) => Value::Uint(Few::one(record)),
                Some(Binding::Location { location: 1, .. }) => Value::from(corner),
                other => panic!("unexpected vertex input binding: {other:?}"),
            })
            .collect();
        let mut globals = self.init_globals(Some(adjust));
        let ret = match self.run(function, args, &mut globals, Some(env), cov) {
            Flow::Return(Some(v)) => v,
            other => panic!("vertex main did not return a value: {other:?}"),
        };
        let result_ty = function.result.as_ref().expect("vertex result").ty;
        let TypeInner::Struct { ref members, .. } = self.0.types[result_ty].inner else {
            panic!("vertex output is not a struct");
        };
        let Value::Struct(fields) = ret else {
            panic!("vertex output value is not a struct: {ret:?}");
        };
        let mut out = VertexOut { position: [0.0; 4], record: 0, gradient: [0.0; 2], uv: [0.0; 2] };
        for (member, val) in members.iter().zip(fields.iter()) {
            match &member.binding {
                Some(Binding::BuiltIn(BuiltIn::Position { .. })) => {
                    let f = val.floats();
                    out.position = [f[0], f[1], f[2], f[3]];
                }
                Some(Binding::Location { location: 0, .. }) => out.record = val.ints()[0],
                Some(Binding::Location { location: 1, .. }) => {
                    let f = val.floats();
                    out.gradient = [f[0], f[1]];
                }
                Some(Binding::Location { location: 2, .. }) => {
                    let f = val.floats();
                    out.uv = [f[0], f[1]];
                }
                other => panic!("unexpected vertex output binding: {other:?}"),
            }
        }
        out
    }

    /// Run `uber.frag.glsl`'s `main()` entry point at one pixel centre; returns `None` when discarded
    #[cfg(feature = "native")]
    pub fn run_fragment(
        &self,
        env: &ShaderEnv<'_>,
        frag_coord: [f32; 2],
        record: i32,
        gradient: [f32; 2],
        uv: [f32; 2],
        cov: Option<&mut Coverage>,
    ) -> Option<[f32; 4]> {
        let ep = &self.0.entry_points[0];
        let function = &ep.function;
        let args = function
            .arguments
            .iter()
            .map(|arg| match &arg.binding {
                Some(Binding::BuiltIn(BuiltIn::Position { .. })) => Value::from([frag_coord[0], frag_coord[1], 0.0, 1.0]),
                Some(Binding::Location { location: 0, .. }) => Value::Int(Few::one(record)),
                Some(Binding::Location { location: 1, .. }) => Value::from(gradient),
                Some(Binding::Location { location: 2, .. }) => Value::from(uv),
                other => panic!("unexpected fragment input binding: {other:?}"),
            })
            .collect();
        let mut globals = self.init_globals(None);
        match self.run(function, args, &mut globals, Some(env), cov) {
            Flow::Discard => None,
            Flow::Return(Some(val)) => {
                let color = match val {
                    Value::Float(f) => f,
                    Value::Struct(fields) => match &fields[0] {
                        Value::Float(f) => *f,
                        other => panic!("unexpected fragment struct field: {other:?}"),
                    },
                    other => panic!("unexpected fragment return value: {other:?}"),
                };
                Some([color[0], color[1], color[2], color[3]])
            }
            other => panic!("unexpected fragment flow: {other:?}"),
        }
    }

    fn init_globals(&self, adjust: Option<[f32; 4]>) -> Vec<Option<Value>> {
        let mut globals = vec![None; self.0.global_variables.len()];
        for (handle, gv) in self.0.global_variables.iter() {
            match gv.space {
                AddressSpace::Private => {
                    let val = match gv.init {
                        Some(init) => self.constant(init),
                        None => self.zero(gv.ty),
                    };
                    globals[handle.index()] = Some(val);
                }
                AddressSpace::Uniform => {
                    if let Some(adj) = adjust {
                        let val = match self.0.types[gv.ty].inner {
                            TypeInner::Struct { .. } => Value::Struct(Box::new([Value::from(adj)])),
                            _ => Value::from(adj),
                        };
                        globals[handle.index()] = Some(val);
                    } else {
                        globals[handle.index()] = Some(self.zero(gv.ty));
                    }
                }
                AddressSpace::Storage { .. } => {
                    globals[handle.index()] = Some(Value::StorageData(None, None));
                }
                AddressSpace::Handle => {
                    let val = match self.0.types[gv.ty].inner {
                        TypeInner::Sampler { .. } => Value::Sampler,
                        TypeInner::Image { .. } => {
                            let binding = gv.binding.as_ref().expect("texture binding");
                            let slot = match (binding.group, binding.binding) {
                                (1, 0) => TexSlot::Data,
                                (1, 1) => TexSlot::Glyphs,
                                (1, 2) => TexSlot::Layer,
                                (1, 3) => TexSlot::Lut,
                                (1, b @ 4..=11) => TexSlot::Image((b - 4) as usize),
                                other => panic!("unknown texture binding: {other:?}"),
                            };
                            Value::Texture(slot)
                        }
                        ref other => panic!("unsupported handle global: {other:?}"),
                    };
                    globals[handle.index()] = Some(val);
                }
                _ => {}
            }
        }
        globals
    }

    #[cfg(feature = "native")]
    fn run(
        &self,
        function: &Function,
        args: Vec<Value>,
        globals: &mut [Option<Value>],
        env: Option<&ShaderEnv<'_>>,
        mut cov: Option<&mut Coverage>,
    ) -> Flow {
        if let Some(c) = cov.as_deref_mut() {
            c.note_func(function);
        }
        let mut frame = Frame {
            shader: self,
            function,
            args,
            locals: vec![None; function.local_variables.len()],
            known: vec![None; function.expressions.len()],
            globals,
            env,
            cov,
        };
        for (handle, local) in function.local_variables.iter() {
            let value = match local.init {
                Some(init) => frame.value(init),
                None => self.zero(local.ty),
            };
            frame.locals[handle.index()] = Some(value);
        }
        frame.block(&function.body)
    }

    #[cfg(not(feature = "native"))]
    fn run(
        &self,
        function: &Function,
        args: Vec<Value>,
        globals: &mut [Option<Value>],
        _env: Option<()>,
        _cov: Option<()>,
    ) -> Flow {
        let mut frame = Frame {
            shader: self,
            function,
            args,
            locals: vec![None; function.local_variables.len()],
            known: vec![None; function.expressions.len()],
            globals,
        };
        for (handle, local) in function.local_variables.iter() {
            let value = match local.init {
                Some(init) => frame.value(init),
                None => self.zero(local.ty),
            };
            frame.locals[handle.index()] = Some(value);
        }
        frame.block(&function.body)
    }

    fn zero(&self, ty: Handle<naga::Type>) -> Value {
        match self.0.types[ty].inner {
            TypeInner::Scalar(scalar) => Self::zero_scalar(scalar.kind, 1),
            TypeInner::Vector { size, scalar } => Self::zero_scalar(scalar.kind, size as usize),
            TypeInner::Matrix { columns: VectorSize::Tri, rows: VectorSize::Bi, .. } => Value::Mat3x2([0.0; 6]),
            TypeInner::Struct { ref members, .. } => {
                Value::Struct(members.iter().map(|m| self.zero(m.ty)).collect())
            }
            ref other => panic!("a variable of {other:?}"),
        }
    }

    fn zero_scalar(kind: ScalarKind, size: usize) -> Value {
        match kind {
            ScalarKind::Float => Value::Float(Few::all(0.0, size)),
            ScalarKind::Sint => Value::Int(Few::all(0, size)),
            ScalarKind::Uint => Value::Uint(Few::all(0, size)),
            ScalarKind::Bool => Value::Bool(Few::all(false, size)),
            other => panic!("a variable of {other:?}"),
        }
    }

    /// A constant's value, from the expressions outside every function
    fn constant(&self, handle: Handle<Expression>) -> Value {
        match &self.0.global_expressions[handle] {
            Expression::Constant(constant) => self.constant(self.0.constants[*constant].init),
            other => self.plain(other, &|h| self.constant(h)),
        }
    }

    /// An expression of others' values alone
    fn plain(&self, expression: &Expression, value: &dyn Fn(Handle<Expression>) -> Value) -> Value {
        match expression {
            Expression::Literal(literal) => match *literal {
                Literal::F32(v) => Value::Float(Few::one(v)),
                Literal::AbstractFloat(v) | Literal::F64(v) => Value::Float(Few::one(v as f32)),
                Literal::I32(v) => Value::Int(Few::one(v)),
                Literal::AbstractInt(v) => Value::Int(Few::one(v as i32)),
                Literal::U32(v) => Value::Uint(Few::one(v)),
                Literal::Bool(v) => Value::Bool(Few::one(v)),
                other => panic!("a literal these functions do not need: {other:?}"),
            },
            Expression::ZeroValue(ty) => self.zero(*ty),
            Expression::Compose { ty, components } => match self.0.types[*ty].inner {
                TypeInner::Struct { .. } => Value::Struct(components.iter().map(|c| value(*c)).collect()),
                TypeInner::Matrix { columns: VectorSize::Tri, rows: VectorSize::Bi, .. } => {
                    let mut out = [0.0f32; 6];
                    let mut pos = 0usize;
                    for c in components {
                        for &f in value(*c).floats() {
                            out[pos] = f;
                            pos += 1;
                        }
                    }
                    assert_eq!(pos, 6, "mat3x2 compose needs 6 floats");
                    Value::Mat3x2(out)
                }
                _ => Value::joined(components.iter().map(|c| value(*c))),
            },
            Expression::Splat { size, value: v } => Value::joined(std::iter::repeat_n(value(*v), *size as usize)),
            Expression::Swizzle { size, vector, pattern } => {
                let vector = value(*vector);
                Value::joined(pattern[..*size as usize].iter().map(|c| vector.component(*c as usize)))
            }
            Expression::AccessIndex { base, index } => value(*base).component(*index as usize),
            Expression::Access { base, index } => match value(*index) {
                Value::Int(i) => value(*base).index_dynamic(i[0] as usize),
                Value::Uint(i) => value(*base).index_dynamic(i[0] as usize),
                other => panic!("an index of {other:?}"),
            },
            Expression::Select { condition, accept, reject } => select(value(*condition), value(*accept), value(*reject)),
            Expression::Unary { op, expr } => match (op, value(*expr)) {
                (UnaryOperator::Negate, Value::Float(v)) => Value::Float(v.iter().map(|v| -v).collect()),
                (UnaryOperator::Negate, Value::Int(v)) => Value::Int(v.iter().map(|v| v.wrapping_neg()).collect()),
                (UnaryOperator::LogicalNot, Value::Bool(v)) => Value::Bool(v.iter().map(|v| !v).collect()),
                (UnaryOperator::BitwiseNot, Value::Int(v)) => Value::Int(v.iter().map(|v| !v).collect()),
                (UnaryOperator::BitwiseNot, Value::Uint(v)) => Value::Uint(v.iter().map(|v| !v).collect()),
                (op, v) => panic!("{op:?} of {v:?}"),
            },
            Expression::Binary { op, left, right } => binary(*op, value(*left), value(*right)),
            Expression::As { expr, kind, convert } => convert_as(value(*expr), *kind, convert.is_none()),
            Expression::Math { fun, arg, arg1, arg2, .. } => {
                let more = [arg1, arg2].map(|h| h.map(value));
                math(*fun, value(*arg), more)
            }
            other => panic!("an expression these functions do not need: {other:?}"),
        }
    }
}

#[derive(Debug)]
enum Flow {
    On,
    Break,
    Continue,
    Discard,
    Return(Option<Value>),
}

struct Frame<'a> {
    shader: &'a Shader,
    function: &'a Function,
    args: Vec<Value>,
    /// By their handles' places
    locals: Vec<Option<Value>>,
    /// The expressions the statements so far have worked out, by their handles' places
    known: Vec<Option<Value>>,
    globals: &'a mut [Option<Value>],
    #[cfg(feature = "native")]
    env: Option<&'a ShaderEnv<'a>>,
    #[cfg(feature = "native")]
    cov: Option<&'a mut Coverage>,
}

impl Frame<'_> {
    fn block(&mut self, block: &naga::Block) -> Flow {
        for statement in block.iter() {
            match statement {
                Statement::Emit(range) => {
                    for handle in range.clone() {
                        // Recompute on every emit so expressions inside loops refresh each iteration
                        let value = self.eval(handle);
                        self.known[handle.index()] = Some(value);
                    }
                }
                Statement::Block(inner) => match self.block(inner) {
                    Flow::On => {}
                    flow => return flow,
                },
                Statement::If { condition, accept, reject } => {
                    let cond = self.value(*condition).truth();
                    #[cfg(feature = "native")]
                    if let Some(c) = self.cov.as_deref_mut() {
                        c.note_if(statement, cond);
                    }
                    let taken = if cond { accept } else { reject };
                    match self.block(taken) {
                        Flow::On => {}
                        flow => return flow,
                    }
                }
                Statement::Switch { selector, cases } => {
                    let sel = self.value(*selector);
                    let matched = cases
                        .iter()
                        .position(|c| match (&c.value, &sel) {
                            (SwitchValue::I32(v), Value::Int(s)) => *v == s[0],
                            (SwitchValue::U32(v), Value::Uint(s)) => *v == s[0],
                            _ => false,
                        })
                        .or_else(|| cases.iter().position(|c| matches!(c.value, SwitchValue::Default)));
                    if let Some(start) = matched {
                        #[cfg(feature = "native")]
                        if let Some(c) = self.cov.as_deref_mut() {
                            c.note_switch_case(statement, start);
                        }
                        for case in &cases[start..] {
                            match self.block(&case.body) {
                                Flow::On => {
                                    if !case.fall_through {
                                        break;
                                    }
                                }
                                Flow::Break => break,
                                flow => return flow,
                            }
                        }
                    }
                }
                Statement::Loop { body, continuing, break_if } => {
                    let mut iters = 0usize;
                    loop {
                        iters += 1;
                        assert!(iters <= 10_000, "shader loop exceeded 10000 iterations");
                        match self.block(body) {
                            Flow::On | Flow::Continue => {}
                            Flow::Break => break,
                            flow @ (Flow::Return(_) | Flow::Discard) => return flow,
                        }
                        match self.block(continuing) {
                            Flow::On => {}
                            Flow::Break => break,
                            flow @ (Flow::Return(_) | Flow::Discard) => return flow,
                            Flow::Continue => panic!("continue inside loop continuing block"),
                        }
                        if let Some(cond) = break_if
                            && self.value(*cond).truth()
                        {
                            break;
                        }
                    }
                }
                Statement::Break => return Flow::Break,
                Statement::Continue => return Flow::Continue,
                Statement::Kill => return Flow::Discard,
                Statement::Return { value } => return Flow::Return(value.map(|value| self.value(value))),
                Statement::Store { pointer, value } => {
                    let value = self.value(*value);
                    match self.value(*pointer) {
                        Value::Place(local, path) => {
                            let slot = self.locals[local.index()].as_mut().expect("local variable");
                            slot.write_path(path.slice(), value);
                        }
                        Value::Global(global, path) => {
                            let slot = self.globals[global.index()].as_mut().expect("global variable");
                            slot.write_path(path.slice(), value);
                        }
                        other => panic!("a store into {other:?}"),
                    }
                }
                Statement::Call { function, arguments, result } => {
                    let args = arguments.iter().map(|a| self.value(*a)).collect();
                    #[cfg(feature = "native")]
                    let flow = self.shader.run(
                        &self.shader.0.functions[*function],
                        args,
                        self.globals,
                        self.env,
                        self.cov.as_deref_mut(),
                    );
                    #[cfg(not(feature = "native"))]
                    let flow = self.shader.run(&self.shader.0.functions[*function], args, self.globals, None, None);
                    match flow {
                        Flow::Return(value) => {
                            if let (Some(result), Some(value)) = (result, value) {
                                self.known[result.index()] = Some(value);
                            }
                        }
                        Flow::On => {}
                        Flow::Discard => return Flow::Discard,
                        other => panic!("unexpected flow from call: {other:?}"),
                    }
                }
                other => panic!("a statement these functions do not need: {other:?}"),
            }
        }
        Flow::On
    }

    fn value(&self, handle: Handle<Expression>) -> Value {
        if let Some(value) = &self.known[handle.index()] {
            return value.clone();
        }
        self.eval(handle)
    }

    fn eval(&self, handle: Handle<Expression>) -> Value {
        match &self.function.expressions[handle] {
            Expression::Constant(constant) => self.shader.constant(self.shader.0.constants[*constant].init),
            Expression::FunctionArgument(i) => self.args[*i as usize].clone(),
            Expression::LocalVariable(local) => Value::Place(*local, Path::EMPTY),
            Expression::GlobalVariable(global) => match self.shader.0.global_variables[*global].space {
                AddressSpace::Handle | AddressSpace::Storage { .. } => {
                    self.globals[global.index()].clone().expect("handle or storage global")
                }
                _ => Value::Global(*global, Path::EMPTY),
            },
            Expression::Load { pointer } => match self.value(*pointer) {
                Value::Place(local, path) => self.local(local).read_path(path.slice()),
                Value::Global(global, path) => {
                    self.globals[global.index()].as_ref().expect("global variable").read_path(path.slice())
                }
                #[cfg(feature = "native")]
                Value::StorageData(Some(k), comp) => {
                    let env = self.env.expect("StorageData requires ShaderEnv");
                    let texel = env.texels.get(k).copied().unwrap_or([0.0; 4]);
                    match comp {
                        Some(c) => Value::from(texel[c]),
                        None => Value::from(texel),
                    }
                }
                v @ (Value::Texture(_) | Value::Sampler) => v,
                other => panic!("a load from {other:?}"),
            },
            #[cfg(feature = "native")]
            Expression::ImageLoad { image, coordinate, level, .. } => {
                let Value::Texture(slot) = self.value(*image) else {
                    panic!("ImageLoad on non-texture");
                };
                let (x, y) = match self.value(*coordinate) {
                    Value::Int(c) => (c[0], c[1]),
                    Value::Uint(c) => (c[0] as i32, c[1] as i32),
                    other => panic!("ImageLoad coordinate {other:?}"),
                };
                let lod = match level.map(|l| self.value(l)) {
                    None => 0,
                    Some(Value::Int(v)) => v[0],
                    Some(Value::Uint(v)) => v[0] as i32,
                    Some(other) => panic!("ImageLoad lod {other:?}"),
                };
                let env = self.env.expect("ImageLoad requires ShaderEnv");
                Value::from(env.fetch(slot, x, y, lod))
            }
            #[cfg(feature = "native")]
            Expression::ImageQuery { image, query } => {
                let Value::Texture(slot) = self.value(*image) else {
                    panic!("ImageQuery on non-texture");
                };
                let ImageQuery::Size { level } = query else {
                    panic!("unsupported ImageQuery: {query:?}");
                };
                let lod = match level.map(|l| self.value(l)) {
                    None => 0,
                    Some(Value::Int(v)) => v[0],
                    Some(Value::Uint(v)) => v[0] as i32,
                    Some(other) => panic!("ImageQuery lod {other:?}"),
                };
                let env = self.env.expect("ImageQuery requires ShaderEnv");
                let [w, h] = env.size(slot, lod);
                Value::Uint([w, h].into_iter().collect())
            }
            #[cfg(feature = "native")]
            Expression::ImageSample { image, coordinate, level, .. } => {
                let env = self.env.expect("ImageSample requires ShaderEnv");
                assert!(
                    env.allow_non_tie_hardware_sample,
                    "hardware texture sampling (hardwareTexel / textureLod) cannot run in shader_eval; tie pixels are verified against recorded goldens"
                );
                let Value::Texture(slot) = self.value(*image) else {
                    panic!("ImageSample on non-texture");
                };
                let uv = self.value(*coordinate);
                let uv = uv.floats();
                let lod = match level {
                    SampleLevel::Exact(h) => self.value(*h).floats()[0].round() as i32,
                    SampleLevel::Zero | SampleLevel::Auto => 0,
                    other => panic!("unsupported ImageSample level: {other:?}"),
                };
                let [w, h] = env.size(slot, lod);
                let (wf, hf) = (w as f32, h as f32);
                let ux = (uv[0] - uv[0].floor()) * wf;
                let uy = (uv[1] - uv[1].floor()) * hf;
                assert!(
                    (ux - ux.round()).abs() > 1.0 / 64.0 && (uy - uy.round()).abs() > 1.0 / 64.0,
                    "hardwareTexel sample at uv={uv:?} (texel ({ux}, {uy})) is near a tie boundary; ties must be verified against recorded goldens"
                );
                let ix = (ux.floor() as i32).rem_euclid(w as i32);
                let iy = (uy.floor() as i32).rem_euclid(h as i32);
                Value::from(env.fetch(slot, ix, iy, lod))
            }
            #[cfg(not(feature = "native"))]
            Expression::ImageSample { .. } => {
                panic!("hardware texture sampling (hardwareTexel / textureLod) cannot run in shader_eval");
            }
            other => self.shader.plain(other, &|h| self.value(h)),
        }
    }

    fn local(&self, local: Handle<LocalVariable>) -> &Value {
        self.locals[local.index()].as_ref().expect("a variable of this function")
    }
}

fn select(cond: Value, accept: Value, reject: Value) -> Value {
    let Value::Bool(c) = cond else {
        panic!("select condition not bool: {cond:?}");
    };
    if c.len() == 1 {
        return if c[0] { accept } else { reject };
    }
    match (&accept, &reject) {
        (Value::Float(a), Value::Float(b)) => {
            Value::Float((0..c.len()).map(|i| if c[i] { a[i] } else { b[i] }).collect())
        }
        (Value::Int(a), Value::Int(b)) => {
            Value::Int((0..c.len()).map(|i| if c[i] { a[i] } else { b[i] }).collect())
        }
        (Value::Uint(a), Value::Uint(b)) => {
            Value::Uint((0..c.len()).map(|i| if c[i] { a[i] } else { b[i] }).collect())
        }
        (Value::Bool(a), Value::Bool(b)) => {
            Value::Bool((0..c.len()).map(|i| if c[i] { a[i] } else { b[i] }).collect())
        }
        _ => panic!("select mismatch: {accept:?} vs {reject:?}"),
    }
}

fn convert_as(val: Value, kind: ScalarKind, bitcast: bool) -> Value {
    if bitcast {
        return match (kind, val) {
            (ScalarKind::Uint, Value::Float(v)) => Value::Uint(v.iter().map(|x| x.to_bits()).collect()),
            (ScalarKind::Float, Value::Uint(v)) => Value::Float(v.iter().map(|x| f32::from_bits(*x)).collect()),
            (ScalarKind::Sint, Value::Float(v)) => Value::Int(v.iter().map(|x| x.to_bits() as i32).collect()),
            (ScalarKind::Float, Value::Int(v)) => Value::Float(v.iter().map(|x| f32::from_bits(*x as u32)).collect()),
            (ScalarKind::Uint, Value::Int(v)) => Value::Uint(v.iter().map(|x| *x as u32).collect()),
            (ScalarKind::Sint, Value::Uint(v)) => Value::Int(v.iter().map(|x| *x as i32).collect()),
            (kind, v) => panic!("bitcast {v:?} as {kind:?}"),
        };
    }
    match (kind, val) {
        (ScalarKind::Sint, Value::Float(v)) => Value::Int(v.iter().map(|v| *v as i32).collect()),
        (ScalarKind::Uint, Value::Float(v)) => Value::Uint(v.iter().map(|v| *v as u32).collect()),
        (ScalarKind::Float, Value::Int(v)) => Value::Float(v.iter().map(|v| *v as f32).collect()),
        (ScalarKind::Float, Value::Uint(v)) => Value::Float(v.iter().map(|v| *v as f32).collect()),
        (ScalarKind::Uint, Value::Int(v)) => Value::Uint(v.iter().map(|v| *v as u32).collect()),
        (ScalarKind::Sint, Value::Uint(v)) => Value::Int(v.iter().map(|v| *v as i32).collect()),
        (ScalarKind::Float, v @ Value::Float(_))
        | (ScalarKind::Sint, v @ Value::Int(_))
        | (ScalarKind::Uint, v @ Value::Uint(_))
        | (ScalarKind::Bool, v @ Value::Bool(_)) => v,
        (kind, v) => panic!("{v:?} as {kind:?}"),
    }
}

fn math(fun: MathFunction, arg: Value, more: [Option<Value>; 2]) -> Value {
    match arg {
        Value::Float(arg) => {
            if fun == MathFunction::Length {
                return Value::from(arg.iter().map(|v| v * v).sum::<f32>().sqrt());
            }
            // (a lone float beside a vector counts for each of its components)
            let at = |k: usize, i: usize| {
                let v = more[k].as_ref().expect("an argument").floats();
                v[i % v.len()]
            };
            let each = arg.iter().enumerate().map(|(i, v)| match fun {
                MathFunction::Abs => v.abs(),
                MathFunction::Min => v.min(at(0, i)),
                MathFunction::Max => v.max(at(0, i)),
                MathFunction::Clamp => v.max(at(0, i)).min(at(1, i)),
                MathFunction::Floor => v.floor(),
                MathFunction::Ceil => v.ceil(),
                MathFunction::Fract => v - v.floor(),
                MathFunction::Sqrt => v.sqrt(),
                MathFunction::Sign => if *v == 0.0 { 0.0 } else { v.signum() },
                MathFunction::Mix => {
                    let y = at(0, i);
                    let t = at(1, i);
                    v * (1.0 - t) + y * t
                }
                other => panic!("a float math function these functions do not need: {other:?}"),
            });
            Value::Float(each.collect())
        }
        Value::Int(arg) => {
            let at = |k: usize, i: usize| {
                let v = more[k].as_ref().expect("an argument").ints();
                v[i % v.len()]
            };
            let each = arg.iter().enumerate().map(|(i, v)| match fun {
                MathFunction::Abs => v.abs(),
                MathFunction::Min => (*v).min(at(0, i)),
                MathFunction::Max => (*v).max(at(0, i)),
                MathFunction::Clamp => (*v).max(at(0, i)).min(at(1, i)),
                other => panic!("an int math function these functions do not need: {other:?}"),
            });
            Value::Int(each.collect())
        }
        Value::Uint(arg) => {
            let at = |k: usize, i: usize| {
                let v = more[k].as_ref().expect("an argument").uints();
                v[i % v.len()]
            };
            let each = arg.iter().enumerate().map(|(i, v)| match fun {
                MathFunction::Min => (*v).min(at(0, i)),
                MathFunction::Max => (*v).max(at(0, i)),
                MathFunction::Clamp => (*v).max(at(0, i)).min(at(1, i)),
                other => panic!("a uint math function these functions do not need: {other:?}"),
            });
            Value::Uint(each.collect())
        }
        other => panic!("math {fun:?} on {other:?}"),
    }
}

fn binary(op: Op, left: Value, right: Value) -> Value {
    fn pairs<T: Copy, U: Copy + Default>(a: &[T], b: &[T], f: impl Fn(T, T) -> U) -> Few<U> {
        (0..a.len().max(b.len())).map(|i| f(a[i % a.len()], b[i % b.len()])).collect()
    }
    fn pairs_mixed<A: Copy, B: Copy, U: Copy + Default>(a: &[A], b: &[B], f: impl Fn(A, B) -> U) -> Few<U> {
        (0..a.len().max(b.len())).map(|i| f(a[i % a.len()], b[i % b.len()])).collect()
    }
    match (&left, &right) {
        (Value::Mat3x2(m), Value::Float(v)) if op == Op::Multiply && v.len() == 3 => {
            Value::from([
                m[0] * v[0] + m[2] * v[1] + m[4] * v[2],
                m[1] * v[0] + m[3] * v[1] + m[5] * v[2],
            ])
        }
        (Value::Float(a), Value::Float(b)) => match op {
            Op::Add => Value::Float(pairs(a, b, |a, b| a + b)),
            Op::Subtract => Value::Float(pairs(a, b, |a, b| a - b)),
            Op::Multiply => Value::Float(pairs(a, b, |a, b| a * b)),
            Op::Divide => Value::Float(pairs(a, b, |a, b| a / b)),
            Op::Less => Value::Bool(pairs(a, b, |a, b| a < b)),
            Op::LessEqual => Value::Bool(pairs(a, b, |a, b| a <= b)),
            Op::Greater => Value::Bool(pairs(a, b, |a, b| a > b)),
            Op::GreaterEqual => Value::Bool(pairs(a, b, |a, b| a >= b)),
            Op::Equal => Value::Bool(pairs(a, b, |a, b| a == b)),
            Op::NotEqual => Value::Bool(pairs(a, b, |a, b| a != b)),
            other => panic!("{other:?} of floats"),
        },
        (Value::Int(a), Value::Int(b)) => match op {
            Op::Add => Value::Int(pairs(a, b, |a, b| a.wrapping_add(b))),
            Op::Subtract => Value::Int(pairs(a, b, |a, b| a.wrapping_sub(b))),
            Op::Multiply => Value::Int(pairs(a, b, |a, b| a.wrapping_mul(b))),
            Op::Divide => Value::Int(pairs(a, b, |a, b| if b == 0 { 0 } else { a.wrapping_div(b) })),
            Op::Modulo => Value::Int(pairs(a, b, |a, b| if b == 0 { 0 } else { a.wrapping_rem(b) })),
            Op::And => Value::Int(pairs(a, b, |a, b| a & b)),
            Op::InclusiveOr => Value::Int(pairs(a, b, |a, b| a | b)),
            Op::ExclusiveOr => Value::Int(pairs(a, b, |a, b| a ^ b)),
            Op::ShiftLeft => Value::Int(pairs(a, b, |a, b| a.wrapping_shl(b as u32))),
            Op::ShiftRight => Value::Int(pairs(a, b, |a, b| a.wrapping_shr(b as u32))),
            Op::Less => Value::Bool(pairs(a, b, |a, b| a < b)),
            Op::LessEqual => Value::Bool(pairs(a, b, |a, b| a <= b)),
            Op::Greater => Value::Bool(pairs(a, b, |a, b| a > b)),
            Op::GreaterEqual => Value::Bool(pairs(a, b, |a, b| a >= b)),
            Op::Equal => Value::Bool(pairs(a, b, |a, b| a == b)),
            Op::NotEqual => Value::Bool(pairs(a, b, |a, b| a != b)),
            other => panic!("{other:?} of ints"),
        },
        (Value::Int(a), Value::Uint(b)) => match op {
            Op::ShiftLeft => Value::Int(pairs_mixed(a, b, |a, b| a.wrapping_shl(b))),
            Op::ShiftRight => Value::Int(pairs_mixed(a, b, |a, b| a.wrapping_shr(b))),
            other => panic!("{other:?} of int and uint"),
        },
        (Value::Uint(a), Value::Uint(b)) => match op {
            Op::Add => Value::Uint(pairs(a, b, |a, b| a.wrapping_add(b))),
            Op::Subtract => Value::Uint(pairs(a, b, |a, b| a.wrapping_sub(b))),
            Op::Multiply => Value::Uint(pairs(a, b, |a, b| a.wrapping_mul(b))),
            Op::Divide => Value::Uint(pairs(a, b, |a, b| if b == 0 { 0 } else { a / b })),
            Op::Modulo => Value::Uint(pairs(a, b, |a, b| if b == 0 { 0 } else { a % b })),
            Op::And => Value::Uint(pairs(a, b, |a, b| a & b)),
            Op::InclusiveOr => Value::Uint(pairs(a, b, |a, b| a | b)),
            Op::ExclusiveOr => Value::Uint(pairs(a, b, |a, b| a ^ b)),
            Op::ShiftLeft => Value::Uint(pairs(a, b, |a, b| a.wrapping_shl(b))),
            Op::ShiftRight => Value::Uint(pairs(a, b, |a, b| a.wrapping_shr(b))),
            Op::Less => Value::Bool(pairs(a, b, |a, b| a < b)),
            Op::LessEqual => Value::Bool(pairs(a, b, |a, b| a <= b)),
            Op::Greater => Value::Bool(pairs(a, b, |a, b| a > b)),
            Op::GreaterEqual => Value::Bool(pairs(a, b, |a, b| a >= b)),
            Op::Equal => Value::Bool(pairs(a, b, |a, b| a == b)),
            Op::NotEqual => Value::Bool(pairs(a, b, |a, b| a != b)),
            other => panic!("{other:?} of uints"),
        },
        (Value::Bool(a), Value::Bool(b)) => match op {
            Op::LogicalAnd | Op::And => Value::Bool(pairs(a, b, |a, b| a && b)),
            Op::LogicalOr | Op::InclusiveOr => Value::Bool(pairs(a, b, |a, b| a || b)),
            Op::Equal => Value::Bool(pairs(a, b, |a, b| a == b)),
            Op::NotEqual => Value::Bool(pairs(a, b, |a, b| a != b)),
            other => panic!("{other:?} of conditions"),
        },
        _ => panic!("{op:?} of {left:?} and {right:?}"),
    }
}
