//! The language reference shown in the editor and given to AI assistants.

use crate::syntax::{PrimitiveKind, PRIMITIVES};
use deltax_contract::{ReferenceCategory, ReferenceItem};

/// name, signature, summary, example
const KEYWORDS: [(&str, &str, &str, &str); 32] = [
    (
        "IF",
        "IF condition [THEN statement]",
        "Run the following block when the condition is true (not 0). With THEN, run one statement on the same line.",
        "IF #Count > 0\n    logMessage(\"Part found\")\nENDIF",
    ),
    (
        "THEN",
        "IF condition THEN statement",
        "Separates the condition of an IF or ELIF from a statement on the same line.",
        "IF #Count >= 10 THEN #Done = 1",
    ),
    (
        "ELIF",
        "ELIF condition [THEN statement]",
        "Another condition, checked only when the IF and earlier ELIF conditions were false.",
        "IF #Type == 0\n    #Bin = 1\nELIF #Type == 1\n    #Bin = 2\nENDIF",
    ),
    (
        "ELSE",
        "ELSE [statement]",
        "The block that runs when no IF or ELIF condition was true.",
        "IF #Ready == 1\n    G01 Z-300\nELSE\n    logMessage(\"Not ready\")\nENDIF",
    ),
    (
        "ENDIF",
        "ENDIF",
        "Ends an IF block.",
        "IF #A > #B\n    #Max = #A\nENDIF",
    ),
    (
        "FOR",
        "FOR #counter = start TO limit [STEP step]",
        "Repeat a block while the counter goes from start to limit (both included).",
        "FOR #Index = 1 TO 3\n    logMessage(#Index)\nENDFOR",
    ),
    (
        "EACH",
        "FOR EACH #item IN #List",
        "Repeat a block for every element of a list (#List.0, #List.1, …) that has an X value. #item is the number of the element, from 0; its values are #item_current_X, _Y, _Z. Any element is read with a counter as #List.#Index.X.",
        "FOR EACH #Part IN #Parts\n    logMessage(#Part_current_X)\nENDFOR",
    ),
    (
        "IN",
        "FOR EACH #item IN #List",
        "Names the list of a FOR EACH loop.",
        "FOR EACH #Part IN #Parts\n    #Sum = #Sum + #Part_current_X\nENDFOR",
    ),
    (
        "TO",
        "FOR #counter = start TO limit",
        "Gives the last value of a FOR counter.",
        "FOR #Row = 0 TO (#Rows - 1)\n    #Total = #Total + #Row\nENDFOR",
    ),
    (
        "STEP",
        "FOR #counter = start TO limit STEP step",
        "The amount added to a FOR counter after each pass. May be negative, never 0.",
        "FOR #Z = -300 TO -340 STEP -10\n    G01 Z[#Z]\nENDFOR",
    ),
    (
        "ENDFOR",
        "ENDFOR",
        "Ends a FOR block.",
        "FOR #I = 1 TO 3\n    #Sum = #Sum + #I\nENDFOR",
    ),
    (
        "WHILE",
        "WHILE condition",
        "Repeat a block as long as the condition is true.",
        "#Count = 0\nWHILE #Count < 3\n    #Count = #Count + 1\nENDWHILE",
    ),
    (
        "ENDWHILE",
        "ENDWHILE",
        "Ends a WHILE block.",
        "WHILE #Busy == 1\n    delay(50)\nENDWHILE",
    ),
    (
        "BREAK",
        "BREAK",
        "Leave the innermost FOR or WHILE loop.",
        "WHILE 1 == 1\n    IF #Stop == 1 THEN BREAK\n    delay(100)\nENDWHILE",
    ),
    (
        "CONTINUE",
        "CONTINUE",
        "Skip the rest of this pass of the innermost FOR or WHILE loop.",
        "FOR #I = 1 TO 5\n    IF #I == 3 THEN CONTINUE\n    logMessage(#I)\nENDFOR",
    ),
    (
        "SWITCH",
        "SWITCH value",
        "Run the CASE whose value equals the given value, or DEFAULT. Cases do not fall through.",
        "SWITCH #Type\nCASE 1\n    #Bin = 10\nCASE 2\n    #Bin = 20\nDEFAULT\n    #Bin = 0\nENDSWITCH",
    ),
    (
        "CASE",
        "CASE value",
        "One branch of a SWITCH.",
        "SWITCH #Color\nCASE \"red\"\n    #Bin = 1\nENDSWITCH",
    ),
    (
        "DEFAULT",
        "DEFAULT",
        "The SWITCH branch that runs when no CASE matches.",
        "SWITCH #Type\nCASE 1\n    #Bin = 10\nDEFAULT\n    #Bin = 0\nENDSWITCH",
    ),
    (
        "ENDSWITCH",
        "ENDSWITCH",
        "Ends a SWITCH block.",
        "SWITCH #Type\nCASE 1\n    #Bin = 10\nENDSWITCH",
    ),
    (
        "FUNCTION",
        "FUNCTION Name(parameter, ...)",
        "Define a function. Call it on a line of its own (also after IF ... THEN): Name(arguments), or #Result = #Name(arguments) to keep the value of its RETURN. Then use #Result in conditions and calculations: a function cannot be called inside an expression (IF Name(...), assert(Name(...), ...), #A = #Name(...) + 1, G01 X[Name(...)]), and the checker reports that (GS1412). In an expression, a math function of the same name keeps its math meaning.",
        "FUNCTION Sum(limit)\n    LOCAL #total = 0\n    FOR #i = 1 TO #limit\n        #total = #total + #i\n    ENDFOR\n    RETURN #total\nENDFUNCTION\n#Total = #Sum(4)\nIF #Total > 5 THEN logMessage(#Total)",
    ),
    (
        "ENDFUNCTION",
        "ENDFUNCTION",
        "Ends a FUNCTION definition.",
        "FUNCTION Open()\n    M03\nENDFUNCTION",
    ),
    (
        "RETURN",
        "RETURN [value]",
        "Leave the running function, optionally giving a value back to the caller.",
        "FUNCTION Double(value)\n    RETURN #value * 2\nENDFUNCTION",
    ),
    (
        "LOCAL",
        "LOCAL #name [= value]",
        "Declare a variable that exists only inside the running function.",
        "FUNCTION Area(w, h)\n    LOCAL #result = #w * #h\n    RETURN #result\nENDFUNCTION",
    ),
    (
        "LABEL",
        "LABEL name",
        "Mark a line as the target of JUMP.",
        "LABEL LOOP\nG01 X10\nG01 X0\nJUMP LOOP",
    ),
    (
        "JUMP",
        "JUMP name",
        "Continue at the line after a LABEL in the same block.",
        "LABEL RETRY\n#Tries = #Tries + 1\nIF #Tries < 3 THEN JUMP RETRY",
    ),
    (
        "GOTO",
        "GOTO lineNumber",
        "Continue at the line numbered N<lineNumber> in the same block.",
        "N100 #Counter = #Counter + 1\nIF [#Counter < 9] THEN GOTO 100",
    ),
    (
        "SELECT",
        "SELECT deviceId",
        "Make a device the target of the lines without a device prefix that follow, and the default of its family. A line with a device prefix (conveyor0 M311 50) does the same: plain G-code after it goes to that device until another prefix or SELECT, so write SELECT robot0 (or robot0 G01 ...) to send moves to the robot again. M-codes of a family go to that family's default: M310-M315 conveyor, M316-M319 and M422 encoder, M320-M323 slider.",
        "conveyor0 M311 50\nSELECT robot0\nG28",
    ),
    (
        "MOVE",
        "MOVE #Point [XYZ] [F<feed>]",
        "Move in a straight line to a named point in G90. Elbot uses the taught tool orientation when W, U and V are all present. Add XYZ to keep the current orientation for this move. In G91 the coordinates are relative offsets.",
        "MOVE #A0 XYZ F100",
    ),
    (
        "SYNC",
        "SYNC [robotId] (vx, vy, vz) [AT t] | SYNC [robotId] OFF",
        "Make a robot follow a conveyor that moves at (vx, vy, vz) mm/s. From this line on, the coordinates of the moves are on the object the belt carries, as it lay when SYNC ran, and F is the speed along the object; G02/G03 and G04 stay on the object too. With AT t the coordinates are where the object lay at moment t instead: give a vision part's #VisionItems.P.Time to pick it where the picture saw it. SYNC OFF ends it (the app does it when the program ends). Without a robot named, SYNC goes to the robot the program's moves go to. Jog, Go to and G91 wait for SYNC OFF; Home and STOP end it.",
        "SYNC (0, 120, 0)\nG01 X10 Y0 Z-300 F50\nSYNC OFF",
    ),
    (
        "PATH",
        "PATH BEGIN [F<mm/s>] [A<mm/s²>] [OUT D<output> [T1] [S<ms>] [E<ms>]] … PATH END",
        "On a six-joint arm: the moves written between PATH BEGIN and PATH END (G01, G02 and G03, a move on each line; loops and variables may write them) go to the robot as one path that it plays without stopping at their points, as a glue bead along a contour needs. The tip keeps to the lines and arcs, slows down on sharp corners and stops where the path turns back. F is the speed along the path and A its acceleration, for this path only; OUT D2 S200 E100 switches output D2 on 200 ms before the arm starts and off 100 ms after it stops. Every move is checked from where the one before it ends, before anything moves; in a work frame they are written in it. Only moves go inside, without F; a path holds at most 5000 moves and about a minute of motion. The robot receives it as one line, PATH F40 | G01 … | G01 …, which the console takes as well.",
        "G01 X0 Y600 Z400 W180 U0 V0 F100\nPATH BEGIN F40 OUT D2 S200 E100\nG01 X80\nG01 Y650\nG03 X60 Y670 I-20 J0\nG01 X0\nG01 Y600\nPATH END",
    ),
    (
        "M98",
        "M98 P<name>[(arguments)]",
        "Call a built-in primitive or a subprogram defined by an O<name> line.",
        "M98 P2000\nM98 Pdelay(500)\nO2000\nG01 Z-300\nM99",
    ),
    (
        "M99",
        "M99",
        "Return from a subprogram. The last top-level M99 after O<name> ends its definition.",
        "O2000\nG01 Z-320\nG01 Z-300\nM99",
    ),
];

