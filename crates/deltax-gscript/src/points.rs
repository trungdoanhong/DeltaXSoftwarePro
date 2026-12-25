//! Lines that would give a taught point another meaning than it has in the project, found
//! before anything moves.

use crate::check::assignments;
use crate::program::{Program, Stmt, Unit};
use deltax_contract::{vars, VarEntry, VarValue};
use regex::Regex;
use std::collections::BTreeMap;

/// The first problem from line index `from` on: the line (1-based) and what is wrong.
pub(crate) fn trouble(
    program: &Program,
    from: usize,
    stored: &BTreeMap<String, VarEntry>,
) -> Option<(u32, String)> {
    let at = |index: usize| index as u32 + 1;
    let taught = |name: &str| {
        stored
            .get(name)
            .filter(|e| e.persistent && matches!(e.value, VarValue::Point3(_)))
    };
    let locals: Vec<&str> = program
        .lines
        .iter()
        .filter_map(|l| match &l.unit {
            Unit::Static(Stmt::Local { name, .. }) => Some(name.trim_start_matches('#').trim()),
            _ => None,
        })
        .chain(program.functions.values().flat_map(|f| {
            f.parameters
                .iter()
                .map(|p| p.trim_start_matches('#').trim())
        }))
        .collect();

    for (index, line) in program.lines.iter().enumerate().skip(from) {
        let Unit::Static(Stmt::For { counter, .. } | Stmt::ForEach { counter, .. }) = &line.unit
        else {
            continue;
        };
        let counter = counter.trim_start_matches('#').trim();
        if let Some(point) = taught(counter).filter(|_| !locals.contains(&counter)) {
            return Some((
                at(index),
                format!(
                    "#{counter} counts this loop, but {counter} is a taught point ({}). Give the counter a name of its own.",
                    point.value.describe()
                ),
            ));
        }
    }

    // Values an earlier version kept beside a point.
    for pair in vars::two_values(stored) {
        let (point, axis) = (&pair.point, &pair.axis);
        let whole = word(point);
        for (index, line) in program.lines.iter().enumerate().skip(from) {
            let sets = assignments(&line.text)
                .any(|(n, _)| n == point || n.eq_ignore_ascii_case(&format!("{point}.{axis}")));
            let reads = whole.captures_iter(&line.text).any(|c| {
                let path = c.get(1).map_or("", |m| m.as_str());
                path.is_empty() || path[1..].eq_ignore_ascii_case(axis)
            });
            if sets {
                break;
            }
            if reads {
                return Some((
                    at(index),
                    format!(
                        "The point {point} has two values: {axis}{} as taught, and {axis}{} kept apart as {point}.{axis} by an earlier version. Save {point} again under Control → Taught points, or delete {point}.{axis} in the Variables panel, then run the program.",
                        pair.taught, pair.apart
                    ),
                ));
            }
        }
    }

    // A coordinate written, and the whole point used: until now the two were apart, and the
    // robot went to the taught place.
    let mut own: Vec<&str> = Vec::new();
    for (index, line) in program.lines.iter().enumerate().skip(from) {
        for (name, _) in assignments(&line.text) {
            let Some((point, _)) = name.rsplit_once('.') else {
                own.push(name);
                continue;
            };
            let Some((entry, _)) = vars::point_of(stored, name) else {
                continue;
            };
            if own.contains(&point) || taught(point).is_none() {
                continue;
            }
            let whole = word(point);
            let moves = Regex::new(&format!(
                r"(?i:\bMOVE(?:TO)?)\s+{}(?:[^\w.]|$)",
                regex::escape(point)
            ))
            .expect("escaped");
            let used = program.lines.iter().position(|l| {
                moves.is_match(&l.text) || whole.captures_iter(&l.text).any(|c| c.get(1).is_none())
            });
            if let Some(used) = used {
                return Some((
                    at(index),
                    format!(
                        "#{name} changes the taught point {point} ({}), and line {} goes to the whole point. Copy the point first (#Here = #{point}), then change and use the copy; or teach the point again.",
                        entry.value.describe(),
                        at(used)
                    ),
                ));
            }
        }
    }
    None
}

/// `#name` as a whole, with what follows its dot, if anything, as group 1.
fn word(name: &str) -> Regex {
    Regex::new(&format!(r"#{}(\.[\w.]+)?(?:[^\w.]|$)", regex::escape(name))).expect("escaped")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::compile;
    use deltax_contract::Point3;

    fn stored(more: &[(&str, VarValue)]) -> BTreeMap<String, VarEntry> {
        let place = VarValue::Point3(Point3::at(60.0, 5.0, -387.0));
        [("Place", place)]
            .iter()
            .chain(more)
            .map(|(name, value)| {
                let entry = VarEntry {
                    name: name.to_string(),
                    value: value.clone(),
                    persistent: true,
                    updated_at: 0,
                    taught_by: None,
                };
                (name.to_string(), entry)
            })
            .collect()
    }

    fn found(source: &str, more: &[(&str, VarValue)]) -> Option<(u32, String)> {
        trouble(&compile(source, &[]), 0, &stored(more))
    }

    #[test]
    fn a_taught_point_is_no_loop_counter() {
        let (line, message) = found("G28\nFOR EACH #Place IN #Tray\nENDFOR", &[]).unwrap();
        assert_eq!(line, 2);
        assert!(message.contains("X60 Y5 Z-387"), "{message}");
        assert!(found("FOR #Place = 1 TO 3\nENDFOR", &[]).is_some());
        assert!(found("FOR EACH #Spot IN #Tray\nENDFOR", &[]).is_none());
    }

    #[test]
    fn a_changed_coordinate_and_the_whole_point_do_not_mix() {
        let (line, message) = found("#Place.X = 10\nMOVE Place", &[]).unwrap();
        assert_eq!(line, 1);
        assert!(message.contains("line 2"), "{message}");
        assert!(found("#Q = #Place\n#Place.X = 10", &[]).is_some());
        for fine in [
            // The coordinates only: the same moves as ever.
            "#Place.X = 10\nG01 X[#Place.X] Y[#Place.Y]",
            // Its own point, made here.
            "#Place = (1, 2, 3)\n#Place.X = 10\nMOVE Place",
            "#Placement.X = 10\nMOVE Place",
        ] {
            assert!(found(fine, &[]).is_none(), "{fine}");
        }
    }

    #[test]
    fn an_old_pair_is_asked_about_only_where_it_is_read() {
        let apart = [("Place.X", VarValue::Number(-40.0))];
        let (line, message) = found("G28\nG01 X[#Place.X]", &apart).unwrap();
        assert_eq!(line, 2);
        assert!(message.contains("X60 as taught") && message.contains("X-40"));
        assert!(found("MOVE #Place", &apart).is_some());
        assert!(found("G01 Y[#Place.Y]", &apart).is_none());
        assert!(found("#Place.X = 5\nG01 X[#Place.X]", &apart).is_none());
    }
}
