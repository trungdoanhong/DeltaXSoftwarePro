//! Text commands (`IsDelta`, `Position`, `Emergency:…`). They are answered at once and do
//! not pass through the planner queue.

use super::commands::{NOT_HOMED_QUERY, UNKNOWN_GCODE};
use super::{Halt, Model, Queued, Robot, BOOT_TIME, RESET_DELAY};
use crate::device::{Micros, Outbox};
use crate::parse::{fmt2, fmt_short};

/// Site: the address the Delta X 2 reports after joining a Wi-Fi network (example value).
const X2_WIFI_ADDRESS: &str = "IP:192.168.233.1";

fn comma2(v: [f64; 3]) -> String {
    format!("{},{},{}", fmt2(v[0]), fmt2(v[1]), fmt2(v[2]))
}

fn lettered(v: [f64; 3]) -> String {
    format!(
        "X{} Y{} Z{}",
        fmt_short(v[0]),
        fmt_short(v[1]),
        fmt_short(v[2])
    )
}

impl Robot {
    pub(super) fn text_command(&mut self, now: Micros, cmd: &Queued, out: &mut Outbox) {
        let text = cmd.text.clone();
        if let Some((key, value)) = text.split_once(':') {
            self.keyed_command(now, cmd, key, value, out);
            return;
        }
        match (text.as_str(), self.model) {
            ("IsDelta", _) => out.reply(cmd.link, cmd.seq, "YesDelta"),
            // The reply to `Disconnect` is not documented; nothing is sent.
            ("Disconnect", _) => {}
            ("Position", _) => {
                let p = self.position_at(now);
                let lettered_form = format!("{} W{}", lettered(p), fmt_short(self.w));
                self.vector_reply(cmd, out, comma2(p), lettered_form);
            }
            ("PositionOffset", _) => {
                let p = self.position_at(now);
                let o = self.work_origin().unwrap_or([0.0; 3]);
                let relative = [p[0] - o[0], p[1] - o[1], p[2] - o[2]];
                self.vector_reply(cmd, out, comma2(relative), lettered(relative));
            }
            ("Angle", _) => {
                let angles = self.angles_at(now);
                self.vector_reply(cmd, out, comma2(angles), lettered(angles));
            }
            // ASSUMPTION: a digit is 1 while the arm rests on its home sensor (straight after
            // `G28`) and 0 otherwise; the documents do not give the polarity.
            ("HTs", _) => {
                let digits = if self.at_home_switch { "111" } else { "000" };
                out.reply(cmd.link, cmd.seq, digits);
            }
            ("IMEI", Model::X3) => {
                let reply = format!("IMEI:{}", self.s.imei);
                out.reply(cmd.link, cmd.seq, reply);
            }
            ("IMEI", Model::X2) => out.reply(cmd.link, cmd.seq, self.s.imei.clone()),
            ("Infor", Model::X3) => {
                for text in [
                    "@Delta X Robotics",
                    "Main_board_version: V1.02",
                    "Firmware_version: 1.08",
                    "Model: DELTA_X_3",
                ] {
                    out.reply(cmd.link, cmd.seq, text);
                }
            }
            // ASSUMPTION: the site tags `Infor` as supported on the Delta X 2 but shows no
            // sample; the Delta X 3 layout is used with the model string `DELTA_X_2`.
            ("Infor", Model::X2) if self.quirks.infor => {
                for text in [
                    "@Delta X Robotics",
                    "Main_board_version: V1.0",
                    "Firmware_version: 1.0",
                    "Model: DELTA_X_2",
                ] {
                    out.reply(cmd.link, cmd.seq, text);
                }
            }
            ("DeltaState", _) => out.reply(cmd.link, cmd.seq, self.state_word()),
            // Firmware review (not on the site): legacy identity and status queries.
            ("ROBOTMODEL", Model::X3) => out.reply(cmd.link, cmd.seq, "MODEL:DELTA_X_3"),
            ("FirmwareVersion", Model::X3) => {
                out.reply(cmd.link, cmd.seq, "FirmwareVersion:1.08");
            }
            ("Date", Model::X3) => out.reply(cmd.link, cmd.seq, "Date:15/7/2026"),
            ("Address", Model::X3) => {
                let reply = format!("Address: {}", self.s.address);
                out.reply(cmd.link, cmd.seq, reply);
            }
            ("Storage", Model::X3) => out.reply(cmd.link, cmd.seq, "Storage:External EEPROM"),
            // Site: `T:<value>`; which of the two names belongs to the Delta X 2 is unclear,
            // so both are answered.
            ("TempState" | "Temp", Model::X2) => {
                let reply = self.temperature_line();
                out.reply(cmd.link, cmd.seq, reply);
            }
            ("IP", Model::X2) => out.reply(cmd.link, cmd.seq, X2_WIFI_ADDRESS),
            // ASSUMPTION: text that is not a known command is ignored without a reply.
            _ => {}
        }
    }

