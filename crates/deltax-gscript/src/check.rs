//! What the text of a program says about itself before it runs: whether it waits for a check
//! by a person (`assert(#Checked == 1, …)`), and which devices and variables it names.

use crate::program::{compile, Program};
use crate::syntax::is_device_token;
use regex::Regex;
use std::collections::BTreeSet;
use std::sync::LazyLock;

/// How a program guards its moves on a real robot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextCheck {
    /// No line asks for `#Checked`: it is a variable like any other.
    None,
    /// It stops at `assert(#Checked == 1, …)` until a person has checked it.
    Asked,
    /// It asks, and a line above sets `#Checked = 1` itself: someone who checked the program
    /// wrote that into its text.
    Opened,
}

static GUARD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:M98\s*P)?assert\s*\(").expect("valid pattern"));
static CHECKED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|[^\w.])#Checked(?:[^\w.]|$)").expect("valid pattern"));
static ASSIGN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|(?i:\bTHEN\b|\bELSE\b))\s*#([A-Za-z_][\w.]*)\s*=\s*([^=\s][^;]*)?(?:$|;)")
        .expect("valid pattern")
});
static NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"#([A-Za-z_][\w.]*)").expect("valid pattern"));
static MOVE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\bMOVE(?:TO)?\s+#?([A-Za-z_][\w.]*)").expect("valid pattern")
});
static DEVICE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[#\w.]*").expect("valid pattern"));
static BELT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bM31[0-5]\b").expect("valid pattern"));
static SLIDER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bM32[0-3]\b").expect("valid pattern"));

/// The assignments of a line, also behind `THEN` and `ELSE`: name and value as written.
pub(crate) fn assignments(line: &str) -> impl Iterator<Item = (&str, &str)> {
    ASSIGN.captures_iter(line).map(|c| {
        let part = |n| c.get(n).map_or("", |m| m.as_str().trim());
        (part(1), part(2))
    })
}

/// Whether `source` waits for a check.
pub fn text_check(source: &str) -> TextCheck {
    let program = compile(source, &[]);
    let guard = program
        .lines
        .iter()
        .position(|l| GUARD.is_match(&l.text) && CHECKED.is_match(&l.text));
    let Some(guard) = guard else {
        return TextCheck::None;
    };
    let set = program.lines[..guard]
        .iter()
        .flat_map(|l| assignments(&l.text))
        .filter(|(name, _)| *name == "Checked")
        .map(|(_, value)| value)
        .last();
    let opens = set.is_some_and(|v| v.parse() == Ok(1.0) || v.eq_ignore_ascii_case("true"));
    match opens {
        true => TextCheck::Opened,
        false => TextCheck::Asked,
    }
}

/// Some line of `source` sets the variable `#Checked`.
pub fn sets_check(source: &str) -> bool {
    let program = compile(source, &[]);
    let mut lines = program.lines.iter();
    lines.any(|l| assignments(&l.text).any(|(name, _)| name == "Checked"))
}

/// The devices a program addresses besides the one it runs on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NamedDevices {
    /// Ids written in the text (`robot1`, `conveyor0`), also in quotes, lower case.
    pub ids: BTreeSet<String>,
    /// It has a line for whatever conveyor is in use (`M311 50`).
    pub conveyors: bool,
    /// The same for sliders (`M322 100`).
    pub sliders: bool,
}

pub fn named_devices(source: &str) -> NamedDevices {
    let mut found = NamedDevices::default();
    for line in &compile(source, &[]).lines {
        for word in DEVICE.find_iter(&line.text).map(|m| m.as_str()) {
            if is_device_token(word) {
                found.ids.insert(word.to_ascii_lowercase());
            }
        }
        found.conveyors |= BELT.is_match(&line.text);
        found.sliders |= SLIDER.is_match(&line.text);
    }
    found
}

/// Every variable the text names, as written without `#` (`Place`, `Place.X`, `Tray`), and
/// the points of its MOVE lines.
pub fn variables_named(source: &str) -> BTreeSet<String> {
    names_of(&compile(source, &[]))
}

fn names_of(program: &Program) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for line in &program.lines {
        for found in NAME
            .captures_iter(&line.text)
            .chain(MOVE.captures_iter(&line.text))
        {
            names.insert(found[1].trim_end_matches('.').to_string());
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_says_whether_it_waits_for_a_check() {
        for (source, check) in [
            ("G28\nG01 X0", TextCheck::None),
            ("#Checked = 1\nG28", TextCheck::None),
            ("; assert(#Checked == 1)\nG28", TextCheck::None),
            (
                "assert(#VisionItems.P.Checked == 1, \"x\")",
                TextCheck::None,
            ),
            ("G28\nassert(#Checked == 1, \"check\")", TextCheck::Asked),
            (
                "assert(#Checked == 1 OR #robot0.Simulated == 1, \"check\")",
                TextCheck::Asked,
            ),
            (
                "#Checked = 0 ; not yet\nassert(#Checked == 1, \"check\")",
                TextCheck::Asked,
            ),
            (
                "#Checked = 0\n#Checked = 1   ; done\nM98 Passert(#Checked == 1, \"c\")",
                TextCheck::Opened,
            ),
            (
                "assert(#Checked == 1, \"check\")\n#Checked = 1",
                TextCheck::Asked,
            ),
        ] {
            assert_eq!(text_check(source), check, "{source}");
        }
        assert!(sets_check("IF #A == 1 THEN #Checked = 1"));
        assert!(!sets_check("IF #Checked == 1 THEN G28"));
    }

    /// The window reads texts by itself (`src/api/programCheck.ts`): the same cases.
    #[test]
    fn the_shared_cases_read_the_same_here() {
        let cases = include_str!("../../../fixtures/gscript/program-check.json");
        let cases: Vec<serde_json::Value> = serde_json::from_str(cases).expect("cases");
        for case in &cases {
            let source = case["source"].as_str().expect("source");
            let check = match text_check(source) {
                TextCheck::None => "none",
                TextCheck::Asked => "asked",
                TextCheck::Opened => "opened",
            };
            assert_eq!(case["check"], check, "{}", case["name"]);
            let ids = serde_json::json!(named_devices(source).ids);
            assert_eq!(case["ids"], ids, "{}", case["name"]);
            let names = serde_json::json!(variables_named(source));
            assert_eq!(case["names"], names, "{}", case["name"]);
        }
    }

    #[test]
    fn a_text_names_its_devices_and_variables() {
        let devices = named_devices(
            "robot1 G28\nSELECT Conveyor0\n#A = #robot2.X\nM98 Psend(\"slider0\", \"M322 5\") ; robot9",
        );
        let ids: Vec<&str> = devices.ids.iter().map(String::as_str).collect();
        assert_eq!(ids, ["conveyor0", "robot1", "slider0"]);
        assert!(devices.sliders && !devices.conveyors);
        assert!(named_devices("M311 50").conveyors);
        let names = variables_named("MOVE Home\nG01 X[#Place.X] Y[#Tray.#N.Y] ; #No\n#Q = #Place");
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        assert_eq!(names, ["Home", "N.Y", "Place", "Place.X", "Q", "Tray"]);
    }
}
