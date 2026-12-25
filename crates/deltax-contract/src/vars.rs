//! The one rule for writing a variable, for every writer: programs, the window, a plugin, an
//! AI assistant, the pendant. A stored point has one value: `Place.X` is a coordinate of the
//! point `Place`, never a number kept beside it, and nothing but a point takes its place.

use crate::{Error, Result, VarEntry, VarValue};
use std::collections::BTreeMap;

/// Names the app fills with whatever a device answers: a point there was taught by nobody.
const REPLIES: [&str; 1] = ["Response"];

/// Two values this close are one, mm or degrees.
const SAME: f64 = 0.0005;

impl VarValue {
    /// The coordinate `axis` (`X`, `y`, … in any case) of a point. A tool turn only when the
    /// point has one.
    pub fn axis(&self, axis: &str) -> Option<f64> {
        let mut own = self.clone();
        own.axis_mut(axis).map(|v| *v)
    }

    fn axis_mut(&mut self, axis: &str) -> Option<&mut f64> {
        match (self, axis.to_ascii_uppercase().as_str()) {
            (VarValue::Point2(p), "X") => Some(&mut p.x),
            (VarValue::Point2(p), "Y") => Some(&mut p.y),
            (VarValue::Point3(p), "X") => Some(&mut p.x),
            (VarValue::Point3(p), "Y") => Some(&mut p.y),
            (VarValue::Point3(p), "Z") => Some(&mut p.z),
            (VarValue::Point3(p), "W") => p.w.as_mut(),
            (VarValue::Point3(p), "U") => p.u.as_mut(),
            (VarValue::Point3(p), "V") => p.v.as_mut(),
            _ => None,
        }
    }

    /// As messages say a value: `X60 Y5 Z-387`, `a number`.
    pub fn describe(&self) -> String {
        match self {
            VarValue::Null => "nothing".into(),
            VarValue::Number(_) => "a number".into(),
            VarValue::Text(_) => "a text".into(),
            VarValue::Bool(_) => "a yes/no value".into(),
            VarValue::Matrix(_) => "a matrix".into(),
            VarValue::List(_) => "a list".into(),
            VarValue::Map(_) => "a group of values".into(),
            VarValue::Point2(_) | VarValue::Point3(_) => ["X", "Y", "Z", "W", "U", "V"]
                .iter()
                .filter_map(|a| Some(format!("{a}{}", (self.axis(a)? * 1000.0).round() / 1000.0)))
                .collect::<Vec<_>>()
                .join(" "),
        }
    }

    /// Somewhere a robot goes: a point, or a list of them.
    pub fn is_place(&self) -> bool {
        matches!(
            self,
            VarValue::Point2(_) | VarValue::Point3(_) | VarValue::List(_)
        )
    }
}

/// What writing a variable does to the store.
#[derive(Clone, Debug, PartialEq)]
pub struct VarWrite {
    /// The variable stored: the point, when one of its coordinates was written.
    pub name: String,
    pub value: VarValue,
    pub persistent: bool,
    /// What the written name held before: the coordinate, when that is what was written.
    pub current: Option<VarValue>,
    /// Variables stored under the name that would show through the new value.
    pub removed: Vec<String>,
}

/// The stored point `name` is a coordinate of, and which: `Place.x` of `Place`.
pub fn point_of<'a>(
    vars: &'a BTreeMap<String, VarEntry>,
    name: &str,
) -> Option<(&'a VarEntry, f64)> {
    let (point, axis) = name.rsplit_once('.')?;
    let entry = vars.get(point)?;
    Some((entry, entry.value.axis(axis)?))
}

fn number(value: &VarValue) -> Option<f64> {
    match value {
        VarValue::Text(text) => text.trim().parse().ok(),
        other => other.as_number(),
    }
    .filter(|n: &f64| n.is_finite())
}

/// Work out what storing `value` under `name` does, or why it is refused.
pub fn plan_write(
    vars: &BTreeMap<String, VarEntry>,
    name: &str,
    value: VarValue,
    persistent: bool,
) -> Result<VarWrite> {
    if let Some((point, before)) = point_of(vars, name) {
        let axis = &name[point.name.len() + 1..];
        let number = number(&value).ok_or_else(|| {
            Error::invalid(format!(
                "{name} is a coordinate of the point {}: it takes a number.",
                point.name
            ))
        })?;
        let mut whole = point.value.clone();
        if let Some(slot) = whole.axis_mut(axis) {
            *slot = number;
        }
        return Ok(VarWrite {
            name: point.name.clone(),
            value: whole,
            persistent: point.persistent,
            current: Some(VarValue::Number(before)),
            removed: vars
                .contains_key(name)
                .then(|| name.to_string())
                .into_iter()
                .collect(),
        });
    }
    let current = vars.get(name).map(|e| e.value.clone());
    if let Some(point @ VarValue::Point3(_)) = &current {
        if !matches!(value, VarValue::Point3(_)) && !REPLIES.contains(&name) {
            return Err(Error::invalid(format!(
                "{name} is a point ({}): {} cannot take its place. Use another name, or delete the point first (Control → Taught points).",
                point.describe(),
                value.describe()
            )));
        }
    }
    let under = format!("{name}.");
    let removed = vars
        .range(under.clone()..)
        .take_while(|(key, _)| key.starts_with(&under))
        .filter(|(key, _)| match value {
            VarValue::List(_) | VarValue::Map(_) => true,
            VarValue::Point2(_) | VarValue::Point3(_) => value.axis(&key[under.len()..]).is_some(),
            _ => false,
        })
        .map(|(key, _)| key.clone())
        .collect();
    Ok(VarWrite {
        name: name.to_string(),
        value,
        persistent,
        current,
        removed,
    })
}

