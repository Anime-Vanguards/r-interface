//! Runs one function of uber.frag.glsl on the CPU, in single precision, for the tests that hold a shader function to its
//! Rust twin: the source is parsed by the same front end that the renderer gives it to, and the function's parsed
//! statements are carried out one by one. It knows what plain arithmetic functions need (no textures, records, loops)
//! and stops the test at anything else.
use std::collections::HashMap;
use wgpu::naga::{self, BinaryOperator as Op, Expression, Function, Handle, Literal, LocalVariable, MathFunction, ScalarKind, Statement, TypeInner, UnaryOperator};

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Float(Vec<f32>),
    Int(Vec<i32>),
    Bool(Vec<bool>),
    /// A local variable, or one component of it
    Place(Handle<LocalVariable>, Option<usize>),
}

impl From<f32> for Value {
    fn from(v: f32) -> Self {
        Value::Float(vec![v])
    }
}

impl<const N: usize> From<[f32; N]> for Value {
    fn from(v: [f32; N]) -> Self {
        Value::Float(v.to_vec())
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
            Value::Float(v) => Value::Float(vec![v[i]]),
            Value::Int(v) => Value::Int(vec![v[i]]),
            Value::Bool(v) => Value::Bool(vec![v[i]]),
            Value::Place(h, None) => Value::Place(*h, Some(i)),
            other => panic!("no components: {other:?}"),
        }
    }
    fn joined(parts: Vec<Value>) -> Value {
        let mut parts = parts.into_iter();
        let mut first = parts.next().expect("a value of at least one part");
        for part in parts {
            match (&mut first, part) {
                (Value::Float(a), Value::Float(b)) => a.extend(b),
                (Value::Int(a), Value::Int(b)) => a.extend(b),
                (Value::Bool(a), Value::Bool(b)) => a.extend(b),
                (a, b) => panic!("{a:?} with {b:?}"),
            }
        }
        first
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
        let value = self.call(name, args);
        assert_eq!(value.floats().len(), 1, "{name} gives one float");
        value.floats()[0]
    }

    fn run(&self, function: &Function, args: Vec<Value>) -> Option<Value> {
        let mut frame = Frame { shader: self, function, args, locals: HashMap::new(), known: HashMap::new() };
        for (handle, local) in function.local_variables.iter() {
            let value = match local.init {
                Some(init) => frame.value(init),
                None => self.zero(local.ty),
            };
            frame.locals.insert(handle, value);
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
            ScalarKind::Float => Value::Float(vec![0.0; size]),
            ScalarKind::Sint => Value::Int(vec![0; size]),
            ScalarKind::Bool => Value::Bool(vec![false; size]),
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
    locals: HashMap<Handle<LocalVariable>, Value>,
    /// The expressions the statements so far have worked out
    known: HashMap<Handle<Expression>, Value>,
}

impl Frame<'_> {
    fn block(&mut self, block: &naga::Block) -> Flow {
        for statement in block.iter() {
            match statement {
                Statement::Emit(range) => {
                    for handle in range.clone() {
                        let value = self.value(handle);
                        self.known.insert(handle, value);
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
                            self.locals.insert(local, value);
                        }
                        Value::Place(local, Some(i)) => match (self.locals.get_mut(&local), value) {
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
                        self.known.insert(*result, value);
                    }
                }
                other => panic!("a statement these functions do not need: {other:?}"),
            }
        }
        Flow::On
    }

    fn value(&self, handle: Handle<Expression>) -> Value {
        if let Some(value) = self.known.get(&handle) {
            return value.clone();
        }
        match &self.function.expressions[handle] {
            Expression::Constant(constant) => self.constant(self.shader.0.constants[*constant].init),
            Expression::FunctionArgument(i) => self.args[*i as usize].clone(),
            Expression::LocalVariable(local) => Value::Place(*local, None),
            Expression::Load { pointer } => match self.value(*pointer) {
                Value::Place(local, None) => self.locals[&local].clone(),
                Value::Place(local, Some(i)) => self.locals[&local].component(i),
                other => panic!("a load from {other:?}"),
            },
            other => self.plain(other, &|h| self.value(h)),
        }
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
                Literal::F32(v) => Value::Float(vec![v]),
                Literal::AbstractFloat(v) | Literal::F64(v) => Value::Float(vec![v as f32]),
                Literal::I32(v) => Value::Int(vec![v]),
                Literal::AbstractInt(v) => Value::Int(vec![v as i32]),
                Literal::Bool(v) => Value::Bool(vec![v]),
                other => panic!("a literal these functions do not need: {other:?}"),
            },
            Expression::ZeroValue(ty) => self.shader.zero(*ty),
            Expression::Compose { components, .. } => Value::joined(components.iter().map(|c| value(*c)).collect()),
            Expression::Splat { size, value: v } => Value::joined(vec![value(*v); *size as usize]),
            Expression::Swizzle { size, vector, pattern } => {
                let vector = value(*vector);
                Value::joined(pattern[..*size as usize].iter().map(|c| vector.component(*c as usize)).collect())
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
                (UnaryOperator::Negate, Value::Float(v)) => Value::Float(v.into_iter().map(|v| -v).collect()),
                (UnaryOperator::Negate, Value::Int(v)) => Value::Int(v.into_iter().map(|v| -v).collect()),
                (UnaryOperator::LogicalNot, Value::Bool(v)) => Value::Bool(v.into_iter().map(|v| !v).collect()),
                (op, v) => panic!("{op:?} of {v:?}"),
            },
            Expression::Binary { op, left, right } => binary(*op, value(*left), value(*right)),
            Expression::As { expr, kind, .. } => match (kind, value(*expr)) {
                (ScalarKind::Sint, Value::Float(v)) => Value::Int(v.into_iter().map(|v| v as i32).collect()),
                (ScalarKind::Float, Value::Int(v)) => Value::Float(v.into_iter().map(|v| v as f32).collect()),
                (ScalarKind::Float, v @ Value::Float(_)) | (ScalarKind::Sint, v @ Value::Int(_)) => v,
                (kind, v) => panic!("{v:?} as {kind:?}"),
            },
            Expression::Math { fun, arg, arg1, arg2, .. } => {
                let more = [arg1, arg2].into_iter().flatten().map(|h| value(*h)).collect::<Vec<_>>();
                math(*fun, value(*arg), &more)
            }
            other => panic!("an expression these functions do not need: {other:?}"),
        }
    }
}

fn math(fun: MathFunction, arg: Value, more: &[Value]) -> Value {
    let arg = arg.floats().to_vec();
    if fun == MathFunction::Length {
        return Value::Float(vec![arg.iter().map(|v| v * v).sum::<f32>().sqrt()]);
    }
    // (a lone float beside a vector counts for each of its components)
    let at = |k: usize, i: usize| {
        let v = more[k].floats();
        v[i % v.len()]
    };
    let each = arg.iter().enumerate().map(|(i, v)| match fun {
        MathFunction::Abs => v.abs(),
        MathFunction::Min => v.min(at(0, i)),
        MathFunction::Max => v.max(at(0, i)),
        MathFunction::Clamp => v.max(at(0, i)).min(at(1, i)),
        MathFunction::Floor => v.floor(),
        MathFunction::Sqrt => v.sqrt(),
        other => panic!("a function these functions do not need: {other:?}"),
    });
    Value::Float(each.collect())
}

fn binary(op: Op, left: Value, right: Value) -> Value {
    fn pairs<T: Copy, U>(a: &[T], b: &[T], f: impl Fn(T, T) -> U) -> Vec<U> {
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
            Op::And => Value::Int(pairs(a, b, |a, b| a & b)),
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
