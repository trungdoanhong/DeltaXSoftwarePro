//! Controller and flange I/O. Each input reply identifies its bank.
use super::*;

impl Elbot {
    pub(super) fn io_command(&mut self, t: Micros, cmd: &Queued, g: &GLine, out: &mut Outbox) {
        let scope = g.get('T').unwrap_or(0.0);
        if !int_in(scope, 0.0, 1.0) {
            return self.error(cmd, out, "Unknown:Scope must be T0 or T1!");
        }
        let tool = scope == 1.0;
        if g.code == 7 || g.code == 8 {
            let digital = if tool {
                &self.tool_in[..]
            } else {
                &self.digital_in[..]
            };
            let reports = if tool {
                &mut self.tool_reports[..]
            } else {
                &mut self.digital_reports[..]
            };
            let inputs = g.all('I');
            let analog = g.all('A');
            if (inputs.is_empty() && analog.is_empty())
                || inputs
                    .iter()
                    .any(|n| !int_in(*n, 0.0, (digital.len() - 1) as f64))
                || analog.iter().any(|n| tool || !int_in(*n, 0.0, 3.0))
            {
                return self.error(cmd, out, "Unknown:Gcode!");
            }
            // Selection order is immaterial. The controller scans I first, then A.
            let prefix = if tool { "TI" } else { "I" };
            for (i, level) in digital.iter().enumerate() {
                if inputs.contains(&(i as f64)) {
                    if g.code == 8 {
                        reports[i] = (g.get('B').unwrap_or(1.0) != 0.0).then_some(cmd.link);
                    } else {
                        out.reply(
                            cmd.link,
                            cmd.seq,
                            format!("{prefix}{i} V{}", u8::from(*level)),
                        );
                    }
                }
            }
            if g.code == 8 {
                self.ack(cmd, out);
            } else {
                for (i, value) in self.analog_in.iter().enumerate() {
                    if analog.contains(&(i as f64)) {
                        out.reply(cmd.link, cmd.seq, format!("A{i} V{value}"));
                    }
                }
            }
            return;
        }

        let mut pins = g.all('D');
        let mut analog = g.all('P');
        if let (5, Some(u)) = (g.code, g.get('U')) {
            pins = vec![u];
            analog = if !tool && u < 2.0 { vec![u] } else { vec![] };
        }
        let max = if tool {
            self.tool_outputs.len()
        } else {
            self.outputs.len()
        };
        if (pins.is_empty() && analog.is_empty())
            || pins.iter().any(|d| !int_in(*d, 0.0, (max - 1) as f64))
            || analog.iter().any(|p| tool || !int_in(*p, 0.0, 1.0))
        {
            return self.error(cmd, out, "Unknown:Gcode!");
        }
        let level = match g.code {
            3 => g.get('W').unwrap_or(1.0),
            4 => g.get('W').unwrap_or(-1.0),
            _ => 0.0,
        };
        let limit = if tool {
            1.0
        } else if g.code == 4 {
            65535.0
        } else {
            255.0
        };
        if !int_in(level, 0.0, limit) {
            return self.error(cmd, out, "Unknown:Invalid output level");
        }
        if level != 0.0
            && pins
                .iter()
                .chain(&analog)
                .any(|n| self.arc_manages(tool, *n as usize))
        {
            return self.error(cmd, out, "Unknown:Arc-managed output requires ARC:RUN");
        }
        for p in analog {
            if g.code != 5 && self.arc_manages(tool, p as usize) {
                self.arc_output_off(t, tool, p as usize, out);
                continue;
            }
            self.dac[p as usize] = if g.code == 4 {
                (level as u32 * 4095 / 65535) as u16
            } else {
                (level as u16) << 4
            };
        }
        for d in pins {
            let on = level != 0.0;
            if !on {
                self.arc_output_off(t, tool, d as usize, out);
            }
            let slot = if tool {
                &mut self.tool_outputs[d as usize]
            } else {
                &mut self.outputs[d as usize]
            };
            if on && !*slot {
                self.counters.outputs_switched_on += 1;
            }
            *slot = on;
        }
        self.ack(cmd, out);
    }
}
