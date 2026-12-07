//! Expressions: parsed once into a tree, evaluated against a [`Scope`].
//!
//! Operators, lowest precedence first: `OR ||`, `XOR ^^`, `AND &&`, comparisons
//! (`== != <= >= < > EQ NE LE GE LT GT`), `+ -`, `* / %`, `^` (right associative).
//! Word operators need spaces around them. Values are text; arithmetic needs finite numbers
//! and reports anything else as an error instead of guessing.

use crate::halt::Halt;
use crate::syntax::split_arguments;
use crate::value::{condition_number, finite_number, format_number, format_single, parse_number};
use async_trait::async_trait;
use std::future::Future;
use std::pin::Pin;

const MAX_DEPTH: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    /// Could not be parsed; evaluating it reports the message.
    Invalid(String),
    /// A quoted literal.
    Text(String),
    /// A numeric literal, kept as written.
    Number(String),
    Sign {
        negative: bool,
        operand: Box<Expr>,
    },
    Binary {
        op: &'static str,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    /// A variable (`#Name.Field`) or a bare word.
    Name(String),
    /// `name(arguments)`: a math or cloud-mapping function.
    Call {
        text: String,
        name: String,
        arguments: Vec<Expr>,
    },
}

const PRECEDENCE: [&[&str]; 7] = [
    &["OR", "||"],
    &["XOR", "^^"],
    &["AND", "&&"],
    &[
        "==", "!=", "<=", ">=", "EQ", "NE", "LE", "GE", "LT", "GT", "<", ">",
    ],
    &["+", "-"],
    &["*", "/", "%"],
    &["^"],
];

/// Parse an expression. Never fails: problems become [`Expr::Invalid`] nodes so that they are
/// reported only when that part is evaluated.
pub fn parse(text: &str) -> Expr {
    parse_at(text, 0)
}

fn invalid(message: &str) -> Expr {
    Expr::Invalid(message.to_string())
}

fn parse_at(text: &str, depth: usize) -> Expr {
    let chars: Vec<char> = text.trim().chars().collect();
    if chars.is_empty() {
        return invalid("Expression is empty or has a missing operand.");
    }
    if depth > MAX_DEPTH {
        return invalid("Expression is nested too deeply.");
    }
    if let Some(problem) = check_delimiters(&chars) {
        return invalid(problem);
    }
    for operators in PRECEDENCE {
        if let Some((split, op)) = find_split(&chars, operators) {
            let left: String = chars[..split].iter().collect();
            let right: String = chars[split + op.len()..].iter().collect();
            return Expr::Binary {
                op,
                left: Box::new(parse_at(&left, depth + 1)),
                right: Box::new(parse_at(&right, depth + 1)),
            };
        }
    }
    parse_atom(&chars, depth)
}

fn check_delimiters(chars: &[char]) -> Option<&'static str> {
    let mut stack: Vec<char> = Vec::new();
    let mut quote: Option<char> = None;
    for &ch in chars {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '\'' | '"' => quote = Some(ch),
            '(' | '[' => stack.push(ch),
            ')' | ']' => {
                let expected = if ch == ')' { '(' } else { '[' };
                if stack.pop() != Some(expected) {
                    return Some("Expression has mismatched delimiters.");
                }
            }
            _ => {}
        }
    }
    if !stack.is_empty() || quote.is_some() {
        return Some("Expression has an unclosed delimiter or string.");
    }
    None
}

fn matches_at(chars: &[char], at: usize, op: &str) -> bool {
    let mut index = at;
    for expected in op.chars() {
        match chars.get(index) {
            Some(ch) if ch.eq_ignore_ascii_case(&expected) => index += 1,
            _ => return false,
        }
    }
    true
}

