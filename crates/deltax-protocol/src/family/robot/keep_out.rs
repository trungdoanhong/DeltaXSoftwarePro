//! The table and the keep-out boxes of a robot (`DeviceOptions::table_z`, `keep_out`), the
//! same a dry run reports: a move whose tool path would go into them is refused before it is
//! sent. A move that starts inside one may go on as long as it goes no deeper, so a robot
//! found inside (homed there, or a box drawn over it later) can always be driven out.
//!
//! The path is the app's model of the move: a straight line or an arc of the flange, the tool
//! turning evenly between the ends (`ArmGeometry::straight`), the tip carried along. Jogs the
//! firmware runs by itself (a held jog) have no end to check and are not covered.

use super::{Robot, Travel};
use crate::arm::{rotation, ArmGeometry, ToolPose};
use crate::line::Parsed;
use deltax_contract::{
    DeviceOptions, Error, ErrorCode, Result, SafetySettings, TABLE_TOLERANCE_MM,
};

/// The path is checked at least every this many mm and degrees.
const STEP_MM: f64 = 1.0;
const STEP_DEG: f64 = 1.0;
/// The most points one move is checked at.
const MAX_POINTS: usize = 4000;

/// How deep `p` is in the table (`table` its Z) or in a box, mm; 0 when it is not in.
fn depth_in_table(table: f64, p: [f64; 3]) -> f64 {
    (table - TABLE_TOLERANCE_MM - p[2]).max(0.0)
}

fn depth_in_box(b: &deltax_contract::KeepOut, p: [f64; 3]) -> f64 {
    let inside = (b.x_min..=b.x_max).contains(&p[0]) && (b.y_min..=b.y_max).contains(&p[1]);
    if inside && p[2] < b.top_z {
        b.top_z - p[2]
    } else {
        0.0
    }
}

fn length(path: &[[f64; 3]]) -> f64 {
    path.windows(2)
        .map(|w| {
            (0..3)
                .map(|i| (w[1][i] - w[0][i]).powi(2))
                .sum::<f64>()
                .sqrt()
        })
        .sum()
}

fn fmt(v: f64) -> String {
    let r = (v * 10.0).round() / 10.0;
    if r == r.trunc() {
        format!("{r:.0}")
    } else {
        format!("{r:.1}")
    }
}

impl Robot {
    /// The tool's tip along a move, first point where it starts, `travel` and the line at the
    /// flange (`tool` the tip in the flange's frame; `None`: the flange, or a robot that
    /// reports its tip). `None` when where it starts or ends is not known.
    pub(super) fn tip_path(
        &self,
        parsed: &Parsed,
        travel: &Travel,
        tool: Option<[f64; 3]>,
        arc: bool,
    ) -> Option<Vec<[f64; 3]>> {
        let xyz = |v: &[Option<f64>; 6]| Some([v[0]?, v[1]?, v[2]?]);
        let turn = |v: &[Option<f64>; 6]| Some([v[3]?, v[4]?, v[5]?]);
        let (from, to) = (xyz(&travel.from)?, xyz(&travel.to)?);
        // The tip of the tool at a flange pose, or the point itself without a tool.
        let tip = |at: [f64; 3], turn: Option<[f64; 3]>| match (tool, turn) {
            (Some(t), Some(turn)) => {
                let r = rotation(turn);
                [0, 1, 2].map(|i| at[i] + r[i][0] * t[0] + r[i][1] * t[1] + r[i][2] * t[2])
            }
            _ => at,
        };
        let (turn_from, turn_to) = (turn(&travel.from), turn(&travel.to));
        let mut path = vec![tip(from, turn_from)];
        if arc {
            // An arc keeps the tool's turn (one that turns is refused with a tool set).
            match self.arc_points(parsed, from, to) {
                Ok(points) => path.extend(points.into_iter().map(|p| tip(p, turn_from))),
                Err(_) => path.push(tip(to, turn_from)),
            }
            return Some(path);
        }
        let far = (0..3)
            .map(|i| (to[i] - from[i]).powi(2))
            .sum::<f64>()
            .sqrt();
        match (self.arm.is_some(), turn_from, turn_to) {
            (true, Some(a), Some(b)) => {
                let angle = (0..3).map(|i| (b[i] - a[i]).abs()).fold(0.0, f64::max);
                let count =
                    ((far / STEP_MM).max(angle / STEP_DEG).ceil() as usize).clamp(1, MAX_POINTS);
                let (start, end) = (ToolPose { at: from, turn: a }, ToolPose { at: to, turn: b });
                path.extend(
                    ArmGeometry::straight(&start, &end, count)
                        .into_iter()
                        .map(|p| tip(p.at, Some(p.turn))),
                );
            }
            _ => {
                let count = ((far / STEP_MM).ceil() as usize).clamp(1, MAX_POINTS);
                path.extend((1..=count).map(|k| {
                    let f = k as f64 / count as f64;
                    tip(
                        [0, 1, 2].map(|i| from[i] + (to[i] - from[i]) * f),
                        turn_from,
                    )
                }));
            }
        }
        Some(path)
    }

