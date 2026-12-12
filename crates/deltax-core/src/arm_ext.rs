//! What a program says about an arm's tool and work frame: `useTool("Gun")` and
//! `useFrame("Jig")`. Each changes the robot's device setting through the same command as
//! the Control panel (`Engine::update_device`), so the tool and the frame in use have one
//! place: the setting the protocol reads for every line after it.

use crate::vision_ext::text;
use deltax_contract::{CommandOrigin, Error, ReferenceCategory, ReferenceItem, Result, VarValue};

/// Names programs call, lower-case.
pub(crate) const NAMES: [&str; 2] = ["usetool", "useframe"];

pub(crate) fn reference() -> Vec<ReferenceItem> {
    vec![
        ReferenceItem {
            summary_vi: None,
            name: "useTool".into(),
            category: ReferenceCategory::Primitive,
            signature: "useTool(\"tool\")".into(),
            summary: "On a six-joint arm: from here on the robot carries this tool of its list (Control → Obstacles and tool): the moves after it put that tool's tip where they say, and the position read is of its tip. The choice is kept as the robot's setting, as if made in the Control panel. Change the tool where the robot stands still and nothing is held by a conveyor.".into(),
            example: Some("useTool(\"Gun\")\nG01 X300 Y600 Z200 W180 U0 V0".into()),
            profile: None,
        },
        ReferenceItem {
            summary_vi: None,
            name: "useFrame".into(),
            category: ReferenceCategory::Primitive,
            signature: "useFrame([\"frame\"])".into(),
            summary: "On a six-joint arm: the moves after it are in this work frame (Control → Work frames: taught by three points on a jig or a pallet): X Y Z from its origin along its axes, W U V turned with it. When the jig moves, teach the frame's three points again and the program goes on hitting the same spots on it. useFrame() without a name goes back to the robot's own coordinates. Positions read stay in the robot's own coordinates.".into(),
            example: Some("useFrame(\"Pallet\")\nG01 X0 Y0 Z50 W180 U0 V0\nuseFrame()".into()),
            profile: None,
        },
    ]
}

impl crate::vision_ext::VisionExtension {
    pub(crate) async fn arm_call(
        &self,
        program: &str,
        robot: Option<&str>,
        name: &str,
        args: &[VarValue],
    ) -> Result<VarValue> {
        let engine = self
            .engine
            .get()
            .and_then(|e| e.upgrade())
            .ok_or_else(|| Error::unsupported(format!("{name} cannot be used here")))?;
        let robot = robot
            .ok_or_else(|| Error::invalid(format!("{name} needs the program to run on a robot")))?;
        let device = engine.get_device(robot)?;
        let arm = engine.is_arm(&device.config.profile);
        if !arm {
            return Err(Error::unsupported(format!(
                "{} is not a six-joint arm: {name} is for an arm's tools and work frames",
                device.config.name
            )));
        }
        if device
            .state
            .robot
            .as_ref()
            .is_some_and(|r| r.tracking.is_some())
        {
            return Err(Error::invalid(format!(
                "{} is following a conveyor: send SYNC OFF before {name}",
                device.config.name
            )));
        }
        let mut config = device.config.clone();
        let chosen = text(args.first());
        let out = match name {
            "usetool" => {
                let wanted = chosen.ok_or_else(|| {
                    Error::invalid(
                        "useTool needs the name of one of the robot's tools: useTool(\"Gun\")",
                    )
                })?;
                let tool = config.options.tool_named(&wanted).ok_or_else(|| {
                    Error::invalid(format!(
                        "{} has no tool \"{wanted}\" (Control → Obstacles and tool)",
                        device.config.name
                    ))
                })?;
                let picked = tool.name.clone();
                config.options.tool_name = Some(picked.clone());
                VarValue::Text(picked)
            }
            _ => match chosen {
                Some(wanted) => {
                    let frame = config.options.frame_named(&wanted).ok_or_else(|| {
                        Error::invalid(format!(
                            "{} has no work frame \"{wanted}\" (Control → Work frames)",
                            device.config.name
                        ))
                    })?;
                    let picked = frame.name.clone();
                    config.options.frame_name = Some(picked.clone());
                    VarValue::Text(picked)
                }
                None => {
                    config.options.frame_name = None;
                    VarValue::Null
                }
            },
        };
        if config != device.config {
            engine.update_device(
                config,
                CommandOrigin::Script {
                    program: program.to_string(),
                },
            )?;
        }
        Ok(out)
    }
}