/// The top-level operator to split at: the rightmost of this precedence (the leftmost for
/// `^`), so that `-` and `/` associate to the left.
fn find_split(chars: &[char], operators: &[&'static str]) -> Option<(usize, &'static str)> {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut found: Option<(usize, &'static str)> = None;
    let mut at = 0usize;
    while at < chars.len() {
        let ch = chars[at];
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            at += 1;
            continue;
        }
        match ch {
            '\'' | '"' => {
                quote = Some(ch);
                at += 1;
                continue;
            }
            '(' | '[' => {
                depth += 1;
                at += 1;
                continue;
            }
            ')' | ']' => {
                depth -= 1;
                at += 1;
                continue;
            }
            _ => {}
        }
        if depth != 0 {
            at += 1;
            continue;
        }
        for &op in operators {
            if !matches_at(chars, at, op) {
                continue;
            }
            let length = op.chars().count();
            let word = op.starts_with(|c: char| c.is_ascii_alphabetic());
            if word
                && (at == 0
                    || !chars[at - 1].is_whitespace()
                    || at + length == chars.len()
                    || !chars[at + length].is_whitespace())
            {
                continue;
            }
            if (op == "<" || op == ">") && chars.get(at + 1) == Some(&'=') {
                continue;
            }
            // The operand on the left, without surrounding spaces.
            let Some(first) = chars[..at].iter().position(|c| !c.is_whitespace()) else {
                continue;
            };
            let last = chars[..at]
                .iter()
                .rposition(|c| !c.is_whitespace())
                .unwrap_or(first);
            if op == "-" || op == "+" {
                let back = chars[last];
                let unary = "+-*/%^<>=,".contains(back)
                    || ((back == 'e' || back == 'E')
                        && last > first
                        && chars[last - 1].is_ascii_digit());
                if unary {
                    continue;
                }
            }
            found = Some((at, op));
            at += length - 1;
            break;
        }
        if matches!(found, Some((_, "^"))) {
            break;
        }
        at += 1;
    }
    found
}

fn is_name(text: &str) -> bool {
    let mut chars = text.chars();
    match chars.next() {
        Some('#') => match chars.next() {
            Some(c) if c.is_ascii_alphanumeric() || c == '_' => {}
            _ => return false,
        },
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    // After a dot a part may be a variable of its own: `#Tray.#N.X` is item `#N` of `#Tray`.
    let mut previous = ' ';
    let mut index_start = false;
    for c in chars {
        let ok = match c {
            '#' => previous == '.',
            _ if index_start => c.is_ascii_alphabetic() || c == '_',
            _ => c.is_ascii_alphanumeric() || c == '_' || c == '.',
        };
        if !ok {
            return false;
        }
        index_start = c == '#';
        previous = c;
    }
    !index_start
}

/// `#?name(...)`: the function name when the text has that shape.
fn call_name(text: &str) -> Option<&str> {
    if !text.ends_with(')') {
        return None;
    }
    let open = text.find('(')?;
    let head = text[..open].strip_prefix('#').unwrap_or(&text[..open]);
    let name = head.trim_end();
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return None,
    }
    if chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        Some(name)
    } else {
        None
    }
}

fn parse_atom(chars: &[char], depth: usize) -> Expr {
    let first = chars[0];
    let last = chars[chars.len() - 1];
    let text: String = chars.iter().collect();
    if chars.len() >= 2 && (first == '"' || first == '\'') && last == first {
        if chars[1..].iter().position(|c| *c == first) != Some(chars.len() - 2) {
            return invalid("Unexpected text after a string literal.");
        }
        return Expr::Text(chars[1..chars.len() - 1].iter().collect());
    }
    if chars.len() >= 2 && ((first == '[' && last == ']') || (first == '(' && last == ')')) {
        let inner: String = chars[1..chars.len() - 1].iter().collect();
        return parse_at(&inner, depth + 1);
    }
    let number = parse_number(&text);
    if (first == '-' || first == '+') && number.is_none() {
        let rest: String = chars[1..].iter().collect();
        return Expr::Sign {
            negative: first == '-',
            operand: Box::new(parse_at(&rest, depth + 1)),
        };
    }
    if let Some(number) = number {
        if !number.is_finite() {
            return invalid("Numeric literal is not finite.");
        }
        return Expr::Number(text);
    }
    if is_name(&text) {
        return Expr::Name(text);
    }
    if let Some(name) = call_name(&text) {
        let open = text.find('(').unwrap_or(0);
        let close = text.rfind(')').unwrap_or(text.len());
        let inside = text.get(open + 1..close).unwrap_or("");
        let arguments = split_arguments(inside)
            .iter()
            .map(|argument| parse_at(argument, depth + 1))
            .collect();
        return Expr::Call {
            name: name.to_string(),
            arguments,
            text,
        };
    }
    Expr::Invalid(format!("Malformed expression '{text}'."))
}