/// name, signature, summary, example
const MATH: [(&str, &str, &str, &str); 16] = [
    (
        "sin",
        "#sin(degrees)",
        "Sine of an angle in degrees.",
        "#Y = 50 * #sin(30)",
    ),
    (
        "cos",
        "#cos(degrees)",
        "Cosine of an angle in degrees.",
        "#X = 50 * #cos(30)",
    ),
    (
        "tan",
        "#tan(degrees)",
        "Tangent of an angle in degrees.",
        "#Slope = #tan(45)",
    ),
    (
        "atan",
        "#atan(value)",
        "Arc tangent, in degrees.",
        "#Angle = #atan(1)",
    ),
    (
        "atan2",
        "#atan2(y, x)",
        "Angle of the point (x, y), in degrees.",
        "#Angle = #atan2(#DY, #DX)",
    ),
    (
        "sqrt",
        "#sqrt(value)",
        "Square root.",
        "#Length = #sqrt(#DX * #DX + #DY * #DY)",
    ),
    (
        "abs",
        "#abs(value)",
        "Absolute value.",
        "#Error = #abs(#Target - #Actual)",
    ),
    (
        "round",
        "#round(value)",
        "Nearest whole number (halves away from zero).",
        "#Count = #round(#Length / 25)",
    ),
    (
        "floor",
        "#floor(value)",
        "Largest whole number not above the value.",
        "#Row = #floor(#Index / 4)",
    ),
    (
        "ceil",
        "#ceil(value)",
        "Smallest whole number not below the value.",
        "#Trips = #ceil(#Parts / 6)",
    ),
    (
        "min",
        "#min(a, b)",
        "The smaller of two values.",
        "#Z = #min(-300, #TaughtZ)",
    ),
    (
        "max",
        "#max(a, b)",
        "The larger of two values.",
        "#Y = #max(-100, #min(100, #Target))",
    ),
    (
        "pow",
        "#pow(base, exponent)",
        "Base raised to a power.",
        "#Area = #pow(#Side, 2)",
    ),
    (
        "log",
        "#log(value)",
        "Natural logarithm.",
        "#L = #log(#Ratio)",
    ),
    (
        "log10",
        "#log10(value)",
        "Base-10 logarithm.",
        "#Digits = #floor(#log10(#Value)) + 1",
    ),
    (
        "exp",
        "#exp(value)",
        "e raised to a power.",
        "#Gain = #exp(-#T / 10)",
    ),
];

