//! 算式的求值：数和日期怎样一起算。

use super::{Fault, Formula, Func, Step};
use crate::dates;
use crate::fields::Worth;
use crate::numbers::Numbers;

/// 算式要用到的外面的数。
pub(super) trait World {
    fn topic(&self, name: &str) -> Result<Worth, Fault>;
    /// 属性：`None` 是写公式的主题自己。
    fn field(&self, topic: Option<&str>, name: &str) -> Result<Worth, Fault>;
    fn children(&self) -> Result<Vec<Worth>, Fault>;
    fn child_fields(&self, name: &str) -> Vec<Worth>;
    fn sums(&self) -> Numbers;
}

impl Formula {
    pub(super) fn run(&self, world: &dyn World) -> Result<Worth, Fault> {
        let mut stack: Vec<Worth> = Vec::new();
        for step in &self.0 {
            let value = match step {
                Step::Number(v) => Worth::Number(*v),
                Step::Topic(name) => world.topic(name)?,
                Step::Field(name) => world.field(None, name)?,
                Step::TopicField(topic, name) => world.field(Some(topic), name)?,
                Step::CallField(f, name) => f.call(&world.child_fields(name))?,
                Step::Day(day) => Worth::Day(*day as f64),
                Step::Today => Worth::Day(dates::today() as f64),
                Step::Cost => Worth::Number(world.sums().cost.unwrap_or(0.0)),
                Step::Hours => Worth::Number(world.sums().hours.unwrap_or(0.0)),
                Step::Negate => {
                    let v = stack.pop().ok_or(Fault::Syntax)?;
                    Worth::Number(-only_number(v)?)
                }
                Step::Percent => {
                    let v = stack.pop().ok_or(Fault::Syntax)?;
                    Worth::Number(only_number(v)? / 100.0)
                }
                Step::Binary(op) => {
                    let b = stack.pop().ok_or(Fault::Syntax)?;
                    let a = stack.pop().ok_or(Fault::Syntax)?;
                    binary(*op, a, b)?
                }
                Step::Call(f, 0) => f.call(&world.children()?)?,
                Step::Call(f, given) => {
                    let at = stack.len().checked_sub(*given).ok_or(Fault::Syntax)?;
                    f.call(&stack.split_off(at))?
                }
            };
            if !value.number().is_finite() {
                return Err(Fault::Syntax);
            }
            stack.push(value);
        }
        stack.pop().ok_or(Fault::Syntax)
    }
}

fn only_number(value: Worth) -> Result<f64, Fault> {
    match value {
        Worth::Number(v) => Ok(v),
        Worth::Day(_) => Err(Fault::Dates),
    }
}

fn binary(op: char, a: Worth, b: Worth) -> Result<Worth, Fault> {
    use Worth::{Day, Number};
    Ok(match (op, a, b) {
        ('+', Day(a), Number(b)) | ('+', Number(a), Day(b)) => Day(a + b),
        ('-', Day(a), Number(b)) => Day(a - b),
        ('-', Day(a), Day(b)) => Number(a - b),
        (_, Number(a), Number(b)) => Number(match op {
            '+' => a + b,
            '-' => a - b,
            '*' => a * b,
            _ if b == 0.0 => return Err(Fault::DivideByZero),
            _ => a / b,
        }),
        _ => return Err(Fault::Dates),
    })
}

impl Func {
    fn call(self, values: &[Worth]) -> Result<Worth, Fault> {
        let days = values.iter().filter(|v| matches!(v, Worth::Day(_)));
        let days = days.count();
        // 最早、最晚的日期有意义，日期相加没有；日期和数也不能混着比。
        let fine = match self {
            Func::Count => true,
            Func::Max | Func::Min => days == 0 || days == values.len(),
            _ => days == 0,
        };
        if !fine {
            return Err(Fault::Dates);
        }
        let mut numbers = values.iter().map(|v| v.number());
        let value = match self {
            Func::Sum => numbers.sum(),
            Func::Count => return Ok(Worth::Number(values.len() as f64)),
            // 一个数也没有时没有平均、最大可言。
            Func::Average if values.is_empty() => return Err(Fault::DivideByZero),
            Func::Average => numbers.sum::<f64>() / values.len() as f64,
            Func::Max => numbers.reduce(f64::max).unwrap_or(0.0),
            Func::Min => numbers.reduce(f64::min).unwrap_or(0.0),
            Func::Round => {
                let value = numbers.next().unwrap_or(0.0);
                let places = numbers.next().unwrap_or(0.0).clamp(0.0, 9.0) as i32;
                let scale = 10f64.powi(places);
                (value * scale).round() / scale
            }
        };
        Ok(if days > 0 {
            Worth::Day(value)
        } else {
            Worth::Number(value)
        })
    }
}