/// What an expression is evaluated against.
#[async_trait]
pub trait Scope: Send {
    /// Text of a variable; the name itself (without `#`) when it does not exist.
    fn value_of(&mut self, name: &str) -> String;

    /// Run a cloud-mapping function (`name` is lower case, arguments already evaluated).
    async fn call_cloud(
        &mut self,
        name: &str,
        display: &str,
        arguments: Vec<String>,
    ) -> Result<String, Halt>;
}

pub type EvalFuture<'a> = Pin<Box<dyn Future<Output = Result<String, Halt>> + Send + 'a>>;

/// Evaluate an expression to its text.
pub fn eval<'a>(expr: &'a Expr, scope: &'a mut dyn Scope) -> EvalFuture<'a> {
    Box::pin(async move {
        match expr {
            Expr::Invalid(message) => Err(Halt::Error(message.clone())),
            Expr::Text(text) => Ok(text.clone()),
            Expr::Number(text) => Ok(text.clone()),
            Expr::Sign { negative, operand } => {
                let value = eval(operand, scope).await?;
                let number = finite_number(&value, "Unary operator")?;
                Ok(format_number(if *negative { -number } else { number }))
            }
            Expr::Binary { op, left, right } => {
                let left = eval(left, scope).await?;
                let or = *op == "OR" || *op == "||";
                let and = *op == "AND" || *op == "&&";
                // A decided guard does not evaluate the other side.
                if or && finite_number(condition_number(&left), "OR")? != 0.0 {
                    return Ok("1".to_string());
                }
                if and && finite_number(condition_number(&left), "AND")? == 0.0 {
                    return Ok("0".to_string());
                }
                let right = eval(right, scope).await?;
                Ok(apply(op, &left, &right)?)
            }
            Expr::Name(name) => {
                let value = scope.value_of(name);
                if parse_number(&value).is_some_and(|n| !n.is_finite()) {
                    return Err(Halt::Error(
                        "Variable or function resolved to a non-finite value.".to_string(),
                    ));
                }
                Ok(value)
            }
            Expr::Call {
                text,
                name,
                arguments,
            } => eval_call(text, name, arguments, scope).await,
        }
    })
}

fn apply(op: &'static str, left: &str, right: &str) -> Result<String, String> {
    let equality = matches!(op, "==" | "EQ" | "!=" | "NE");
    let logical = matches!(op, "OR" | "||" | "AND" | "&&" | "XOR" | "^^");
    let (a, b) = if equality || logical {
        (
            parse_number(condition_number(left)),
            parse_number(condition_number(right)),
        )
    } else {
        (parse_number(left), parse_number(right))
    };
    if !equality {
        let finite = a.is_some_and(f64::is_finite) && b.is_some_and(f64::is_finite);
        if !finite {
            return Err(format!("Operator {op} requires finite numeric operands."));
        }
    }
    let equal = match (a, b) {
        (Some(a), Some(b)) => a == b,
        _ => left == right,
    };
    let a = a.unwrap_or(0.0);
    let b = b.unwrap_or(0.0);
    let flag = |value: bool| if value { 1.0 } else { 0.0 };
    let result = match op {
        "OR" | "||" => flag(a != 0.0 || b != 0.0),
        "XOR" | "^^" => flag((a != 0.0) != (b != 0.0)),
        "AND" | "&&" => flag(a != 0.0 && b != 0.0),
        "==" | "EQ" => flag(equal),
        "!=" | "NE" => flag(!equal),
        "<" | "LT" => flag(a < b),
        ">" | "GT" => flag(a > b),
        "<=" | "LE" => flag(a <= b),
        ">=" | "GE" => flag(a >= b),
        "+" => a + b,
        "-" => a - b,
        "*" => a * b,
        "/" | "%" => {
            if b == 0.0 {
                return Err("Division or modulo by zero.".to_string());
            }
            if op == "/" {
                a / b
            } else {
                a % b
            }
        }
        "^" => a.powf(b),
        _ => f64::NAN,
    };
    if !result.is_finite() {
        return Err("Expression produced a non-finite result.".to_string());
    }
    Ok(format_number(result))
}