/// name, signature, summary
const CLOUD: [(&str, &str, &str); 25] = [
    (
        "cloudPointAddCalibration",
        "#cloudPointAddCalibration(imageX, imageY, imageZ, realX, realY, realZ[, confidence[, label]])",
        "Add a calibration point that pairs a camera position with a robot position.",
    ),
    (
        "cloudPointTransformX",
        "#cloudPointTransformX(imageX, imageY, imageZ[, method])",
        "Robot X for a camera position.",
    ),
    (
        "cloudPointTransformY",
        "#cloudPointTransformY(imageX, imageY, imageZ[, method])",
        "Robot Y for a camera position.",
    ),
    (
        "cloudPointTransformZ",
        "#cloudPointTransformZ(imageX, imageY, imageZ[, method])",
        "Robot Z for a camera position.",
    ),
    (
        "cloudPointGetConfidence",
        "#cloudPointGetConfidence(imageX, imageY, imageZ[, method])",
        "Confidence (0 to 1) of the mapping at a camera position.",
    ),
    (
        "cloudPointGetError",
        "#cloudPointGetError(imageX, imageY, imageZ[, method])",
        "Estimated mapping error at a camera position.",
    ),
    ("cloudPointGetCount", "#cloudPointGetCount()", "Number of calibration points."),
    ("cloudPointIsValid", "#cloudPointIsValid()", "1 when the mapping can be used, else 0."),
    ("cloudPointClear", "#cloudPointClear()", "Remove all calibration points."),
    (
        "cloudPointBuildGrid",
        "#cloudPointBuildGrid([resolution])",
        "Build the interpolation grid from the calibration points.",
    ),
    (
        "cloudPointValidate",
        "#cloudPointValidate([validationRatio])",
        "Check the mapping against a share of its own points; returns the error.",
    ),
    ("cloudPointSave", "#cloudPointSave([fileName])", "Save the calibration points to a file."),
    ("cloudPointLoad", "#cloudPointLoad([fileName])", "Load calibration points from a file."),
    (
        "cloudPointExport",
        "#cloudPointExport([variableName])",
        "Copy the calibration points into variables.",
    ),
    (
        "cloudPointImport",
        "#cloudPointImport([variableName])",
        "Read calibration points from variables.",
    ),
    ("cloudPointRemove", "#cloudPointRemove(index)", "Remove one calibration point."),
    (
        "cloudPointUpdate",
        "#cloudPointUpdate(index, imageX, imageY, imageZ, realX, realY, realZ[, confidence])",
        "Replace one calibration point.",
    ),
    ("cloudPointGetImageX", "#cloudPointGetImageX(index)", "Camera X of a calibration point."),
    ("cloudPointGetImageY", "#cloudPointGetImageY(index)", "Camera Y of a calibration point."),
    ("cloudPointGetImageZ", "#cloudPointGetImageZ(index)", "Camera Z of a calibration point."),
    ("cloudPointGetRealX", "#cloudPointGetRealX(index)", "Robot X of a calibration point."),
    ("cloudPointGetRealY", "#cloudPointGetRealY(index)", "Robot Y of a calibration point."),
    ("cloudPointGetRealZ", "#cloudPointGetRealZ(index)", "Robot Z of a calibration point."),
    (
        "cloudPointGetPointConfidence",
        "#cloudPointGetPointConfidence(index)",
        "Confidence of a calibration point.",
    ),
    (
        "cloudPointGetPointError",
        "#cloudPointGetPointError(index)",
        "Error of a calibration point.",
    ),
];