    /// `x,y,z` on the Delta X 3 (only once homed), lettered words on the Delta X 2.
    fn vector_reply(&mut self, cmd: &Queued, out: &mut Outbox, comma: String, lettered: String) {
        match self.model {
            Model::X3 if !self.homed => self.error(cmd, out, NOT_HOMED_QUERY),
            Model::X2 if self.quirks.position_lettered => out.reply(cmd.link, cmd.seq, lettered),
            _ => out.reply(cmd.link, cmd.seq, comma),
        }
    }

    /// `Key:value` commands.
    fn keyed_command(
        &mut self,
        now: Micros,
        cmd: &Queued,
        key: &str,
        value: &str,
        out: &mut Outbox,
    ) {
        match (key, self.model) {
            // Older Delta X 2 firmware has no Emergency commands and says nothing.
            ("Emergency", _) if !self.quirks.emergency => {}
            ("Emergency", _) => self.emergency(now, cmd, value, out),
            ("FEEDBACK", _) => self.set_feedback(cmd, value, out),
            // Firmware review (not on the site): change and save the logical address.
            // ASSUMPTION: answered in the form of the `Address` query.
            ("Address", Model::X3) => match value.trim().parse::<u8>() {
                Ok(address) => {
                    self.s.address = address;
                    self.saved.address = address;
                    out.reply(cmd.link, cmd.seq, format!("Address: {address}"));
                }
                Err(_) => self.error(cmd, out, UNKNOWN_GCODE),
            },
            // Site: `Ok` after each line, then the address once the network is joined.
            ("SSID", Model::X2) => self.ok(cmd, out),
            ("PSWD", Model::X2) => {
                self.ok(cmd, out);
                out.reply(cmd.link, cmd.seq, X2_WIFI_ADDRESS);
            }
            // ASSUMPTION: the Delta X 3 answers an unknown `Key:value` line with
            // `Unknown:Gcode!`; the Delta X 2 ignores it.
            (_, Model::X3) => self.error(cmd, out, UNKNOWN_GCODE),
            (_, Model::X2) => {}
        }
    }

    fn set_feedback(&mut self, cmd: &Queued, value: &str, out: &mut Outbox) {
        let printable =
            (1..=24).contains(&value.len()) && value.chars().all(|c| (' '..='~').contains(&c));
        match self.model {
            Model::X3 => {
                if self.active.is_some() || !self.queue.is_empty() {
                    // Site: send only while the robot is idle.
                    self.error(
                        cmd,
                        out,
                        "Error:EEPROM write requires idle motion; retry after motion completes.",
                    );
                } else if !printable {
                    self.error(
                        cmd,
                        out,
                        "Error:FEEDBACK must contain 1..24 printable characters.",
                    );
                } else {
                    // Site: saved to the EEPROM at once; the reply is the new string.
                    self.s.feedback = value.to_string();
                    self.saved.feedback = value.to_string();
                    out.reply(cmd.link, cmd.seq, value);
                }
            }
            // ASSUMPTION (the site gives no detail for the Delta X 2): the new text is stored
            // and used from the next restart; the reply is the completion text in use now.
            Model::X2 => {
                if printable {
                    self.saved.feedback = value.to_string();
                }
                self.ok(cmd, out);
            }
        }
    }

    fn emergency(&mut self, now: Micros, cmd: &Queued, what: &str, out: &mut Outbox) {
        match what {
            "Stop" | "Pause" => {
                // Site: both interrupt the current move; the queue is not cleared.
                self.abort_active(now);
                let (halt, reply) = if what == "Stop" {
                    (Halt::Stop, "Delta:Stop")
                } else {
                    (Halt::Pause, "Delta:Pause")
                };
                self.halted = Some(halt);
                out.reply(cmd.link, cmd.seq, reply);
            }
            "Resume" => {
                self.halted = None;
                match self.model {
                    // Site: the Delta X 3 answers with its completion text.
                    Model::X3 => self.ok(cmd, out),
                    // ASSUMPTION: the Delta X 2 answers `Delta:Resume` (the site gives no
                    // Emergency replies for this robot).
                    Model::X2 => out.reply(cmd.link, cmd.seq, "Delta:Resume"),
                }
                // Queued commands run again; the interrupted one does not.
                self.pump(now, out);
            }
            "Reset" => {
                self.abort_active(now);
                self.queue.clear();
                out.reply(cmd.link, cmd.seq, "Delta:Reset");
                self.rebooting_until = Some(now + RESET_DELAY + BOOT_TIME);
            }
            _ => self.error(cmd, out, UNKNOWN_GCODE),
        }
    }
}