/// Built-in functions: name, minimum and maximum argument count.
pub const MATH_FUNCTIONS: [(&str, usize, usize); 16] = [
    ("sin", 1, 1),
    ("cos", 1, 1),
    ("tan", 1, 1),
    ("atan", 1, 1),
    ("atan2", 2, 2),
    ("sqrt", 1, 1),
    ("abs", 1, 1),
    ("round", 1, 1),
    ("floor", 1, 1),
    ("ceil", 1, 1),
    ("min", 2, 2),
    ("max", 2, 2),
    ("pow", 2, 2),
    ("log", 1, 1),
    ("log10", 1, 1),
    ("exp", 1, 1),
];

/// Cloud-mapping functions (provided by an extension): name, minimum and maximum arguments.
pub const CLOUD_FUNCTIONS: [(&str, usize, usize); 25] = [
    ("cloudpointaddcalibration", 6, 8),
    ("cloudpointtransformx", 3, 4),
    ("cloudpointtransformy", 3, 4),
    ("cloudpointtransformz", 3, 4),
    ("cloudpointgetconfidence", 3, 4),
    ("cloudpointgeterror", 3, 4),
    ("cloudpointgetcount", 0, 0),
    ("cloudpointisvalid", 0, 0),
    ("cloudpointclear", 0, 0),
    ("cloudpointbuildgrid", 0, 1),
    ("cloudpointvalidate", 0, 1),
    ("cloudpointsave", 0, 1),
    ("cloudpointload", 0, 1),
    ("cloudpointexport", 0, 1),
    ("cloudpointimport", 0, 1),
    ("cloudpointremove", 1, 1),
    ("cloudpointupdate", 7, 8),
    ("cloudpointgetimagex", 1, 1),
    ("cloudpointgetimagey", 1, 1),
    ("cloudpointgetimagez", 1, 1),
    ("cloudpointgetrealx", 1, 1),
    ("cloudpointgetrealy", 1, 1),
    ("cloudpointgetrealz", 1, 1),
    ("cloudpointgetpointconfidence", 1, 1),
    ("cloudpointgetpointerror", 1, 1),
];

/// True for a function an expression knows by itself (math and cloud mapping). In an
/// expression these come before a `FUNCTION` of the same name.
pub fn is_expression_function(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    MATH_FUNCTIONS
        .iter()
        .chain(CLOUD_FUNCTIONS.iter())
        .any(|(known, _, _)| *known == lower)
}

/// True for arguments of cloud functions that are text (file or variable names, labels).
pub fn cloud_text_argument(function: &str, index: usize) -> bool {
    matches!(
        function,
        "cloudpointsave" | "cloudpointload" | "cloudpointexport" | "cloudpointimport"
    ) || (function == "cloudpointaddcalibration" && index == 7)
}

