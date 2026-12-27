//! Runs one function of uber.frag.glsl on the CPU, in single precision, for the tests that hold a shader function to its
//! Rust twin: the source is parsed by the same front end that the renderer gives it to, and the function's parsed
//! statements are carried out one by one. It knows what plain arithmetic functions need (no textures, records, loops)
//! and stops the test at anything else.
use std::ops::{Deref, DerefMut};
use wgpu::naga::{self, BinaryOperator as Op, Expression, Function, Handle, Literal, LocalVariable, MathFunction, ScalarKind, Statement, TypeInner, UnaryOperator};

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

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Float(Few<f32>),
    Int(Few<i32>),
    Bool(Few<bool>),
    /// A local variable, or one component of it
    Place(Handle<LocalVariable>, Option<usize>),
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
            Value::Bool(v) => Value::Bool(Few::one(v[i])),
            Value::Place(h, None) => Value::Place(*h, Some(i)),
            other => panic!("no components: {other:?}"),
        }
    }
    fn joined(parts: impl IntoIterator<Item = Value>) -> Value {
        fn after<T: Copy + Default>(a: &Few<T>, b: &Few<T>) -> Few<T> {
            a.iter().chain(b.iter()).copied().collect()
        }
        let joined = parts.into_iter().reduce(|a, b| match (&a, &b) {
            (Value::Float(a), Value::Float(b)) => Value::Float(after(a, b)),
            (Value::Int(a), Value::Int(b)) => Value::Int(after(a, b)),
            (Value::Bool(a), Value::Bool(b)) => Value::Bool(after(a, b)),
            (a, b) => panic!("{a:?} with {b:?}"),
        });
        joined.expect("a value of at least one part")
    }
}

pub struct Shader(naga::Module);

impl Shader {
    /// The fragment shader as it draws every kind
    pub fn fragment() -> Self {
        let options = naga::front::glsl::Options { stage: naga::ShaderStage::Fragment, defines: Default::default() };
        let source = include_str!("shaders/uber.frag.glsl");
        let module = naga::front::glsl::Frontend::default().parse(&options, source);
        Self(module.unwrap_or_else(|error| panic!("{}", error.emit_to_string(source))))
    }

    /// What the function `name` gives for `args`
    pub fn call(&self, name: &str, args: &[Value]) -> Value {
        let found = self.0.functions.iter().find(|(_, f)| f.name.as_deref() == Some(name));
        let (_, function) = found.unwrap_or_else(|| panic!("the shader has no function {name}"));
        assert_eq!(function.arguments.len(), args.len(), "{name}'s arguments");
        self.run(function, args.to_vec()).expect("a function that gives a value")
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

    fn run(&self, function: &Function, args: Vec<Value>) -> Option<Value> {
        let mut frame = Frame { shader: self, function, args, locals: vec![None; function.local_variables.len()], known: vec![None; function.expressions.len()] };
        for (handle, local) in function.local_variables.iter() {
            let value = match local.init {
                Some(init) => frame.value(init),
                None => self.zero(local.ty),
            };
            frame.locals[handle.index()] = Some(value);
        }
        match frame.block(&function.body) {
            Flow::Return(value) => value,
            Flow::On => None,
        }
    }

    fn zero(&self, ty: Handle<naga::Type>) -> Value {
        let (scalar, size) = match self.0.types[ty].inner {
            TypeInner::Scalar(scalar) => (scalar, 1),
            TypeInner::Vector { size, scalar } => (scalar, size as usize),
            ref other => panic!("a variable of {other:?}"),
        };
        match scalar.kind {
            ScalarKind::Float => Value::Float(Few::all(0.0, size)),
            ScalarKind::Sint => Value::Int(Few::all(0, size)),
            ScalarKind::Bool => Value::Bool(Few::all(false, size)),
            other => panic!("a variable of {other:?}"),
        }
    }
}

enum Flow {
    On,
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
}

impl Frame<'_> {
    fn block(&mut self, block: &naga::Block) -> Flow {
        for statement in block.iter() {
            match statement {
                Statement::Emit(range) => {
                    for handle in range.clone() {
                        let value = self.value(handle);
                        self.known[handle.index()] = Some(value);
                    }
                }
                Statement::Block(inner) => {
                    if let Flow::Return(value) = self.block(inner) {
                        return Flow::Return(value);
                    }
                }
                Statement::If { condition, accept, reject } => {
                    let taken = if self.value(*condition).truth() { accept } else { reject };
                    if let Flow::Return(value) = self.block(taken) {
                        return Flow::Return(value);
                    }
                }
                Statement::Return { value } => return Flow::Return(value.map(|value| self.value(value))),
                Statement::Store { pointer, value } => {
                    let value = self.value(*value);
                    match self.value(*pointer) {
                        Value::Place(local, None) => {
                            self.locals[local.index()] = Some(value);
                        }
                        Value::Place(local, Some(i)) => match (self.locals[local.index()].as_mut(), value) {
                            (Some(Value::Float(to)), Value::Float(from)) => to[i] = from[0],
                            (to, from) => panic!("{from:?} into a part of {to:?}"),
                        },
                        other => panic!("a store into {other:?}"),
                    }
                }
                Statement::Call { function, arguments, result } => {
                    let args = arguments.iter().map(|a| self.value(*a)).collect();
                    let value = self.shader.run(&self.shader.0.functions[*function], args);
                    if let (Some(result), Some(value)) = (result, value) {
                        self.known[result.index()] = Some(value);
                    }
                }
                other => panic!("a statement these functions do not need: {other:?}"),
            }
        }
        Flow::On
    }

