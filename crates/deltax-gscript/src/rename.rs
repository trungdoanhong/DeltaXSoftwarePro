//! Edit only complete GScript references, preserving formatting and literal text.
use crate::program::{compile, Stmt, Unit};
use crate::syntax::{is_device_token, mask};
use deltax_contract::{Error, ErrorCode, Result};
use regex::Regex;
use std::sync::LazyLock;

static REFERENCE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:#|(?i:\bMOVE(?:TO)?)[ \t]+)([A-Za-z_][\w.]*)").unwrap());

fn uses(token: &str, point: &str) -> bool {
    token == point
        || token
            .strip_prefix(point)
            .and_then(|s| s.strip_prefix('.'))
            .is_some_and(|axis| {
                matches!(
                    axis.to_ascii_uppercase().as_str(),
                    "X" | "Y" | "Z" | "W" | "U" | "V"
                )
            })
}

/// Do not bind an unrelated variable or local to a new robot position.
pub fn rename_point_references(source: &str, old: &str, new: &str) -> Result<String> {
    let conflict = |name: &str| {
        Error::new(
            ErrorCode::Conflict,
            format!("Program already uses {name} as another variable."),
        )
    };
    let mut out = String::with_capacity(source.len());
    let mut changed = false;
    for line in source.split_inclusive('\n') {
        let code = mask(line);
        let mut from = 0;
        for found in REFERENCE.captures_iter(&code) {
            let token = found.get(1).unwrap();
            if uses(token.as_str(), new) {
                return Err(conflict(new));
            }
            if uses(token.as_str(), old) {
                out.push_str(&line[from..token.start()]);
                out.push_str(new);
                from = token.start() + old.len();
                changed = true;
            }
        }
        out.push_str(&line[from..]);
    }
    if changed {
        let program = compile(source, &[]);
        for local in program
            .lines
            .iter()
            .filter_map(|l| match &l.unit {
                Unit::Static(Stmt::Local { name, .. }) => Some(name),
                _ => None,
            })
            .chain(program.functions.values().flat_map(|f| f.parameters.iter()))
        {
            let name = local.trim_start_matches('#');
            if name == old || name == new {
                return Err(conflict(name));
            }
        }
    }
    Ok(out)
}

/// Same dotted spelling as the point name field. Device readings are not project points.
pub fn valid_point_name(name: &str) -> bool {
    static NAME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[A-Za-z_][A-Za-z0-9_]*(?:\.[A-Za-z0-9_]+)*$").unwrap());
    NAME.is_match(name)
        && !is_device_token(name.split('.').next().unwrap_or(""))
        && !name.eq_ignore_ascii_case("Checked")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn point_references_are_complete_tokens() {
        let src = "N1 MOVE #D1 XYZ F100\r\nmoveto D1\nG01 X[#D1.X] Z[#D1.z + 50] W[#D1.W] U[#D1.U] V[#D1.V]\n#p=#D1; #D1\nprint('a; #D1',\"#D1\")\n#D10 #D1_2 #D1.More #T.D1.X #D1x";
        assert_eq!(rename_point_references(src,"D1","Bin.A").unwrap(),
           "N1 MOVE #Bin.A XYZ F100\r\nmoveto Bin.A\nG01 X[#Bin.A.X] Z[#Bin.A.z + 50] W[#Bin.A.W] U[#Bin.A.U] V[#Bin.A.V]\n#p=#Bin.A; #D1\nprint('a; #D1',\"#D1\")\n#D10 #D1_2 #D1.More #T.D1.X #D1x");
        assert_eq!(
            rename_point_references("MOVE #Bin.A\n#Bin.A.Y", "Bin.A", "B").unwrap(),
            "MOVE #B\n#B.Y"
        );
        assert!(rename_point_references("MOVE #D1\n#B.X = 5", "D1", "B").is_err());
        for name in ["a..b", "0", "robot0.X", "Checked", "a b", "a\nG28"] {
            assert!(!valid_point_name(name));
        }
    }
}