const NEEDS_FEATURE: &str = " Needs a feature that is not part of this version.";

fn item(
    name: &str,
    category: ReferenceCategory,
    signature: &str,
    summary: String,
    example: Option<String>,
) -> ReferenceItem {
    ReferenceItem {
        summary_vi: None,
        name: name.to_string(),
        category,
        signature: signature.to_string(),
        summary,
        example,
        profile: None,
    }
}

pub fn items() -> Vec<ReferenceItem> {
    let mut items =
        Vec::with_capacity(KEYWORDS.len() + PRIMITIVES.len() + MATH.len() + CLOUD.len() + 2);
    for (name, signature, summary, example) in KEYWORDS {
        items.push(item(
            name,
            ReferenceCategory::Keyword,
            signature,
            summary.to_string(),
            Some(example.to_string()),
        ));
    }
    for primitive in &PRIMITIVES {
        let mut summary = primitive.summary.to_string();
        if primitive.kind == PrimitiveKind::Extension {
            summary.push_str(NEEDS_FEATURE);
        }
        items.push(item(
            primitive.display,
            ReferenceCategory::Primitive,
            primitive.signature,
            summary,
            Some(primitive.example.to_string()),
        ));
    }
    for (name, signature, summary, example) in MATH {
        items.push(item(
            name,
            ReferenceCategory::Function,
            signature,
            summary.to_string(),
            Some(example.to_string()),
        ));
    }
    items.push(item(
        "Map",
        ReferenceCategory::Function,
        "#Matrix.Map(x, y)",
        "Transform a point with a matrix variable (\"m11,m12,m21,m22,dx,dy\" or a 3x3 matrix). The result is a point with .X and .Y.".to_string(),
        Some("#Pick = #CameraToRobot.Map(#Target.X, #Target.Y)".to_string()),
    ));
    for (name, signature, summary) in CLOUD {
        let example = format!("#Value = {}", example_call(signature));
        items.push(item(
            name,
            ReferenceCategory::Function,
            signature,
            format!("{summary}{NEEDS_FEATURE}"),
            Some(example),
        ));
    }
    items.push(item(
        "GetObjectInArea",
        ReferenceCategory::Function,
        "#GetObjectInArea(trackingId, X_MIN=minimum, X_MAX=maximum)",
        format!(
            "Legacy area query: the first tracked object between two X (or Y) limits.{NEEDS_FEATURE}"
        ),
        Some("#Object = #GetObjectInArea(0, X_MIN=-100, X_MAX=100)".to_string()),
    ));
    items
}

