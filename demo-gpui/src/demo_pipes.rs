use std::sync::{Arc, OnceLock};

use rangular::expr::{EvalError, PipeRegistry};
use rangular::host::Value;

pub fn demo_pipes() -> Arc<PipeRegistry> {
    static PIPES: OnceLock<Arc<PipeRegistry>> = OnceLock::new();
    Arc::clone(PIPES.get_or_init(|| {
        let mut reg = PipeRegistry::with_builtins();
        reg.register("crab", pipe_crab);
        Arc::new(reg)
    }))
}

fn pipe_crab(value: &Value, args: &[Value]) -> Result<Value, EvalError> {
    if !args.is_empty() {
        return Err(EvalError::TypeMismatch("crab pipe args"));
    }
    let text = match value {
        Value::Str(s) => s.clone(),
        Value::Num(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::List(items) => {
            let mut parts = Vec::with_capacity(items.len());
            for item in items {
                match item {
                    Value::Str(s) => parts.push(s.as_str()),
                    _ => return Err(EvalError::TypeMismatch("crab pipe list")),
                }
            }
            parts.join(", ")
        }
        Value::Event(_) | Value::Unit => {
            return Err(EvalError::TypeMismatch("crab pipe"));
        }
    };
    Ok(Value::Str(format!("{text} 🦀")))
}
