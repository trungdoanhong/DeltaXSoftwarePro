// The page's words in English and Vietnamese, the two languages of the app. Keep the same
// keys in both; the page follows the app's language (`app.context().language`).

const en = {
  robot: "Robot",
  "robot.none": "The project has no robot yet. Add one, or try the simulator: it shows here.",
  "robot.state": "{connected} · {homed}",
  connected: "connected",
  offline: "not connected",
  homed: "homed",
  notHomed: "not homed",
  simulated: "simulated",
  square: "Square",
  size: "Side, mm",
  x: "Centre X, mm",
  y: "Centre Y, mm",
  z: "Height Z, mm",
  "z.hint": "Where the tool traces the square. Z is negative below the robot.",
  lift: "Lift, mm",
  speed: "Speed, mm/s",
  laps: "Laps",
  here: "Centre where the tool is",
  "here.none": "The robot's position is not known: connect and home it first.",
  "here.saved": "The centre is saved as the taught point {name}.",
  outside: "A corner is outside the robot's reach: make the square smaller or move it.",
  height: "The height or the lift is outside the robot's reach.",
  name: "Program name",
  "name.default": "Square path",
  create: "Create the program",
  made: "The program “{name}” is ready in the editor.",
  after: "The app writes a GScript program you can read. Run it from the editor; Esc stops everything.",
  "program.title": "Square path: a {size} mm square at Z{z}, {laps} lap(s).",
  "program.check": "Check the heights and the speed on your machine, then tick Checked next to Run.",
  "program.workZ": "height of the square",
  "program.safeZ": "height between moves",
  "program.speed": "mm/s",
  "program.assert": "Check the heights and the speed first, then tick Checked next to Run",
  "program.home": "home first",
  "error.conflict": "You already have a program of your own with this name: choose another name.",
  "error.busy": "That program is running: stop it first.",
};

export type Key = keyof typeof en;

const vi: Record<Key, string> = {
  robot: "Robot",
  "robot.none": "Dự án chưa có robot. Hãy thêm một robot, hoặc thử bộ mô phỏng: nó sẽ hiện ở đây.",
  "robot.state": "{connected} · {homed}",
  connected: "đã kết nối",
  offline: "chưa kết nối",
  homed: "đã về gốc",
  notHomed: "chưa về gốc",
  simulated: "mô phỏng",
  square: "Hình vuông",
  size: "Cạnh, mm",
  x: "Tâm X, mm",
  y: "Tâm Y, mm",
  z: "Độ cao Z, mm",
  "z.hint": "Nơi dụng cụ đi theo hình vuông. Z âm ở phía dưới robot.",
  lift: "Nhấc, mm",
  speed: "Tốc độ, mm/s",
  laps: "Số vòng",
  here: "Lấy tâm ở chỗ dụng cụ đang đứng",
  "here.none": "Chưa biết vị trí robot: hãy kết nối và về gốc trước.",
  "here.saved": "Tâm đã được lưu thành điểm dạy {name}.",
  outside: "Có góc nằm ngoài tầm với của robot: hãy thu nhỏ hình vuông hoặc dời nó.",
  height: "Độ cao hoặc độ nhấc nằm ngoài tầm robot với tới.",
  name: "Tên chương trình",
  "name.default": "Đường vuông",
  create: "Tạo chương trình",
  made: "Chương trình “{name}” đã sẵn sàng trong trình soạn thảo.",
  after: "App viết một chương trình GScript bạn đọc được. Chạy nó từ trình soạn thảo; Esc dừng tất cả.",
  "program.title": "Đường vuông: hình vuông {size} mm ở Z{z}, {laps} vòng.",
  "program.check": "Hãy kiểm tra các độ cao và tốc độ trên máy của bạn, rồi đánh dấu Đã kiểm cạnh nút Chạy.",
  "program.workZ": "độ cao của hình vuông",
  "program.safeZ": "độ cao khi di chuyển",
  "program.speed": "mm/s",
  "program.assert": "Hãy kiểm tra các độ cao và tốc độ trước, rồi đánh dấu Đã kiểm cạnh nút Chạy",
  "program.home": "về gốc trước",
  "error.conflict": "Bạn đã có một chương trình của riêng mình với tên này: hãy chọn tên khác.",
  "error.busy": "Chương trình đó đang chạy: hãy dừng nó trước.",
};

export const TEXT = { en, vi };
export type Lang = keyof typeof TEXT;

/** A text in `lang`, with `{name}` replaced by `vars.name`. */
export function text(lang: Lang, key: Key, vars?: Record<string, string | number>): string {
  let s: string = TEXT[lang]?.[key] ?? en[key];
  if (vars) for (const [k, v] of Object.entries(vars)) s = s.split(`{${k}}`).join(String(v));
  return s;
}
