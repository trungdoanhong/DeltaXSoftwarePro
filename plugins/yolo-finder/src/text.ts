// The page's words in English and Vietnamese, the same keys in the same order.

const en = {
  helper: "Helper program",
  "helper.running": "Running",
  "helper.starting": "Starting",
  "helper.failed": "Stopped with a problem",
  "helper.stopped": "Not running",
  "helper.none": "Not running. A plugin installed from a file runs its helper only in developer mode (Plugins panel).",
  "helper.output": "Last lines it printed",
  model: "Model",
  "model.none": "No model yet. Load the best.pt a training gave (Delta X Label saves one).",
  "model.in": "{name} · {n} classes: {classes}",
  "model.load": "Load a model…",
  "model.loading": "Loading the model into the helper…",
  "model.loaded": "Loaded {name}.",
  use: "Use it",
  "use.hint": "In Vision, open a job, Parts step: Find parts with an external detector, then Use a plugin's finder, and choose Delta X YOLO Finder. Each class of the model can become a part.",
  try: "Try it on a camera picture",
  "try.job": "Vision job",
  "try.go": "Take a picture and find",
  "try.found": "Found {n} objects in {ms} ms.",
  "try.none": "The project has no vision job with a camera.",
};

const vi: typeof en = {
  helper: "Chương trình phụ",
  "helper.running": "Đang chạy",
  "helper.starting": "Đang khởi động",
  "helper.failed": "Đã dừng vì lỗi",
  "helper.stopped": "Không chạy",
  "helper.none": "Không chạy. Plugin cài từ file chỉ chạy chương trình phụ khi bật chế độ nhà phát triển (bảng Plugin).",
  "helper.output": "Các dòng in ra gần nhất",
  model: "Mô hình",
  "model.none": "Chưa có mô hình. Nạp file best.pt mà lần huấn luyện tạo ra (Delta X Label lưu được file này).",
  "model.in": "{name} · {n} lớp: {classes}",
  "model.load": "Nạp mô hình…",
  "model.loading": "Đang nạp mô hình vào chương trình phụ…",
  "model.loaded": "Đã nạp {name}.",
  use: "Cách dùng",
  "use.hint": "Trong Vision, mở một job, bước Vật: Tìm vật bằng đầu dò ngoài, rồi Dùng bộ tìm của một plugin, và chọn Delta X YOLO Finder. Mỗi lớp của mô hình có thể thành một loại vật.",
  try: "Thử trên một ảnh camera",
  "try.job": "Job vision",
  "try.go": "Chụp ảnh và tìm",
  "try.found": "Tìm thấy {n} vật trong {ms} ms.",
  "try.none": "Dự án chưa có job vision nào có camera.",
};

export type Key = keyof typeof en;
const words = { en, vi };

export function text(lang: string, key: Key, vars?: Record<string, string | number>): string {
  let out: string = (words[lang as "en" | "vi"] ?? en)[key];
  for (const [name, value] of Object.entries(vars ?? {})) out = out.split(`{${name}}`).join(String(value));
  return out;
}