    fn value(&self, handle: Handle<Expression>) -> Value {
        if let Some(value) = self.known[handle.index()] {
            return value;
        }
        match &self.function.expressions[handle] {
            Expression::Constant(constant) => self.constant(self.shader.0.constants[*constant].init),
            Expression::FunctionArgument(i) => self.args[*i as usize],
            Expression::LocalVariable(local) => Value::Place(*local, None),
            Expression::Load { pointer } => match self.value(*pointer) {
                Value::Place(local, None) => self.local(local),
                Value::Place(local, Some(i)) => self.local(local).component(i),
                other => panic!("a load from {other:?}"),
            },
            other => self.plain(other, &|h| self.value(h)),
        }
    }

    fn local(&self, local: Handle<LocalVariable>) -> Value {
        self.locals[local.index()].expect("a variable of this function")
    }

    /// A constant's value, from the expressions outside every function
    fn constant(&self, handle: Handle<Expression>) -> Value {
        match &self.shader.0.global_expressions[handle] {
            Expression::Constant(constant) => self.constant(self.shader.0.constants[*constant].init),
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
                // (how far a shift goes)
                Literal::U32(v) => Value::Int(Few::one(v as i32)),
                Literal::Bool(v) => Value::Bool(Few::one(v)),
                other => panic!("a literal these functions do not need: {other:?}"),
            },
            Expression::ZeroValue(ty) => self.shader.zero(*ty),
            Expression::Compose { components, .. } => Value::joined(components.iter().map(|c| value(*c))),
            Expression::Splat { size, value: v } => Value::joined(std::iter::repeat_n(value(*v), *size as usize)),
            Expression::Swizzle { size, vector, pattern } => {
                let vector = value(*vector);
                Value::joined(pattern[..*size as usize].iter().map(|c| vector.component(*c as usize)))
            }
            Expression::AccessIndex { base, index } => value(*base).component(*index as usize),
            Expression::Access { base, index } => match value(*index) {
                Value::Int(i) => value(*base).component(i[0] as usize),
                other => panic!("an index of {other:?}"),
            },
            Expression::Select { condition, accept, reject } => {
                if value(*condition).truth() {
                    value(*accept)
                } else {
                    value(*reject)
                }
            }
            Expression::Unary { op, expr } => match (op, value(*expr)) {
                (UnaryOperator::Negate, Value::Float(v)) => Value::Float(v.iter().map(|v| -v).collect()),
                (UnaryOperator::Negate, Value::Int(v)) => Value::Int(v.iter().map(|v| -v).collect()),
                (UnaryOperator::LogicalNot, Value::Bool(v)) => Value::Bool(v.iter().map(|v| !v).collect()),
                (op, v) => panic!("{op:?} of {v:?}"),
            },
            Expression::Binary { op, left, right } => binary(*op, value(*left), value(*right)),
            Expression::As { expr, kind, .. } => match (kind, value(*expr)) {
                (ScalarKind::Sint, Value::Float(v)) => Value::Int(v.iter().map(|v| *v as i32).collect()),
                (ScalarKind::Float, Value::Int(v)) => Value::Float(v.iter().map(|v| *v as f32).collect()),
                (ScalarKind::Float, v @ Value::Float(_)) | (ScalarKind::Sint | ScalarKind::Uint, v @ Value::Int(_)) => v,
                (kind, v) => panic!("{v:?} as {kind:?}"),
            },
            Expression::Math { fun, arg, arg1, arg2, .. } => {
                let more = [arg1, arg2].map(|h| h.map(value));
                math(*fun, value(*arg), more)
            }
            other => panic!("an expression these functions do not need: {other:?}"),
        }
    }
}

fn math(fun: MathFunction, arg: Value, more: [Option<Value>; 2]) -> Value {
    let arg = arg.floats();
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
        MathFunction::Sqrt => v.sqrt(),
        MathFunction::Sign => if *v == 0.0 { 0.0 } else { v.signum() },
        other => panic!("a function these functions do not need: {other:?}"),
    });
    Value::Float(each.collect())
}

fn binary(op: Op, left: Value, right: Value) -> Value {
    fn pairs<T: Copy, U: Copy + Default>(a: &[T], b: &[T], f: impl Fn(T, T) -> U) -> Few<U> {
        (0..a.len().max(b.len())).map(|i| f(a[i % a.len()], b[i % b.len()])).collect()
    }
    match (&left, &right) {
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
            Op::Add => Value::Int(pairs(a, b, |a, b| a + b)),
            Op::Subtract => Value::Int(pairs(a, b, |a, b| a - b)),
            Op::Multiply => Value::Int(pairs(a, b, |a, b| a * b)),
            Op::And => Value::Int(pairs(a, b, |a, b| a & b)),
            Op::ShiftRight => Value::Int(pairs(a, b, |a, b| a >> b)),
            Op::Less => Value::Bool(pairs(a, b, |a, b| a < b)),
            Op::LessEqual => Value::Bool(pairs(a, b, |a, b| a <= b)),
            Op::GreaterEqual => Value::Bool(pairs(a, b, |a, b| a >= b)),
            Op::Equal => Value::Bool(pairs(a, b, |a, b| a == b)),
            Op::NotEqual => Value::Bool(pairs(a, b, |a, b| a != b)),
            other => panic!("{other:?} of whole numbers"),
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