    /// Refuse a move whose tool path goes into the table or a keep-out box deeper than where
    /// it starts.
    pub(super) fn check_keep_out(
        &self,
        parsed: &Parsed,
        travel: &Travel,
        tool: Option<[f64; 3]>,
        arc: bool,
        options: &DeviceOptions,
    ) -> Result<()> {
        if options.table_z.is_none() && options.keep_out.is_empty() {
            return Ok(());
        }
        let Some(path) = self.tip_path(parsed, travel, tool, arc) else {
            return Ok(());
        };
        let start = path[0];
        let near = |p: [f64; 3]| format!("X{} Y{} Z{}", fmt(p[0]), fmt(p[1]), fmt(p[2]));
        if let Some(table) = options.table_z {
            let allowed = depth_in_table(table, start);
            // Where it would go deepest.
            if let Some(p) = path[1..]
                .iter()
                .filter(|p| depth_in_table(table, **p) > allowed + 1e-6)
                .min_by(|a, b| a[2].total_cmp(&b[2]))
            {
                return Err(Error::new(
                    ErrorCode::OutOfWorkspace,
                    format!(
                        "the tool would go {} mm below the table (Z {}) near {}: the table is \
                         set in Obstacles and tool",
                        fmt(table - p[2]),
                        fmt(table),
                        near(*p)
                    ),
                ));
            }
        }
        for b in &options.keep_out {
            let allowed = depth_in_box(b, start);
            if let Some(p) = path[1..]
                .iter()
                .find(|p| depth_in_box(b, **p) > allowed + 1e-6)
            {
                return Err(Error::new(
                    ErrorCode::OutOfWorkspace,
                    format!(
                        "the tool would go into the keep-out box \"{}\" near {}: go around it \
                         or change the box in Obstacles and tool",
                        b.name,
                        near(*p)
                    ),
                ));
            }
        }
        Ok(())
    }

    /// How much the speed cap is lowered for the flange so that the tool's tip, which a
    /// turning tool swings faster than the flange, keeps to it: the flange's path over the
    /// tip's. 1 when the cap is off, there is no tool, or the tip moves no farther.
    pub(super) fn tip_speed_scale(
        &self,
        parsed: &Parsed,
        travel: &Travel,
        tool: Option<[f64; 3]>,
        safety: &SafetySettings,
    ) -> f64 {
        if safety.speed_cap().is_none() || tool.is_none() || self.arm.is_none() {
            return 1.0;
        }
        let (Some(tip), Some(flange)) = (
            self.tip_path(parsed, travel, tool, false),
            self.tip_path(parsed, travel, None, false),
        ) else {
            return 1.0;
        };
        let (tip, flange) = (length(&tip), length(&flange));
        // A turn on the spot has no flange speed to lower: the firmware times it by itself.
        if flange < 0.01 || tip <= flange {
            return 1.0;
        }
        flange / tip
    }
}