impl VarWrite {
    /// It changes where a saved point, or a saved list of places, is: programs that go there
    /// were checked for the old place.
    pub fn moves_a_place(&self, vars: &BTreeMap<String, VarEntry>) -> bool {
        let before = vars.get(&self.name);
        let saved = self.persistent || before.is_some_and(|e| e.persistent);
        let before = before.map(|e| &e.value);
        saved
            && before != Some(&self.value)
            && (self.value.is_place() || before.is_some_and(VarValue::is_place))
    }
}

/// A point of a project saved by 1.0.0-beta.8 or earlier, with another value for one of its
/// coordinates kept beside it (a program had assigned `#Place.X`).
#[derive(Clone, Debug, PartialEq)]
pub struct TwoValues {
    pub point: String,
    pub axis: String,
    pub taught: f64,
    pub apart: f64,
}

/// The coordinates that hold two values. Values that are the same are not a pair.
pub fn two_values(vars: &BTreeMap<String, VarEntry>) -> Vec<TwoValues> {
    vars.iter()
        .filter_map(|(name, entry)| {
            let (point, taught) = point_of(vars, name)?;
            let apart = number(&entry.value).unwrap_or(f64::NAN);
            ((apart - taught).abs() > SAME || apart.is_nan()).then(|| TwoValues {
                point: point.name.clone(),
                axis: name[point.name.len() + 1..].to_ascii_uppercase(),
                taught,
                apart,
            })
        })
        .collect()
}

/// Drop what a project file kept beside a point with the same value.
pub fn merge_same_values(vars: &mut BTreeMap<String, VarEntry>) {
    let apart: Vec<String> = two_values(vars)
        .iter()
        .map(|t| format!("{}.{}", t.point, t.axis).to_ascii_lowercase())
        .collect();
    let same: Vec<String> = vars
        .keys()
        .filter(|name| point_of(vars, name).is_some())
        .filter(|name| !apart.contains(&name.to_ascii_lowercase()))
        .cloned()
        .collect();
    for name in same {
        vars.remove(&name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Point3;

    fn store(entries: &[(&str, VarValue)]) -> BTreeMap<String, VarEntry> {
        entries
            .iter()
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

    fn place() -> VarValue {
        VarValue::Point3(Point3::at(60.0, 5.0, -387.0))
    }

    #[test]
    fn a_coordinate_is_part_of_its_point() {
        let vars = store(&[("Place", place())]);
        let write = plan_write(&vars, "Place.x", VarValue::Text("-40".into()), false).unwrap();
        assert_eq!(write.name, "Place");
        assert_eq!(
            write.value,
            VarValue::Point3(Point3::at(-40.0, 5.0, -387.0))
        );
        assert!(write.persistent, "the point stays saved");
        assert_eq!(write.current, Some(VarValue::Number(60.0)));
        assert!(write.moves_a_place(&vars));
        let error = plan_write(&vars, "Place.X", VarValue::Text("left".into()), true).unwrap_err();
        assert!(error.message.contains("takes a number"), "{error:?}");
        // A turn the point does not have is a variable of its own.
        let own = plan_write(&vars, "Place.W", VarValue::Number(5.0), true).unwrap();
        assert_eq!(own.name, "Place.W");
    }

    #[test]
    fn only_a_point_takes_a_points_place() {
        let vars = store(&[("Place", place()), ("Response", place())]);
        let error = plan_write(&vars, "Place", VarValue::Number(3.0), true).unwrap_err();
        assert!(
            error.message.contains("X60 Y5 Z-387): a number cannot"),
            "{error:?}"
        );
        plan_write(&vars, "Response", VarValue::Number(3.0), false).unwrap();
        let moved = VarValue::Point3(Point3::at(1.0, 2.0, 3.0));
        assert!(plan_write(&vars, "Place", moved, true)
            .unwrap()
            .moves_a_place(&vars));
        assert!(!plan_write(&vars, "Place", place(), true)
            .unwrap()
            .moves_a_place(&vars));
    }

    #[test]
    fn nothing_shows_through_a_new_value() {
        let vars = store(&[
            ("P.X", VarValue::Number(1.0)),
            ("P.Note", VarValue::Text("left".into())),
            ("Px", VarValue::Number(2.0)),
        ]);
        let point = plan_write(&vars, "P", place(), true).unwrap();
        assert_eq!(point.removed, ["P.X"]);
        let list = plan_write(&vars, "P", VarValue::List(Vec::new()), true).unwrap();
        assert_eq!(list.removed, ["P.Note", "P.X"]);
        let number = plan_write(&vars, "P", VarValue::Number(1.0), true).unwrap();
        assert!(number.removed.is_empty() && !number.moves_a_place(&vars));
    }

    #[test]
    fn an_old_project_may_hold_two_values() {
        let mut vars = store(&[
            ("Place", place()),
            ("Place.X", VarValue::Number(-40.0)),
            ("Place.Y", VarValue::Number(5.0)),
        ]);
        merge_same_values(&mut vars);
        assert!(!vars.contains_key("Place.Y"));
        let pair = two_values(&vars);
        assert_eq!(pair.len(), 1);
        assert_eq!((pair[0].taught, pair[0].apart), (60.0, -40.0));
        // Teaching the point again leaves one value.
        let taught = plan_write(&vars, "Place", place(), true).unwrap();
        assert_eq!(taught.removed, ["Place.X"]);
    }
}