async fn eval_call(
    text: &str,
    name: &str,
    arguments: &[Expr],
    scope: &mut dyn Scope,
) -> Result<String, Halt> {
    let lower = name.to_ascii_lowercase();
    let arity = MATH_FUNCTIONS
        .iter()
        .chain(CLOUD_FUNCTIONS.iter())
        .find(|(known, _, _)| *known == lower);
    let Some(&(_, minimum, maximum)) = arity else {
        return Err(Halt::Error(format!(
            "Unknown expression function '{name}'."
        )));
    };
    if arguments.len() < minimum || arguments.len() > maximum {
        return Err(Halt::Error(format!(
            "Function {name} expects {minimum} to {maximum} arguments; received {}.",
            arguments.len()
        )));
    }
    let mut values = Vec::with_capacity(arguments.len());
    for (index, argument) in arguments.iter().enumerate() {
        let value = eval(argument, scope).await?;
        if !cloud_text_argument(&lower, index) {
            let number = finite_number(&value, name)?;
            if number.abs() > f32::MAX as f64 {
                return Err(Halt::Error(format!(
                    "Argument exceeds the numeric range of {name}."
                )));
            }
        }
        values.push(value);
    }
    if lower.starts_with("cloudpoint") {
        return scope.call_cloud(&lower, name, values).await;
    }
    // Math runs in single precision, as it always has.
    let number = |index: usize| -> f32 {
        values
            .get(index)
            .and_then(|v| parse_number(v))
            .unwrap_or(0.0) as f32
    };
    let (a, b) = (number(0), number(1));
    let pi = std::f64::consts::PI;
    let result: f32 = match lower.as_str() {
        "sin" => (((a / 180.0) as f64) * pi).sin() as f32,
        "cos" => (((a / 180.0) as f64) * pi).cos() as f32,
        "tan" => (((a / 180.0) as f64) * pi).tan() as f32,
        "atan" => ((a.atan() * 180.0) as f64 / pi) as f32,
        "atan2" => ((a.atan2(b) * 180.0) as f64 / pi) as f32,
        "sqrt" => a.sqrt(),
        "abs" => a.abs(),
        "round" => a.round(),
        "floor" => a.floor(),
        "ceil" => a.ceil(),
        "min" => {
            if b < a {
                b
            } else {
                a
            }
        }
        "max" => {
            if a < b {
                b
            } else {
                a
            }
        }
        "pow" => a.powf(b),
        "log" => a.ln(),
        "log10" => a.log10(),
        "exp" => a.exp(),
        _ => f32::NAN,
    };
    if !result.is_finite() {
        return Err(Halt::Error(format!(
            "Function produced a non-finite result: {text}."
        )));
    }
    Ok(format_single(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Default)]
    struct Vars(HashMap<String, String>);

    #[async_trait]
    impl Scope for Vars {
        fn value_of(&mut self, name: &str) -> String {
            let key = name.replace('#', "");
            self.0.get(&key).cloned().unwrap_or(key)
        }
        async fn call_cloud(
            &mut self,
            _name: &str,
            display: &str,
            _arguments: Vec<String>,
        ) -> Result<String, Halt> {
            Err(Halt::Error(format!(
                "{display} is not available in this version."
            )))
        }
    }

    async fn calc(text: &str) -> Result<String, String> {
        let mut vars = Vars::default();
        vars.0.insert("A".into(), "5".into());
        vars.0.insert("Name".into(), "Delta".into());
        vars.0.insert("Flag".into(), "true".into());
        match eval(&parse(text), &mut vars).await {
            Ok(value) => Ok(value),
            Err(Halt::Error(message)) => Err(message),
            Err(_) => Err("halt".into()),
        }
    }

    #[test]
    fn a_name_may_take_an_item_by_a_variable() {
        for name in [
            "#A",
            "A.B",
            "#Tray.#N.X",
            "#Tray.#N",
            "#Tray.#Row_1.X",
            "Tray.#N.X",
            "#a.3.x",
        ] {
            assert!(is_name(name), "{name}");
        }
        for name in [
            "#Tray.#",
            "#Tray.#3.X",
            "#Tray#N",
            "#Tray.##N",
            "#Tray.#N#",
            "#",
            "#.A",
            "3A",
        ] {
            assert!(!is_name(name), "{name}");
        }
        assert!(matches!(parse("#Tray.#N.X + 1"), Expr::Binary { .. }));
    }

    #[tokio::test]
    async fn arithmetic_and_precedence() {
        assert_eq!(calc("1 + 2 * 3").await.unwrap(), "7");
        assert_eq!(calc("(1 + 2) * 3").await.unwrap(), "9");
        assert_eq!(calc("[10 - 4 - 3]").await.unwrap(), "3");
        assert_eq!(calc("2 ^ 3 ^ 2").await.unwrap(), "512");
        assert_eq!(calc("2 ^ -2").await.unwrap(), "0.25");
        assert_eq!(calc("7 % 4").await.unwrap(), "3");
        assert_eq!(calc("-#A + 1").await.unwrap(), "-4");
        assert_eq!(calc("1e-3 * 1000").await.unwrap(), "1");
        assert_eq!(calc("#A*2").await.unwrap(), "10");
        assert_eq!(calc("1.50").await.unwrap(), "1.50");
    }

    #[tokio::test]
    async fn comparisons_and_logic() {
        assert_eq!(calc("#A == 5").await.unwrap(), "1");
        assert_eq!(calc("#A NE 5").await.unwrap(), "0");
        assert_eq!(calc("#Name == \"Delta\"").await.unwrap(), "1");
        assert_eq!(calc("#Name != \"Other\"").await.unwrap(), "1");
        assert_eq!(calc("#Flag == 1").await.unwrap(), "1");
        assert_eq!(calc("1 OR 1 / 0").await.unwrap(), "1");
        assert_eq!(calc("(0 AND 1 / 0) == 0").await.unwrap(), "1");
        assert_eq!(calc("1 XOR 1").await.unwrap(), "0");
        assert_eq!(calc("3 >= 3 && 2 < 3").await.unwrap(), "1");
        assert_eq!(calc("#A GT 4 AND #A LE 5").await.unwrap(), "1");
    }

    #[tokio::test]
    async fn errors_are_reported_not_guessed() {
        assert_eq!(
            calc("1 / 0").await.unwrap_err(),
            "Division or modulo by zero."
        );
        assert_eq!(
            calc("#Name + 1").await.unwrap_err(),
            "Operator + requires finite numeric operands."
        );
        assert_eq!(
            calc("(1 + 2").await.unwrap_err(),
            "Expression has an unclosed delimiter or string."
        );
        assert_eq!(
            calc("1 +").await.unwrap_err(),
            "Expression is empty or has a missing operand."
        );
        assert_eq!(
            calc("#nope(1)").await.unwrap_err(),
            "Unknown expression function 'nope'."
        );
        assert_eq!(
            calc("#max(1)").await.unwrap_err(),
            "Function max expects 2 to 2 arguments; received 1."
        );
        assert!(calc("#sqrt(-1)")
            .await
            .unwrap_err()
            .starts_with("Function produced"));
        assert_eq!(
            calc("a b").await.unwrap_err(),
            "Malformed expression 'a b'."
        );
        assert!(calc("#cloudPointGetCount()")
            .await
            .unwrap_err()
            .contains("not available"));
    }

    #[tokio::test]
    async fn math_functions() {
        assert_eq!(calc("#sin(90)").await.unwrap(), "1");
        assert_eq!(calc("#cos(0)").await.unwrap(), "1");
        assert_eq!(calc("#atan2(1, 1)").await.unwrap(), "45");
        assert_eq!(calc("#max(-100,#min(100,#A))").await.unwrap(), "5");
        assert_eq!(calc("#round(2.5)").await.unwrap(), "3");
        assert_eq!(calc("#pow(2, 10)").await.unwrap(), "1024");
        assert_eq!(calc("abs(-3.5)").await.unwrap(), "3.5");
    }

    #[test]
    fn deep_nesting_does_not_overflow() {
        let text = format!("{}1{}", "(".repeat(5000), ")".repeat(5000));
        assert!(matches!(parse(&text), Expr::Invalid(_)));
        let text = "1+".repeat(5000) + "1";
        let _ = parse(&text);
    }
}