/// A call with the required arguments filled in, from a signature.
fn example_call(signature: &str) -> String {
    let Some((name, parameters)) = signature.split_once('(') else {
        return signature.to_string();
    };
    let required = parameters.split('[').next().unwrap_or("");
    let arguments: Vec<String> = required
        .trim_end_matches(')')
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|parameter| match parameter {
            "index" => "0".to_string(),
            "imageX" => "#Camera.X".to_string(),
            "imageY" => "#Camera.Y".to_string(),
            "imageZ" => "0".to_string(),
            "realX" => "#robot0.X".to_string(),
            "realY" => "#robot0.Y".to_string(),
            "realZ" => "#robot0.Z".to_string(),
            other => other.to_string(),
        })
        .collect();
    format!("{name}({})", arguments.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn lists_the_whole_language() {
        let items = items();
        let count =
            |category: ReferenceCategory| items.iter().filter(|i| i.category == category).count();
        assert_eq!(count(ReferenceCategory::Keyword), 32);
        assert_eq!(count(ReferenceCategory::Primitive), 26);
        assert_eq!(count(ReferenceCategory::Function), 16 + 25 + 2);
        let mut names = HashSet::new();
        for item in &items {
            assert!(
                names.insert(format!("{}:{:?}", item.name, item.category)),
                "{}",
                item.name
            );
            assert!(!item.signature.is_empty() && !item.summary.is_empty());
            assert!(item.example.as_deref().is_some_and(|e| !e.is_empty()));
        }
    }

    #[test]
    fn examples_pass_the_analyzer() {
        for item in items() {
            let example = item.example.unwrap_or_default();
            let analysis = crate::analyzer::analyze_with(&example, &[]);
            let errors: Vec<_> = analysis
                .diagnostics
                .iter()
                .filter(|d| d.severity == deltax_contract::Severity::Error)
                .collect();
            assert!(errors.is_empty(), "{}: {errors:?}\n{example}", item.name);
        }
    }
}
