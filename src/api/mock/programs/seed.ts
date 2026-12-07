// What the browser mock starts with: two example programs and a set of variables of
// every type, so the Program and Variables panels have something real to show.
// OWNER: ui-program.
import type { VarValue } from "../../types";

export interface SeedProgram {
  name: string;
  source: string;
}

const PICK_AND_PLACE = `; Pick and place: move one part from the pick spot to the place spot.
; The positions are for the simulated Delta X robot.
#Pick.X = -60
#Pick.Y = 0
#Place.X = 60
#Place.Y = 0
#SafeZ = -300        ; travel height, mm
#PartZ = -330        ; height of the part, mm
#Speed = 200         ; mm/s

G28                          ; home first
G01 Z[#SafeZ] F[#Speed]      ; up to the travel height

; pick
G01 X[#Pick.X] Y[#Pick.Y]    ; over the part
G01 Z[#PartZ]                ; down to the part
M03                          ; vacuum on
G04 P300                     ; wait 300 ms
G01 Z[#SafeZ]                ; back up to the travel height

; place
G01 X[#Place.X] Y[#Place.Y]  ; over the place spot
G01 Z[#PartZ]                ; down to the part
M05                          ; vacuum off
G04 P300                     ; wait 300 ms
G01 Z[#SafeZ]                ; back up to the travel height

logMessage("Pick and place finished")
`;

const COUNTING_LOOP = `; Visit every place of a tray, row by row. Nothing moves: safe to run without a robot.
; Watch the values change in the Variables panel.
#Tray.Rows = 3
#Tray.Columns = 4
#Tray.Spacing = 25   ; mm between places
#Tray.Count = 0

FOR #Tray.Row = 0 TO (#Tray.Rows - 1)
    FOR #Tray.Column = 0 TO (#Tray.Columns - 1)
        #Tray.X = #Tray.Column * #Tray.Spacing
        #Tray.Y = #Tray.Row * #Tray.Spacing
        #Tray.Count = #Tray.Count + 1
        delay(150)
    ENDFOR
    logMessage("Row finished")
ENDFOR

IF #Tray.Count == #Tray.Rows * #Tray.Columns
    logMessage("Every place was visited")
ELSE
    logMessage("Some places were skipped")
ENDIF
`;

export const SEED_PROGRAMS: SeedProgram[] = [
  { name: "Pick and place", source: PICK_AND_PLACE },
  { name: "Counting loop", source: COUNTING_LOOP },
];

export interface SeedVar {
  name: string;
  value: VarValue;
  persistent: boolean;
}

const point2 = (x: number, y: number): VarValue => ({ type: "point2", value: { x, y } });
const point3 = (x: number, y: number, z: number): VarValue => ({ type: "point3", value: { x, y, z } });

export const SEED_VARS: SeedVar[] = [
  { name: "Speed", value: { type: "number", value: 200 }, persistent: true },
  { name: "SafeZ", value: { type: "number", value: -300 }, persistent: true },
  { name: "Station.Name", value: { type: "text", value: "Demo cell" }, persistent: true },
  { name: "Station.Ready", value: { type: "bool", value: true }, persistent: true },
  { name: "Station.LastError", value: { type: "null" }, persistent: false },
  { name: "Cycle.Count", value: { type: "number", value: 0 }, persistent: false },
  { name: "Cycle.Target", value: { type: "number", value: 12 }, persistent: true },
  { name: "Cycle.Done", value: { type: "bool", value: false }, persistent: false },
  { name: "Pick.Point", value: point3(-60, 0, -330), persistent: true },
  { name: "Place.Point", value: point3(60, 0, -330), persistent: true },
  { name: "Camera.Offset", value: point2(12.5, -4.2), persistent: true },
  {
    name: "Camera.Matrix",
    value: { type: "matrix", value: [[0.998, -0.052, 14.2], [0.052, 0.998, -3.6], [0, 0, 1]] },
    persistent: true,
  },
  {
    name: "Tray.Slots",
    value: { type: "list", value: [point2(0, 0), point2(25, 0), point2(0, 25), point2(25, 25)] },
    persistent: true,
  },
  {
    name: "Vacuum",
    value: {
      type: "map",
      value: {
        on: { type: "text", value: "M03" },
        off: { type: "text", value: "M05" },
        settleMs: { type: "number", value: 300 },
      },
    },
    persistent: true,
  },
];
